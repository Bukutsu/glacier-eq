// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! User EQ banks. A write selects its bank before the rollback snapshot, so a
//! failed write restores the bank it overwrote, and it confirms the selection
//! by reading it back.
//!
//! FiiO models select a bank with the preset command and check it once.
//! Melody models (`Controls::Melody`) do the same through their own preset
//! codec, never guess a bank, and select again right before the bands.

use super::{matches_response, preset_packet, RESPONSE_1, RESPONSE_2};
use crate::device::profile::Controls;
use crate::device::session::{DeviceIo, DeviceSession};
use crate::device::Packet;
use crate::error::DeviceError;

const PRESET: u8 = 0x16;
const SAVE: u8 = 0x19;
const EQ_SWITCH: u8 = 0x1A;

fn read_packet(report_id: u8, command: u8) -> Packet {
    Packet::new(
        report_id,
        vec![RESPONSE_1, RESPONSE_2, 0, 0, command, 0, 0, super::END],
    )
}

fn parse_eq_switch(data: &[u8]) -> Option<bool> {
    matches_response(data, EQ_SWITCH, 1).then(|| data[6] != 0)
}

fn parse_preset(data: &[u8]) -> Option<u8> {
    matches_response(data, PRESET, 1).then(|| data[6])
}

impl<I: DeviceIo> DeviceSession<'_, I> {
    pub(crate) fn is_melody(&self) -> bool {
        self.profile.controls == Some(Controls::Melody)
    }

    /// Whether writes must name their bank instead of using a default one.
    pub(crate) fn requires_explicit_bank(&self) -> bool {
        self.is_melody()
    }

    /// Chooses the bank that writes in this session go to.
    pub fn set_write_bank(&mut self, bank: u8) -> Result<(), DeviceError> {
        self.require_bank(bank)?;
        self.write_bank = Some(bank);
        Ok(())
    }

    /// Makes a user bank the active one and confirms it. Returns the bank.
    pub async fn select_bank(&mut self, bank: u8) -> Result<u8, DeviceError> {
        self.require_bank(bank)?;
        if self.is_melody() {
            return self.set_melody_preset(bank).await;
        }
        self.check_filter_count().await?;
        self.drain().await;
        self.switch_preset(bank).await?;
        Ok(bank)
    }

    fn require_bank(&self, bank: u8) -> Result<(), DeviceError> {
        self.require_hardware_eq()?;
        if self.protocol().user_eq_slots().contains(&bank) {
            Ok(())
        } else {
            Err(format!(
                "User EQ bank {bank} is not available on {}",
                self.profile.name
            )
            .into())
        }
    }

    /// Where the next write goes; `None` for DACs without banks.
    pub(crate) fn write_target(&self) -> Result<Option<u8>, DeviceError> {
        match self.write_bank {
            Some(bank) => Ok(Some(bank)),
            None if self.is_melody() => Err("Melody writes require an explicit USER bank".into()),
            None => Ok(self.protocol().write_target_preset()),
        }
    }

    pub(crate) async fn enter_write_bank(&mut self) -> Result<(), DeviceError> {
        let Some(bank) = self.write_target()? else {
            return Ok(());
        };
        if self.is_melody() {
            self.check_filter_count().await?;
            self.set_melody_preset(bank).await?;
            return Ok(());
        }
        self.drain().await;
        self.check_filter_count().await?;
        if self.protocol().requires_eq_switch() {
            self.require_eq_enabled().await?;
        }
        self.drain().await;
        self.switch_preset(bank).await
    }

    /// Runs right before the first band. The bank is already selected and
    /// verified, except that Melody reads can leave it on another preset.
    pub(crate) async fn hold_write_bank(&mut self) -> Result<(), DeviceError> {
        let Some(bank) = self.write_target()? else {
            return Ok(());
        };
        if self.is_melody() {
            self.set_melody_preset(bank).await?;
        }
        self.pause_between_packets().await;
        Ok(())
    }

    pub(crate) async fn save_write_bank(&mut self, bank: u8) -> Result<(), DeviceError> {
        let packet = preset_packet(self.protocol().report_id(), SAVE, bank);
        self.io.write(&packet.framed()).await?;
        self.io
            .sleep_ms(self.protocol().write_timing().commit_step_ms)
            .await;
        if !self.is_melody() {
            return self.verify_preset(bank).await;
        }
        // SAVE has a short acknowledgement, not a normal command echo.
        // This read drains it first; SAVE is not replayed.
        let actual = self.melody_preset().await?;
        if actual != bank {
            return Err(format!("Melody save selected {actual}, expected {bank}").into());
        }
        Ok(())
    }

    /// The official QX13 adapter requires EQ already enabled; the BTR15
    /// adapter enables it implicitly. Do not silently change that separate
    /// setting or report a successful EQ that is still bypassed.
    async fn require_eq_enabled(&mut self) -> Result<(), DeviceError> {
        self.drain().await;
        let request = read_packet(self.protocol().report_id(), EQ_SWITCH);
        let data = self
            .send_and_read(
                "EQ switch",
                &request,
                20,
                0,
                |data| parse_eq_switch(data).is_some(),
                false,
            )
            .await?;
        if parse_eq_switch(&data) == Some(true) {
            Ok(())
        } else {
            Err("EQ is disabled. Enable EQ in FiiO Control before writing with Glacier.".into())
        }
    }

    async fn switch_preset(&mut self, bank: u8) -> Result<(), DeviceError> {
        let packet = preset_packet(self.protocol().report_id(), PRESET, bank);
        self.io.write(&packet.framed()).await?;
        self.pause_between_packets().await;
        self.verify_preset(bank).await
    }

    async fn verify_preset(&mut self, bank: u8) -> Result<(), DeviceError> {
        self.drain().await;
        let request = read_packet(self.protocol().report_id(), PRESET);
        let data = self
            .send_and_read(
                "User bank",
                &request,
                20,
                0,
                |data| parse_preset(data).is_some(),
                false,
            )
            .await?;
        if parse_preset(&data) == Some(bank) {
            Ok(())
        } else {
            Err(format!("User bank verification failed: expected {bank}").into())
        }
    }
}
