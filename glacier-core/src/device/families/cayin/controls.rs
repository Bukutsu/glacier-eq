// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Cayin RU3 device settings: one-byte registers read with `80 op 00` and
//! written with `01 op len value...`; the reply carries the value in byte 3.
//! Source: minhdaolesoez/cayin-protocol `client.ts`/`packets.ts` (see the
//! parent module), matching Cayin Control Web's RU3 settings pages.

use super::{command, READ, WRITE};
use crate::device::Packet;
use serde::Deserialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ru3Control {
    /// 0 off, 1-7 built-in presets, 8 custom GEQ, 9 custom PEQ.
    EqMode,
    /// Hardware volume, 0-100.
    Volume,
    /// 0 STD, 1 HYP. Write-only on firmware V1.0.3.
    WorkMode,
    /// 0 PO (headphone), 1 LO (line out, fixed level).
    OutputMode,
    /// Analog gain: 0 low, 1 high.
    Gain,
    /// -10 (L10) to 10 (R10).
    Balance,
    /// ES9069Q reconstruction filter, 0-7.
    Filter,
    /// Screen brightness, 1-9 (wire value + 1).
    Brightness,
    /// Screen timeout: 0-5 = 10-60 s, 6 = never.
    AutoOff,
    /// Screen theme: 0 or 2.
    Theme,
    /// 0 UAC 1.0, 1 UAC 2.0. Writing re-enumerates the DAC.
    Uac,
}

impl Ru3Control {
    /// Every control, in read order.
    pub const ALL: [Self; 11] = [
        Self::EqMode,
        Self::Volume,
        Self::WorkMode,
        Self::OutputMode,
        Self::Gain,
        Self::Balance,
        Self::Filter,
        Self::Brightness,
        Self::AutoOff,
        Self::Theme,
        Self::Uac,
    ];

    fn opcode(self) -> u8 {
        match self {
            Self::EqMode => 0x1A,
            Self::Volume => 0x23,
            Self::WorkMode => 0x1D,
            Self::OutputMode => 0x22,
            Self::Gain => 0x03,
            Self::Balance => 0x16,
            Self::Filter => 0x11,
            Self::Brightness => 0x1F,
            Self::AutoOff => 0x20,
            Self::Theme => 0x24,
            Self::Uac => 0x1E,
        }
    }

    pub fn range(self) -> (i16, i16) {
        match self {
            Self::EqMode => (0, 9),
            Self::Volume => (0, 100),
            Self::Balance => (-10, 10),
            Self::Filter => (0, 7),
            Self::Brightness => (1, 9),
            Self::AutoOff => (0, 6),
            Self::Theme => (0, 2),
            Self::WorkMode | Self::OutputMode | Self::Gain | Self::Uac => (0, 1),
        }
    }

    pub fn readable(self) -> bool {
        self != Self::WorkMode
    }

    /// Whether a readback can confirm a write. A UAC switch re-enumerates
    /// the DAC before it could answer.
    pub fn verifiable(self) -> bool {
        self.readable() && self != Self::Uac
    }

    pub fn read_request(self) -> Packet {
        command(READ, self.opcode(), &[])
    }

    pub fn write_packet(self, value: i16) -> Result<Packet, String> {
        let (min, max) = self.range();
        if !(min..=max).contains(&value) || (self == Self::Theme && value == 1) {
            return Err(format!("{self:?} value {value} is out of range"));
        }
        let body = match self {
            // Left balance is a little-endian -1..-10 in four bytes.
            Self::Balance if value < 0 => vec![value as u8, 0xFF, 0xFF, 0xFF],
            Self::Brightness => vec![value as u8 + 1],
            _ => vec![value as u8],
        };
        Ok(command(WRITE, self.opcode(), &body))
    }

    pub fn parse(self, data: &[u8]) -> Option<i16> {
        if data.len() < 4 || data[0] != READ || data[1] != self.opcode() {
            return None;
        }
        let raw = data[3];
        let value = match self {
            Self::Balance => match raw {
                0..=10 => raw as i16,
                246..=255 => raw as i16 - 256,
                _ => return None,
            },
            // Factory-fresh units may read 1; the reference clamps.
            Self::Brightness => (raw as i16 - 1).clamp(1, 9),
            _ => raw as i16,
        };
        let (min, max) = self.range();
        (min..=max).contains(&value).then_some(value)
    }
}

/// `01 01 00`: commits staged EQ and control state to non-volatile flash.
pub(crate) fn save_to_flash_packet() -> Packet {
    command(WRITE, super::CMD_SAVE_EQ_TO_FLASH, &[])
}

pub(crate) fn firmware_request() -> Packet {
    command(READ, super::CMD_FIRMWARE_VERSION, &[])
}

/// Null-terminated ASCII from byte 3, e.g. "V1.0.3".
pub(crate) fn parse_firmware(data: &[u8]) -> Option<String> {
    if data.len() < 4 || data[0] != READ || data[1] != super::CMD_FIRMWARE_VERSION {
        return None;
    }
    let version: String = data[3..]
        .iter()
        .take_while(|byte| **byte != 0)
        .filter(|byte| byte.is_ascii_graphic())
        .map(|byte| *byte as char)
        .collect();
    (!version.is_empty()).then_some(version)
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

    #[test]
    fn frames_match_the_reference_port() {
        assert_eq!(
            hex(&Ru3Control::Balance.write_packet(-3).unwrap()),
            format!("011604fdffffff{}", "0".repeat(112))
        );
        assert_eq!(
            hex(&Ru3Control::Balance.write_packet(4).unwrap()),
            format!("01160104{}", "0".repeat(118))
        );
        assert_eq!(
            hex(&Ru3Control::Volume.read_request()),
            format!("802300{}", "0".repeat(120))
        );
        assert_eq!(
            hex(&Ru3Control::Brightness.write_packet(5).unwrap()),
            format!("011f0106{}", "0".repeat(118))
        );
        assert!(Ru3Control::Theme.write_packet(1).is_err());
        assert!(Ru3Control::Volume.write_packet(101).is_err());
    }

    #[test]
    fn decodes_replies() {
        assert_eq!(Ru3Control::Balance.parse(&[0x80, 0x16, 1, 0xF6]), Some(-10));
        assert_eq!(Ru3Control::Balance.parse(&[0x80, 0x16, 1, 11]), None);
        assert_eq!(Ru3Control::Brightness.parse(&[0x80, 0x1F, 1, 1]), Some(1));
        assert_eq!(Ru3Control::Volume.parse(&[0x80, 0x22, 1, 5]), None);
        assert_eq!(
            parse_firmware(b"\x80\x0c\x07V1.0.3\0\0"),
            Some("V1.0.3".into())
        );
    }
}
