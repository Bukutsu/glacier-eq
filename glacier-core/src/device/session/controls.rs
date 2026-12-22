// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Control operations that several families answer, each in its own way.

use super::{DeviceIo, DeviceSession};
use crate::device::{Controls, DacUtilityState};
use crate::error::DeviceError;

impl<I: DeviceIo> DeviceSession<'_, I> {
    /// `None` when the DAC has no version to report.
    pub async fn firmware_version(&mut self) -> Result<Option<String>, DeviceError> {
        match self.profile.controls {
            Some(Controls::Walkplay) => self.walkplay_firmware().await,
            Some(Controls::Melody) => self.melody_firmware().await,
            Some(Controls::Cayin) => self.cayin_firmware().await,
            Some(Controls::Ja11 | Controls::DawnPro) | None => Ok(None),
        }
    }

    /// `supported` is false when the DAC has no utility registers.
    pub async fn utility_status(&mut self) -> Result<DacUtilityState, DeviceError> {
        match self.profile.controls {
            Some(Controls::Walkplay) => self.walkplay_status().await,
            _ => Ok(DacUtilityState::default()),
        }
    }

    /// Returns the utility state afterwards.
    pub async fn reset_controls(&mut self) -> Result<DacUtilityState, DeviceError> {
        match self.profile.controls {
            Some(Controls::Cayin) => {
                self.cayin_reset_controls().await?;
                self.utility_status().await
            }
            _ => self.walkplay_reset_controls().await,
        }
    }

    /// Restores a flat EQ and resets hardware controls to factory defaults.
    pub async fn factory_reset(&mut self) -> Result<(), DeviceError> {
        self.require_open_transaction()?;
        match self.profile.controls {
            Some(Controls::Walkplay) => {
                self.reset_eq().await?;
                self.walkplay_factory_reset_controls().await
            }
            Some(Controls::Cayin) => {
                self.reset_eq().await?;
                self.cayin_reset_controls().await
            }
            _ => Err(format!("{} does not support factory reset", self.profile.name).into()),
        }
    }
}
