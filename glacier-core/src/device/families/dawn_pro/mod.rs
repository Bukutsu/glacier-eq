// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Original Dawn Pro controls, separate from Dawn Pro 2 PEQ.
//! Adapted from Abdul Mateen (RetR0-hex), who reports Windows 10 hardware
//! verification with the original 2FC6:F06A and the standard Windows drivers:
//! https://github.com/RetR0-hex/moondrop-dawn-pro-gui/blob/69f95f669377646da1e9ba931bec9a5dc9b5d40c/moondrop/device.py
//! https://github.com/RetR0-hex/moondrop-dawn-pro-gui/blob/69f95f669377646da1e9ba931bec9a5dc9b5d40c/moondrop/protocol.py
//! Cross-checks for C0 A5 command values (USB-vendor transports, not HID PEQ):
//! https://github.com/frahz/mdrop/blob/98d4e36e70aea3a3fb3b390c1523ade1e3da9bc0/mdrop/src/lib.rs
//! https://github.com/unins0/mddctl/blob/4a96c244e59bf00e6d8ad4feea2f564ffe295237/utils.cpp
//! These implement volume, gain, reconstruction filter and LED, not hardware
//! parametric EQ. Upstream verification is not Glacier EQ hardware testing.

/* Upstream permission notice for the adapted protocol implementation:
MIT License

Copyright (c) 2026 Abdul Mateen

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

---

This project is not affiliated with or endorsed by MOONDROP. "MOONDROP" and
"Dawn Pro" are trademarks of their respective owner.

*/

use crate::device::profile::Controls;
use crate::device::protocol::Protocol;
use crate::device::session::{DeviceIo, DeviceSession};
use crate::error::DeviceError;
use serde::{Deserialize, Serialize};

/// No hardware EQ: the original Dawn Pro has sound controls only.
pub static PROTOCOL: Protocol = Protocol {
    id: "Moondrop Dawn Pro",
    eq: None,
};

pub const VENDOR_ID: u16 = 0x2FC6;
pub const PRODUCT_ID: u16 = 0xF06A;
const INPUT_LEN: usize = 9;
const STATUS: u8 = 0xA3;
const VOLUME: u8 = 0xA2;
const VOLUME_CODES: [u8; 61] = [
    255, 200, 180, 170, 160, 150, 140, 130, 122, 116, 110, 106, 102, 98, 94, 90, 88, 86, 84, 82,
    80, 78, 76, 74, 72, 70, 68, 66, 64, 62, 60, 58, 56, 54, 52, 50, 48, 46, 44, 42, 40, 38, 36, 34,
    32, 30, 28, 26, 24, 22, 20, 18, 16, 14, 12, 10, 8, 6, 4, 2, 0,
];

/// Everything the original Dawn Pro reports about itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct DawnState {
    pub filter: u8,
    pub high_gain: bool,
    pub led: u8,
    /// 0 (quietest) to 60.
    pub volume_step: u8,
    /// Attenuation code behind the step.
    pub volume_raw: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DawnChange {
    Filter(u8),
    HighGain(bool),
    Led(u8),
    /// Volume step, 0..60.
    Volume(u8),
}

impl DawnChange {
    fn validate(self) -> Result<(), String> {
        let (label, value, max) = match self {
            Self::Filter(value) => ("filter", value, 4),
            Self::Led(value) => ("LED mode", value, 2),
            Self::Volume(value) => ("volume step", value, 60),
            Self::HighGain(_) => return Ok(()),
        };
        if value > max {
            return Err(format!("Dawn Pro {label} must be 0..{max}"));
        }
        Ok(())
    }
}

/// Attenuation code for a volume step (0..=60), if the step exists.
pub fn volume_code(step: u8) -> Option<u8> {
    VOLUME_CODES.get(usize::from(step)).copied()
}

impl<I: DeviceIo> DeviceSession<'_, I> {
    fn require_dawn_pro(&self) -> Result<(), DeviceError> {
        if self.profile.controls == Some(Controls::DawnPro) {
            Ok(())
        } else {
            Err("These controls require the original Dawn Pro (2FC6:F06A)".into())
        }
    }

    pub async fn dawn_state(&mut self) -> Result<DawnState, DeviceError> {
        self.require_dawn_pro()?;
        let (filter, high_gain, led) = self.dawn_settings().await?;
        let (volume_raw, volume_step) = self.dawn_volume().await?;
        Ok(DawnState {
            filter,
            high_gain,
            led,
            volume_step,
            volume_raw,
        })
    }

    /// Applies one change, checks that it stuck, and returns the new state.
    pub async fn set_dawn_control(&mut self, change: DawnChange) -> Result<DawnState, DeviceError> {
        self.require_dawn_pro()?;
        change.validate()?;
        match change {
            DawnChange::Filter(value) => {
                self.dawn_send(0x01, value).await?;
                verify("filter", value, self.dawn_settings().await?.0)?;
            }
            DawnChange::HighGain(high) => {
                self.dawn_send(0x02, u8::from(high)).await?;
                // Gain changes rescale the analog output. Re-latch the current
                // volume, as the hardware-verified reference does, without
                // changing its value.
                self.dawn_send(VOLUME, 0).await?;
                verify(
                    "gain",
                    u8::from(high),
                    u8::from(self.dawn_settings().await?.1),
                )?;
            }
            DawnChange::Led(value) => {
                self.dawn_send(0x06, value).await?;
                verify("LED", value, self.dawn_settings().await?.2)?;
            }
            DawnChange::Volume(step) => {
                let code = VOLUME_CODES[usize::from(step)];
                self.dawn_send(0x04, code).await?;
                verify("volume attenuation", code, self.dawn_volume().await?.0)?;
            }
        }
        self.dawn_state().await
    }

    async fn dawn_send(&mut self, command: u8, value: u8) -> Result<(), DeviceError> {
        self.io
            .write(&[0, 0xC0, 0xA5, command, value, 0, 0, 0])
            .await?;
        self.io.sleep_ms(100).await;
        Ok(())
    }

    async fn dawn_query(&mut self, command: u8) -> Result<Vec<u8>, DeviceError> {
        let mut reply = Vec::new();
        // The device holds its latest reply, not a queue. Alternate requests
        // and reads to allow a preceding command's response to settle.
        for attempt in 0..6 {
            if attempt % 2 == 0 {
                self.dawn_send(command, 0).await?;
            } else {
                self.io.sleep_ms(100).await;
            }
            reply = self.io.input_report(INPUT_LEN).await?;
            if reply.len() != INPUT_LEN {
                return Err(format!(
                    "Unexpected Dawn Pro input report: expected {INPUT_LEN} bytes, got {}",
                    reply.len()
                )
                .into());
            }
            if reply[..4] == [0, 0xA0, 0xA5, command] {
                return Ok(reply);
            }
        }
        Err(format!("Dawn Pro reply did not match command 0x{command:02X}: {reply:02X?}").into())
    }

    /// Filter, high gain, LED mode.
    async fn dawn_settings(&mut self) -> Result<(u8, bool, u8), DeviceError> {
        let reply = self.dawn_query(STATUS).await?;
        if reply[4] > 4 || reply[5] > 1 || reply[6] > 2 {
            return Err(format!("Unknown Dawn Pro settings: {reply:02X?}").into());
        }
        Ok((reply[4], reply[5] == 1, reply[6]))
    }

    /// Attenuation code and the nearest volume step.
    async fn dawn_volume(&mut self) -> Result<(u8, u8), DeviceError> {
        let raw = self.dawn_query(VOLUME).await?[5];
        let step = VOLUME_CODES
            .iter()
            .enumerate()
            .min_by_key(|(_, code)| code.abs_diff(raw))
            .map(|(index, _)| index as u8)
            .expect("volume table is nonempty");
        Ok((raw, step))
    }
}

fn verify(label: &str, expected: u8, actual: u8) -> Result<(), String> {
    if expected != actual {
        return Err(format!(
            "Dawn Pro did not apply {label}: wrote {expected}, read back {actual}"
        ));
    }
    Ok(())
}
