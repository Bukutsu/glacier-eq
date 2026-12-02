// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Cayin RU3 settings over the shared session (native HID and WebHID).

use super::{DeviceIo, DeviceSession};
use crate::device::families::cayin::{self, Ru3Control};
use crate::device::profile::Controls;
use crate::device::Packet;

/// The reference port tries a register read three times, 400 ms each.
const READ_ATTEMPTS: usize = 3;
const READ_POLLS: usize = 7;
const RETRY_MS: u64 = 35;
const COMMAND_GAP_MS: u64 = 25;
/// The DAC ignores commands while it writes flash after a restore.
const RESTORE_SETTLE_MS: u64 = 250;

impl<I: DeviceIo> DeviceSession<'_, I> {
    fn require_cayin(&self) -> Result<(), String> {
        self.require_open_transaction()?;
        if self.profile.controls == Some(Controls::Cayin) {
            Ok(())
        } else {
            Err("These controls require a Cayin RU3".into())
        }
    }

    async fn cayin_query(
        &mut self,
        label: &str,
        request: &Packet,
        matches: impl Fn(&[u8]) -> bool,
    ) -> Result<Vec<u8>, String> {
        let mut last = format!("{label} read timeout");
        for attempt in 1..=READ_ATTEMPTS {
            self.drain().await;
            self.send(request).await?;
            match self.read_matching(label, READ_POLLS, &matches).await {
                Ok(data) => return Ok(data),
                Err(error) => last = error.into(),
            }
            if attempt < READ_ATTEMPTS {
                self.io.sleep_ms(RETRY_MS).await;
            }
        }
        Err(last)
    }

    pub async fn cayin_control(&mut self, control: Ru3Control) -> Result<i16, String> {
        self.require_cayin()?;
        if !control.readable() {
            return Err(format!("Cayin RU3 {control:?} cannot be read back"));
        }
        let label = format!("Cayin RU3 {control:?}");
        let data = self
            .cayin_query(&label, &control.read_request(), |data| {
                control.parse(data).is_some()
            })
            .await?;
        control
            .parse(&data)
            .ok_or_else(|| format!("{label} reply could not be parsed"))
    }

    /// Sends one write. `None` means the setting cannot be read back to
    /// confirm it (work mode, UAC) or the readback disagreed.
    pub async fn set_cayin_control(
        &mut self,
        control: Ru3Control,
        value: i16,
    ) -> Result<Option<i16>, String> {
        self.require_cayin()?;
        let packet = control.write_packet(value)?;
        self.send(&packet).await?;
        self.io.sleep_ms(COMMAND_GAP_MS).await;
        if !control.verifiable() {
            return Ok(None);
        }
        let actual = self.cayin_control(control).await?;
        Ok((actual == value).then_some(actual))
    }

    /// Restores the DAC filter, amp mode and balance with `01 17 00`, which
    /// leaves gain alone, so gain is set to low as well. Balance and gain
    /// are read back; the filter default is not known, so it is only logged.
    pub async fn cayin_reset_controls(&mut self) -> Result<(), String> {
        self.require_cayin()?;
        self.send(&cayin::restore_defaults_packet()).await?;
        self.io.sleep_ms(RESTORE_SETTLE_MS).await;
        if self.set_cayin_control(Ru3Control::Gain, 0).await? != Some(0) {
            return Err("Reset: gain did not read back as low".into());
        }
        let balance = self.cayin_control(Ru3Control::Balance).await?;
        let filter = self.cayin_control(Ru3Control::Filter).await?;
        log::info!("Cayin RU3 reset: balance {balance}, DAC filter {filter}");
        if balance != 0 {
            return Err(format!("Reset: balance reads {balance}, expected 0"));
        }
        Ok(())
    }

    /// A flat EQ saved to the DAC, then the controls reset.
    pub async fn cayin_factory_reset(&mut self) -> Result<(), String> {
        self.require_cayin()?;
        self.reset_eq().await?;
        self.cayin_reset_controls().await
    }

    pub(crate) async fn cayin_firmware(&mut self) -> Result<Option<String>, String> {
        self.require_cayin()?;
        let data = self
            .cayin_query("Firmware version", &cayin::firmware_request(), |data| {
                cayin::parse_firmware(data).is_some()
            })
            .await?;
        Ok(cayin::parse_firmware(&data))
    }
}
