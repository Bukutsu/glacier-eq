// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! An in-memory DAC that answers the real wire protocols.
//!
//! It is a transport like any other: the session talks to it with the same
//! packets it sends to hardware. Tests use it to pin those packets, and debug
//! builds use it as the simulated DAC. It stores what is written and echoes it
//! back; it says nothing about how real firmware times or validates requests.

use std::collections::{BTreeMap, VecDeque};

use super::families::cayin::Ru3Control;
use super::families::dawn_pro::{self, DawnProIo};
use super::families::walkplay;
use super::session::DeviceIo;
use super::{Controls, DeviceProfile, EqProtocol, Packet};
use crate::eq::{Filter, PEQData};

const FIIO_READ: [u8; 2] = [0xBB, 0x0B];
const FIIO_WRITE: [u8; 2] = [0xAA, 0x0A];
const FIIO_END: u8 = 0xEE;
const FIIO_FIRMWARE: u8 = 0x0B;
const FIIO_BAND: u8 = 0x15;
const FIIO_PRESET: u8 = 0x16;
const FIIO_GAIN: u8 = 0x17;
const FIIO_BAND_COUNT: u8 = 0x18;
const FIIO_SAVE: u8 = 0x19;
const FIIO_EQ_SWITCH: u8 = 0x1A;
const FIIO_NAME: u8 = 0x30;

const READ: u8 = 0x80;
const WRITE: u8 = 0x01;
const SAVE: u8 = 0x01;
const BAND: u8 = 0x09;
const VERSION: u8 = 0x0C;

const REPORT_LEN: usize = 63;

/// Register contents by address: the opcode, then a bank or index if it has one.
type Registers = BTreeMap<Vec<u8>, Vec<u8>>;

#[derive(Clone)]
pub struct Emulator {
    profile: &'static DeviceProfile,
    ram: Registers,
    flash: Registers,
    replies: VecDeque<Vec<u8>>,
}

impl Emulator {
    /// A DAC with `eq` saved in every bank and its controls at their defaults.
    pub fn new(profile: &'static DeviceProfile, eq: &PEQData) -> Result<Self, String> {
        let mut dac = Self {
            profile,
            ram: Registers::new(),
            flash: Registers::new(),
            replies: VecDeque::new(),
        };
        for payload in default_controls(profile) {
            dac.store(&payload);
        }
        if let Some(protocol) = profile.protocol.eq {
            let (eq, _) = super::normalize_peq_for_profile(eq.clone(), profile)?;
            dac.load_banks(protocol, &eq)?;
        }
        dac.flash = dac.ram.clone();
        Ok(dac)
    }

    /// Unplug and replug: everything that was not saved is gone.
    pub fn power_cycle(&mut self) {
        self.ram = self.flash.clone();
        self.replies.clear();
    }

    fn load_banks(&mut self, protocol: &dyn EqProtocol, eq: &PEQData) -> Result<(), String> {
        let banks = protocol.user_eq_slots();
        for bank in banks.iter().copied().map(Some).chain([None]) {
            if bank.is_none() && !banks.is_empty() {
                break;
            }
            let mut packets = Vec::new();
            for (index, filter) in eq.filters.iter().enumerate() {
                packets.extend(protocol.write_filter_packets(
                    index as u8,
                    filter,
                    self.profile.caps.dsp_sample_rate,
                    eq.global_gain,
                )?);
            }
            packets.extend(protocol.write_global_gain_packets(eq.global_gain));
            for packet in packets {
                self.store(&packet.payload);
                // The protocol selects its default bank; keep filling this one.
                if let Some(bank) = bank {
                    self.ram.insert(vec![FIIO_PRESET], vec![bank]);
                }
            }
        }
        if let Some(first) = banks.first() {
            self.ram.insert(vec![FIIO_PRESET], vec![*first]);
        }
        Ok(())
    }

    fn receive(&mut self, payload: &[u8]) {
        if payload.starts_with(&FIIO_READ) {
            if let Some(reply) = self.fiio_reply(payload[4], &payload[6..]) {
                self.reply(reply);
            }
        } else if payload.first() == Some(&READ) {
            if let Some(reply) = self.register_reply(payload) {
                self.reply(reply);
            }
        } else {
            self.store(payload);
        }
    }

    fn reply(&mut self, payload: Vec<u8>) {
        let report_id = self.profile.protocol.eq.map_or(0, |eq| eq.report_id());
        self.replies
            .push_back(Packet::padded(report_id, payload, REPORT_LEN).framed());
    }

    fn store(&mut self, payload: &[u8]) {
        if payload.starts_with(&FIIO_WRITE) {
            let (command, length) = (payload[4], usize::from(payload[5]));
            let value = &payload[6..6 + length];
            match command {
                FIIO_SAVE => self.flash = self.ram.clone(),
                // Apply or a band count: neither changes what a read returns.
                FIIO_BAND_COUNT => {}
                _ => {
                    let address = self.fiio_address(command, value);
                    self.ram.insert(address, value.to_vec());
                }
            }
            return;
        }
        match payload[1] {
            SAVE => self.flash = self.ram.clone(),
            walkplay::CMD_RESTORE_DEFAULTS if self.profile.controls == Some(Controls::Walkplay) => {
                self.store(&[WRITE, walkplay::CMD_FILTER_MODE, 1, 1]);
                self.store(&[WRITE, walkplay::CMD_AMP_MODE, 1, 1]);
                for channel in 0..2 {
                    self.store(&[WRITE, walkplay::CMD_BALANCE, 4, channel, 0, 0, 0]);
                }
            }
            _ => {
                let address = self.register_address(payload);
                self.ram.insert(address, payload.to_vec());
            }
        }
    }

    fn fiio_address(&self, command: u8, value: &[u8]) -> Vec<u8> {
        let bank = self.ram.get([FIIO_PRESET].as_slice()).map_or(0, |v| v[0]);
        match command {
            FIIO_BAND => vec![command, bank, value[0]],
            FIIO_GAIN => vec![command, bank],
            FIIO_NAME => vec![command, value[0]],
            _ => vec![command],
        }
    }

    fn fiio_reply(&self, command: u8, argument: &[u8]) -> Option<Vec<u8>> {
        let value = match command {
            FIIO_BAND_COUNT => vec![self.profile.caps.num_bands as u8],
            FIIO_EQ_SWITCH => vec![1],
            FIIO_FIRMWARE => vec![1, 0, 0],
            FIIO_BAND | FIIO_GAIN => self
                .ram
                .get(&self.fiio_address(command, argument))
                .cloned()
                // Factory presets have no editable bands: they read as flat.
                .unwrap_or_else(|| match command {
                    FIIO_BAND => vec![argument[0], 0, 0, 3, 232, 0, 100, 0],
                    _ => vec![0, 0],
                }),
            FIIO_NAME => {
                let mut name = self
                    .ram
                    .get(&self.fiio_address(command, argument))
                    .cloned()
                    .unwrap_or_else(|| vec![argument[0]]);
                name.resize(9, 0);
                name
            }
            _ => self.ram.get([command].as_slice())?.clone(),
        };
        let mut reply = vec![FIIO_READ[0], FIIO_READ[1], 0, 0, command, value.len() as u8];
        reply.extend(value);
        reply.extend([0, FIIO_END]);
        Some(reply)
    }

    fn register_address(&self, payload: &[u8]) -> Vec<u8> {
        let walkplay = self.profile.controls == Some(Controls::Walkplay);
        match payload[1] {
            BAND => vec![BAND, payload[4]],
            walkplay::CMD_BALANCE if walkplay => vec![walkplay::CMD_BALANCE, payload[3]],
            opcode => vec![opcode],
        }
    }

    fn register_reply(&self, request: &[u8]) -> Option<Vec<u8>> {
        if request[1] == VERSION {
            return Some([&[READ, VERSION, 3], b"DEV".as_slice()].concat());
        }
        let mut reply = self.ram.get(&self.register_address(request))?.clone();
        reply[0] = READ;
        if request[1] == BAND {
            // Bands echo the request's nonce where a write carries its length.
            reply[2] = request[2];
        }
        Some(reply)
    }

    fn dawn_register(&self, command: u8) -> u8 {
        self.ram.get([command].as_slice()).map_or(0, |v| v[0])
    }
}

/// Write payloads that put the controls in their out-of-the-box state.
fn default_controls(profile: &DeviceProfile) -> Vec<Vec<u8>> {
    let cayin = |control: Ru3Control, value| {
        control
            .write_packet(value)
            .expect("default control values are in range")
            .payload
    };
    let fiio = |command, value: &[u8]| {
        let mut payload = vec![
            FIIO_WRITE[0],
            FIIO_WRITE[1],
            0,
            0,
            command,
            value.len() as u8,
        ];
        payload.extend(value);
        payload.extend([0, FIIO_END]);
        payload
    };
    match profile.controls {
        Some(Controls::Walkplay) => vec![
            vec![WRITE, walkplay::CMD_FILTER_MODE, 1, 1],
            vec![WRITE, walkplay::CMD_AMP_MODE, 1, 0],
            vec![WRITE, walkplay::CMD_GAIN_MODE, 1, 0],
            vec![WRITE, walkplay::CMD_MIC_VOLUME, 2, 128, 0],
            vec![WRITE, walkplay::CMD_BALANCE, 4, 0, 0, 0, 0],
            vec![WRITE, walkplay::CMD_BALANCE, 4, 1, 0, 0, 0],
        ],
        Some(Controls::Cayin) => vec![
            cayin(Ru3Control::EqMode, 9),
            cayin(Ru3Control::Volume, 50),
            cayin(Ru3Control::OutputMode, 0),
            cayin(Ru3Control::Gain, 0),
            cayin(Ru3Control::Balance, 0),
            cayin(Ru3Control::Filter, 0),
            cayin(Ru3Control::Brightness, 5),
            cayin(Ru3Control::AutoOff, 2),
            cayin(Ru3Control::Theme, 0),
            cayin(Ru3Control::Uac, 1),
        ],
        // Volume, microphone, USB audio class.
        Some(Controls::Ja11) => vec![fiio(0x02, &[30]), fiio(0x12, &[1]), fiio(0x20, &[1])],
        Some(Controls::Melody) => (1..=3u8)
            .zip(profile.protocol.user_eq_slots())
            .map(|(number, slot)| {
                fiio(
                    FIIO_NAME,
                    &[&[*slot], format!("USER{number}").as_bytes()].concat(),
                )
            })
            .collect(),
        Some(Controls::DawnPro) | None => Vec::new(),
    }
}

impl DeviceIo for Emulator {
    async fn write(&mut self, data: &[u8]) -> Result<(), String> {
        let (_, payload) = data.split_first().ok_or("Missing HID report ID")?;
        self.receive(payload);
        Ok(())
    }

    async fn read(&mut self, _timeout_ms: i32) -> Result<Vec<u8>, String> {
        Ok(self.replies.pop_front().unwrap_or_default())
    }

    fn reads_include_report_id(&self) -> bool {
        true
    }

    async fn sleep_ms(&mut self, _ms: u64) {}
}

const DAWN_FILTER: u8 = 0x01;
const DAWN_GAIN: u8 = 0x02;
const DAWN_VOLUME: u8 = 0x04;
const DAWN_LED: u8 = 0x06;
const DAWN_READ_VOLUME: u8 = 0xA2;
const DAWN_READ_SETTINGS: u8 = 0xA3;

impl DawnProIo for Emulator {
    fn write(&mut self, report: &[u8; dawn_pro::OUTPUT_LEN]) -> Result<(), String> {
        let (command, value) = (report[3], report[4]);
        match command {
            DAWN_READ_VOLUME | DAWN_READ_SETTINGS => {
                self.ram.insert(vec![0], vec![command]);
            }
            _ => {
                self.ram.insert(vec![command], vec![value]);
                // The original Dawn Pro has no save command: settings stick.
                self.flash = self.ram.clone();
            }
        }
        Ok(())
    }

    fn get_input_report(
        &mut self,
        report: &mut [u8; dawn_pro::INPUT_LEN],
    ) -> Result<usize, String> {
        let command = self.dawn_register(0);
        let register = |command| self.dawn_register(command);
        *report = match command {
            DAWN_READ_VOLUME => [0, 0xA0, 0xA5, command, 0, register(DAWN_VOLUME), 0, 0, 0],
            _ => [
                0,
                0xA0,
                0xA5,
                command,
                register(DAWN_FILTER),
                register(DAWN_GAIN),
                register(DAWN_LED),
                0,
                0,
            ],
        };
        Ok(report.len())
    }

    fn sleep_ms(&mut self, _ms: u64) {}
}

/// A gentle, recognizable curve so a simulated DAC never looks unread.
pub fn demo_eq(bands: usize) -> PEQData {
    const GAINS: [f64; 10] = [2.5, 1.5, -1.5, -3.5, -2.0, 0.5, 3.0, 2.0, -1.0, -4.0];
    PEQData {
        global_gain: -4.0,
        filters: (0..bands)
            .map(|index| Filter {
                gain: GAINS[index % GAINS.len()],
                ..Filter::enabled(index as u8, index < 8)
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::dawn_pro::DawnPro;
    use crate::device::{block_on, DeviceSession, SUPPORTED_DEVICES};

    fn profile(controls: Controls) -> &'static DeviceProfile {
        SUPPORTED_DEVICES
            .iter()
            .find(|profile| profile.controls == Some(controls))
            .expect("catalog has the control family")
    }

    #[test]
    fn dawn_pro_controls_apply_and_read_back() {
        let mut dac = Emulator::new(profile(Controls::DawnPro), &demo_eq(0)).unwrap();
        let mut dawn = DawnPro::new(&mut dac);
        dawn.set_filter(3).unwrap();
        dawn.set_gain(true).unwrap();
        dawn.set_volume(20).unwrap();
        dawn.set_led(2).unwrap();
        let settings = dawn.settings().unwrap();
        assert_eq!(
            (settings.filter, settings.high_gain, settings.led),
            (3, true, 2)
        );
        assert_eq!(dawn.volume().unwrap().step, 20);
    }

    #[test]
    fn unsaved_changes_are_lost_on_a_power_cycle() {
        let profile = profile(Controls::Walkplay);
        let demo = demo_eq(profile.caps.num_bands);
        let mut dac = Emulator::new(profile, &demo).unwrap();
        let mut flat = demo;
        flat.filters.iter_mut().for_each(|filter| filter.gain = 0.0);
        flat.global_gain = -1.0;

        let read = |dac: &mut Emulator| {
            let mut session = DeviceSession::from_io(dac.clone(), profile, None, 0);
            block_on(session.pull()).unwrap().global_gain
        };
        let mut session = DeviceSession::from_io(dac.clone(), profile, None, 0);
        block_on(session.live_apply(flat)).unwrap();
        dac = session.io;
        assert_eq!(read(&mut dac), -1.0);
        dac.power_cycle();
        assert_eq!(read(&mut dac), -4.0);
    }
}
