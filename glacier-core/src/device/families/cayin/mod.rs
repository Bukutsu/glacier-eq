// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Cayin RU3 PEQ protocol (SPV5068 USB bridge, firmware v1.0.3 or later).
//!
//! Port of minhdaolesoez/cayin-protocol, which reports these findings from a
//! live RU3 on firmware V1.0.3:
//! <https://github.com/minhdaolesoez/cayin-protocol/tree/3cd759cad2d3697b996a07bbf48d356ce20b1012>
//! (`src/protocol/packets.ts`, `client.ts`, `biquad.ts`, `docs/PROTOCOL.md`).
//! Command numbers also match Cayin Control Web (<https://control.cayin.cn/>).
//!
//! The framing is the Walkplay/Savitech one (report 0x4B, 63-byte payload),
//! with RU3 differences:
//! - Band reads, writes and the register apply name an EQ slot (9 = custom
//!   PEQ). Short band reads carry a nonce in byte 2 that the reply echoes.
//! - Command 0x03, Walkplay's preamp, is the RU3's analog gain, so this
//!   protocol never sends it. The port writes a preamp byte in every band
//!   frame (byte 34), but a tester heard no effect from it, so Glacier keeps
//!   it at 0 dB and reports the preamp as 0 dB.
//! - Filter type 0 is bypass, 4 low-pass and 5 high-pass.
//! - Coefficients are Walkplay's signed Q30 with negated feedback terms.
//!   (Cayin's web app sends overflowing Q31 words instead.)
//! - The EQ only plays while custom PEQ is the selected EQ mode (0x1A).

use crate::device::families::walkplay::{compute_iir_filter, decode_q30_biquad};
use crate::device::packet::{checked_scaled_i16, checked_scaled_u16, Packet};
use crate::device::protocol::{EqProtocol, GainEncoding, Protocol};
use crate::device::timing::WriteTiming;
use crate::eq::{Filter, FilterType, PEQData};

mod controls;
mod session;

pub use controls::Ru3Control;
pub(crate) use controls::{firmware_request, parse_firmware, save_to_flash_packet};

pub static RU3: Protocol = Protocol {
    id: "Cayin RU3",
    eq: Some(&Ru3Protocol),
};

pub const DSP_SAMPLE_RATE: f64 = 96_000.0;

pub(crate) const REPORT_ID: u8 = 0x4B;
pub(crate) const READ: u8 = 0x80;
pub(crate) const WRITE: u8 = 0x01;
const CMD_SAVE_EQ_TO_FLASH: u8 = 0x01;
const CMD_PEQ_BAND: u8 = 0x09;
const CMD_APPLY_EQ_SLOT: u8 = 0x0A;
pub(crate) const CMD_FIRMWARE_VERSION: u8 = 0x0C;
const CMD_EQ_MODE: u8 = 0x1A;
/// EQ slot and EQ mode value of the custom PEQ.
const PEQ_SLOT: u8 = 9;
const FRAME_LEN: usize = 63;
const BAND_PAYLOAD_LEN: usize = 33;
/// Band reads use nonces 1-255; the preamp read of band 0 uses 0.
const PREAMP_NONCE: u8 = 0;

const OFFSET_TYPE: usize = 0;
const OFFSET_CMD: usize = 1;
const OFFSET_NONCE: usize = 2;
const OFFSET_SLOT: usize = 3;
const OFFSET_INDEX: usize = 4;
const OFFSET_COEFFS: usize = 7;
const OFFSET_FREQ: usize = 27;
const OFFSET_Q: usize = 29;
const OFFSET_GAIN: usize = 31;
const OFFSET_FILTER_TYPE: usize = 33;
const OFFSET_PREAMP: usize = 34;
const BAND_RESPONSE_MIN_LEN: usize = 35;

const TYPE_BYPASS: u8 = 0;

/// `[direction, opcode, body length, body...]`, zero-padded to 63 bytes.
pub(crate) fn command(direction: u8, opcode: u8, body: &[u8]) -> Packet {
    let mut frame = vec![direction, opcode, body.len() as u8];
    frame.extend_from_slice(body);
    Packet::padded(REPORT_ID, frame, FRAME_LEN)
}

fn type_code(filter_type: FilterType) -> u8 {
    match filter_type {
        FilterType::LowShelf => 1,
        FilterType::Peak => 2,
        FilterType::HighShelf => 3,
        FilterType::LowPass => 4,
        FilterType::HighPass => 5,
    }
}

fn filter_type(code: u8) -> Option<FilterType> {
    match code {
        1 => Some(FilterType::LowShelf),
        2 => Some(FilterType::Peak),
        3 => Some(FilterType::HighShelf),
        4 => Some(FilterType::LowPass),
        5 => Some(FilterType::HighPass),
        _ => None,
    }
}

fn u16_at(data: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([data[at], data[at + 1]])
}

fn is_band_reply(data: &[u8], index: u8, nonce: u8) -> bool {
    data.len() >= BAND_RESPONSE_MIN_LEN
        && data[OFFSET_TYPE] == READ
        && data[OFFSET_CMD] == CMD_PEQ_BAND
        && data[OFFSET_NONCE] == nonce
        && data[OFFSET_SLOT] == PEQ_SLOT
        && data[OFFSET_INDEX] == index
}

fn valid_band(data: &[u8]) -> bool {
    if data.len() < BAND_RESPONSE_MIN_LEN {
        return false;
    }
    let freq = u16_at(data, OFFSET_FREQ);
    let q = u16_at(data, OFFSET_Q);
    (1..=24_000).contains(&freq)
        && q != 0
        && q != u16::MAX
        && (data[OFFSET_FILTER_TYPE] == TYPE_BYPASS
            || filter_type(data[OFFSET_FILTER_TYPE]).is_some())
}

/// Erased slots read as a flat peak at the band's factory frequency; type 0
/// (bypass) reads as a disabled band.
fn parse_band(data: &[u8]) -> Option<Filter> {
    if data.len() < BAND_RESPONSE_MIN_LEN {
        return None;
    }
    let index = data[OFFSET_INDEX];
    if !valid_band(data) {
        return Some(Filter {
            q: 0.71,
            ..Filter::enabled(index, true)
        });
    }
    let freq = u16_at(data, OFFSET_FREQ);
    let q = (u16_at(data, OFFSET_Q) as f64 / 256.0 * 100.0).round() / 100.0;
    let raw_gain = i16::from_le_bytes([data[OFFSET_GAIN], data[OFFSET_GAIN + 1]]);
    Some(match filter_type(data[OFFSET_FILTER_TYPE]) {
        Some(filter_type) => Filter {
            index,
            enabled: true,
            freq,
            gain: (raw_gain as f64 / 256.0 * 100.0).round() / 100.0,
            q,
            filter_type,
        },
        None => Filter {
            index,
            enabled: false,
            freq,
            gain: 0.0,
            q,
            filter_type: FilterType::Peak,
        },
    })
}

/// Logs whether the stored coefficient words match Glacier's encoding of the
/// band's metadata, which is evidence for the coefficient format.
fn log_band_words(data: &[u8], filter: &Filter) {
    let stored = &data[OFFSET_COEFFS..OFFSET_COEFFS + 20];
    let (filter_type, gain) = if filter.enabled {
        (filter.filter_type, filter.gain)
    } else {
        (FilterType::Peak, 0.0)
    };
    let host = compute_iir_filter(
        filter_type,
        filter.freq as f64,
        gain,
        filter.q,
        DSP_SAMPLE_RATE,
    );
    let hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
    log::info!(
        "Cayin RU3 band {}: type byte {}, preamp byte {}, Q30 words {} ({})",
        filter.index + 1,
        data[OFFSET_FILTER_TYPE],
        data[OFFSET_PREAMP] as i8,
        hex(stored),
        match &host {
            Ok(host) if host.as_slice() == stored => "match Glacier's encoding".to_string(),
            Ok(host) => format!("Glacier would write {}", hex(host)),
            Err(error) => format!("not encodable: {error}"),
        }
    );
}

pub struct Ru3Protocol;

impl Ru3Protocol {
    fn band_write(
        index: u8,
        filter: &Filter,
        sample_rate: f64,
        preamp: f64,
    ) -> Result<Packet, String> {
        let pass = matches!(
            filter.filter_type,
            FilterType::LowPass | FilterType::HighPass
        );
        let design_type = if !filter.enabled && pass {
            FilterType::Peak
        } else {
            filter.filter_type
        };
        let design_gain = if !filter.enabled || pass {
            0.0
        } else {
            filter.gain
        };
        let coefficients = compute_iir_filter(
            design_type,
            filter.freq as f64,
            design_gain,
            filter.q,
            sample_rate,
        )?;
        let q = checked_scaled_u16(filter.q, 256.0, "Filter Q")?;
        let gain = checked_scaled_i16(
            if filter.enabled { filter.gain } else { 0.0 },
            256.0,
            "Filter gain",
        )?;
        let preamp = preamp.round();
        if !(-16.0..=16.0).contains(&preamp) {
            return Err("Cayin RU3 preamp must be -16..16 dB".into());
        }
        let mut body = [0u8; BAND_PAYLOAD_LEN];
        body[0] = PEQ_SLOT;
        body[1] = index;
        body[4..24].copy_from_slice(&coefficients);
        body[24..26].copy_from_slice(&filter.freq.to_le_bytes());
        body[26..28].copy_from_slice(&q.to_le_bytes());
        body[28..30].copy_from_slice(&gain.to_le_bytes());
        body[30] = if filter.enabled {
            type_code(filter.filter_type)
        } else {
            TYPE_BYPASS
        };
        body[31] = preamp as i8 as u8;
        Ok(command(WRITE, CMD_PEQ_BAND, &body))
    }

    /// Short read `[80 09 nonce slot band 00]`; the reply echoes the first five.
    fn band_read(index: u8, nonce: u8) -> Packet {
        Packet::padded(
            REPORT_ID,
            vec![READ, CMD_PEQ_BAND, nonce, PEQ_SLOT, index, 0],
            FRAME_LEN,
        )
    }

    /// Load slot 9 into the DSP and make custom PEQ the playing EQ.
    fn activate() -> Vec<Packet> {
        vec![
            command(WRITE, CMD_APPLY_EQ_SLOT, &[PEQ_SLOT, 0, 0, 0]),
            command(WRITE, CMD_EQ_MODE, &[PEQ_SLOT]),
        ]
    }
}

impl EqProtocol for Ru3Protocol {
    fn gain_encoding(&self) -> GainEncoding {
        GainEncoding {
            band_units_per_db: 256.0,
            band_step_db: None,
            band_readback_per_db: 100.0,
            preamp_step_db: 1.0,
        }
    }

    fn realized_biquad(
        &self,
        filter: &Filter,
        sample_rate: f64,
    ) -> Result<(f64, f64, f64, f64, f64, f64), String> {
        if !filter.enabled {
            return Ok((1.0, 0.0, 0.0, 1.0, 0.0, 0.0));
        }
        self.response_model()
            .validate_parameters(filter.filter_type, filter.gain, filter.q)?;
        if !sample_rate.is_finite() || sample_rate < 41.0 {
            return Err("DSP sample rate must be finite and at least 41 Hz".into());
        }
        Ok(decode_q30_biquad(&compute_iir_filter(
            filter.filter_type,
            filter.freq as f64,
            filter.gain,
            filter.q,
            sample_rate,
        )?))
    }

    fn q_step(&self) -> Option<f64> {
        Some(1.0 / 256.0)
    }

    /// The port spaces commands 25 ms apart and waits 250 ms after a flash save.
    fn write_timing(&self) -> WriteTiming {
        WriteTiming {
            per_filter_ms: 25,
            batch_ms: 0,
            global_gain_ms: 0,
            commit_step_ms: 250,
            flood_delay_ms: 25,
            post_gain_read_ms: 25,
            init_ms: 25,
            packet_gap_ms: 0,
        }
    }

    /// The port waits 400 ms per read before resending (about seven polls).
    fn resend_unanswered_after(&self) -> Option<usize> {
        Some(7)
    }

    fn is_default_state(&self, peq: &PEQData) -> bool {
        peq.global_gain == 0.0
            && peq.filters.iter().all(|filter| {
                filter.gain == 0.0
                    && !(filter.enabled
                        && matches!(
                            filter.filter_type,
                            FilterType::HighPass | FilterType::LowPass
                        ))
            })
    }

    /// Firmware version and EQ mode reads; the replies only reach the HID trace.
    fn init_packets(&self) -> Vec<Packet> {
        vec![
            command(READ, CMD_FIRMWARE_VERSION, &[]),
            command(READ, CMD_EQ_MODE, &[]),
        ]
    }

    fn read_filter_request(&self, index: u8, nonce: u8) -> Packet {
        Self::band_read(index, nonce)
    }

    fn matches_filter_response(&self, data: &[u8], index: u8, nonce: u8) -> bool {
        is_band_reply(data, index, nonce)
    }

    fn is_filter_packet_valid(&self, data: &[u8]) -> bool {
        valid_band(data)
    }

    fn parse_filter_response(&self, data: &[u8]) -> Option<Filter> {
        let filter = parse_band(data)?;
        log_band_words(data, &filter);
        Some(filter)
    }

    fn read_global_gain_request(&self) -> Packet {
        Self::band_read(0, PREAMP_NONCE)
    }

    fn matches_global_gain_response(&self, data: &[u8]) -> bool {
        is_band_reply(data, 0, PREAMP_NONCE)
    }

    /// The band-0 read only confirms the DAC answers. Its preamp byte had no
    /// audible effect, so it is not shown as a preamp; band reads log it.
    fn parse_global_gain_response(&self, data: &[u8]) -> Option<f64> {
        self.matches_global_gain_response(data).then_some(0.0)
    }

    fn write_filter_packets(
        &self,
        index: u8,
        filter: &Filter,
        dsp_sample_rate: f64,
        global_gain: f64,
    ) -> Result<Vec<Packet>, String> {
        Ok(vec![Self::band_write(
            index,
            filter,
            dsp_sample_rate,
            global_gain,
        )?])
    }

    /// The preamp travels in every band frame.
    fn write_global_gain_packets(&self, _global_gain: f64) -> Vec<Packet> {
        Vec::new()
    }

    fn commit_packets(&self) -> Vec<Packet> {
        let mut packets = Self::activate();
        packets.push(command(WRITE, CMD_SAVE_EQ_TO_FLASH, &[]));
        packets
    }

    fn ram_apply_packets(&self) -> Vec<Packet> {
        Self::activate()
    }

    fn report_id(&self) -> u8 {
        REPORT_ID
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(packet: &Packet) -> String {
        packet.framed()[1..]
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    fn band(index: u8, filter_type: FilterType, freq: u16, gain: f64, q: f64) -> Filter {
        Filter {
            index,
            enabled: true,
            freq,
            gain,
            q,
            filter_type,
        }
    }

    // Frames from the port's own encoders (packets.ts at the commit above),
    // run under Node.
    #[test]
    fn frames_match_the_reference_port() {
        let cases = [
            (band(0, FilterType::Peak, 1000, 3.5, 1.41), -3.0, "0109210900000054499740ed96a68232fa063d1369597d7bbc61c2e8036901800302fd00000000000000000000000000000000000000000000000000000000"),
            (band(1, FilterType::LowShelf, 105, -4.25, 0.71), -3.0, "010921090100005190ec3ff908b380f700613f59c64c7f0a3eb2c06900b600c0fb01fd00000000000000000000000000000000000000000000000000000000"),
            (band(2, FilterType::HighShelf, 8000, 2.0, 0.7), -3.0, "01092109020000f63a484dc20a809aec6e18262472324f38d9ece2401fb300000203fd00000000000000000000000000000000000000000000000000000000"),
            (band(3, FilterType::LowPass, 16000, 0.0, 0.71), 0.0, "010921090300002f4bf0095e96e0132f4bf009bc2cc12788a67df0803eb6000000040000000000000000000000000000000000000000000000000000000000"),
            (band(4, FilterType::HighPass, 30, 0.0, 0.71), 0.0, "01092109040000545ce93f57472d80545ce93f96b0d27f443f2dc01e00b6000000050000000000000000000000000000000000000000000000000000000000"),
            (Filter { enabled: false, ..band(5, FilterType::Peak, 500, 4.0, 1.0) }, 5.0, "0109210905000000000040e8b320822a8ff03d184cdf7dd6700fc2f40100010000000500000000000000000000000000000000000000000000000000000000"),
        ];
        for (filter, preamp, expected) in cases {
            let packets = Ru3Protocol
                .write_filter_packets(filter.index, &filter, DSP_SAMPLE_RATE, preamp)
                .unwrap();
            assert_eq!(hex(&packets[0]), expected, "band {}", filter.index);
        }
        assert_eq!(
            hex(&Ru3Protocol.read_filter_request(3, 0x2a)),
            format!("80092a09030000{}", "0".repeat(112))
        );
        let commit: Vec<String> = Ru3Protocol.commit_packets().iter().map(hex).collect();
        assert_eq!(commit[0], format!("010a0409{}", "0".repeat(118)));
        assert_eq!(commit[1], format!("011a0109{}", "0".repeat(118)));
        assert_eq!(commit[2], format!("010100{}", "0".repeat(120)));
    }

    fn reply(filter: &Filter, preamp: f64, nonce: u8) -> Vec<u8> {
        let mut data = Ru3Protocol
            .write_filter_packets(filter.index, filter, DSP_SAMPLE_RATE, preamp)
            .unwrap()[0]
            .framed()[1..]
            .to_vec();
        data[OFFSET_TYPE] = READ;
        data[OFFSET_NONCE] = nonce;
        data
    }

    #[test]
    fn reads_back_bands_and_preamp() {
        for filter in [
            band(0, FilterType::Peak, 1000, 3.5, 1.41),
            band(0, FilterType::LowShelf, 105, -4.25, 0.71),
            band(0, FilterType::LowPass, 16000, 0.0, 0.71),
            Filter {
                enabled: false,
                ..band(0, FilterType::Peak, 500, 0.0, 1.0)
            },
        ] {
            let data = reply(&filter, -4.0, 7);
            assert!(Ru3Protocol.is_filter_response_valid(&data, 0, 7));
            assert!(!Ru3Protocol.matches_filter_response(&data, 0, 8));
            assert!(!Ru3Protocol.matches_global_gain_response(&data));
            assert_eq!(Ru3Protocol.parse_filter_response(&data), Some(filter));
        }
        let data = reply(&band(0, FilterType::Peak, 32, 0.0, 1.0), -4.0, PREAMP_NONCE);
        assert_eq!(Ru3Protocol.parse_global_gain_response(&data), Some(0.0));
    }

    #[test]
    fn rejects_preamps_outside_the_wire_range() {
        let filter = band(0, FilterType::Peak, 1000, 0.0, 1.0);
        assert!(Ru3Protocol
            .write_filter_packets(0, &filter, DSP_SAMPLE_RATE, -17.0)
            .is_err());
    }
}
