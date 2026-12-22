// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Walkplay utility controls (`Controls::Walkplay`): firmware version, DAC
//! filter, amp and gain mode, balance, mic volume, factory reset.

use super::{
    WalkplayProtocol, CMD_AMP_MODE, CMD_BALANCE, CMD_FILTER_MODE, CMD_FLASH_EQ, CMD_GAIN_MODE,
    CMD_MIC_VOLUME, CMD_VERSION, END, HID_INTERVAL_MS, READ, WRITE,
};
use crate::device::profile::Controls;
use crate::device::session::{DeviceIo, DeviceSession};
use crate::device::Packet;
use crate::error::{DeviceError, ErrorKind};
use serde::{Deserialize, Serialize};

const UTILITY_READ_ATTEMPTS: usize = 25;
const UTILITY_READ_RETRIES: usize = 3;
/// After a flash commit the DAC ignores writes for about 100 ms and reads for
/// about 200 ms (measured on an EPZ TP35 Pro: a write 50 ms after the commit
/// was dropped, one 100 ms after it landed). Nothing may be sent sooner.
const FLASH_SETTLE_MS: u64 = 250;

/// Reconstruction filters, by their register value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DacFilterMode {
    #[serde(rename = "FAST-LL")]
    FastLowLatency = 1,
    #[serde(rename = "FAST-PC")]
    FastPhaseCompensated = 2,
    #[serde(rename = "Slow-LL")]
    SlowLowLatency = 3,
    #[serde(rename = "Slow-PC")]
    SlowPhaseCompensated = 4,
    #[serde(rename = "NON-OS")]
    NonOversampling = 5,
}

impl DacFilterMode {
    pub const ALL: [Self; 5] = [
        Self::FastLowLatency,
        Self::FastPhaseCompensated,
        Self::SlowLowLatency,
        Self::SlowPhaseCompensated,
        Self::NonOversampling,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::FastLowLatency => "FAST-LL",
            Self::FastPhaseCompensated => "FAST-PC",
            Self::SlowLowLatency => "Slow-LL",
            Self::SlowPhaseCompensated => "Slow-PC",
            Self::NonOversampling => "NON-OS",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.name() == name)
    }

    fn from_wire(value: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| *mode as u8 == value)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DacUtilityState {
    pub supported: bool,
    pub filter_mode: DacFilterMode,
    pub amp_mode_class_ab: bool,
    pub high_gain_mode: bool,
    pub mic_volume_db: i8,
    pub channel_balance: i8,
}

impl DacUtilityState {
    /// What the DAC returns to when its own restore command (`01 17 00`, sent
    /// by the official app's RESET) runs: FAST-LL, Class-AB, centred balance.
    /// That command leaves gain mode and mic volume alone, so they are the
    /// documented low gain and 0 dB.
    fn factory() -> Self {
        Self {
            supported: true,
            filter_mode: DacFilterMode::FastLowLatency,
            amp_mode_class_ab: true,
            high_gain_mode: false,
            mic_volume_db: 0,
            channel_balance: 0,
        }
    }
}

impl Default for DacUtilityState {
    fn default() -> Self {
        Self {
            supported: false,
            filter_mode: DacFilterMode::FastLowLatency,
            amp_mode_class_ab: false,
            high_gain_mode: false,
            mic_volume_db: 0,
            channel_balance: 0,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum UtilityField {
    FilterMode,
    AmpMode,
    GainMode,
    MicVolume,
    Balance,
    All,
}

enum UtilityChange {
    FilterMode(DacFilterMode),
    AmpMode(bool),
    GainMode(bool),
    MicVolume(i8),
    Balance(i8),
}

impl UtilityChange {
    fn field(&self) -> UtilityField {
        match self {
            Self::FilterMode(_) => UtilityField::FilterMode,
            Self::AmpMode(_) => UtilityField::AmpMode,
            Self::GainMode(_) => UtilityField::GainMode,
            Self::MicVolume(_) => UtilityField::MicVolume,
            Self::Balance(_) => UtilityField::Balance,
        }
    }

    fn apply_to(&self, state: &mut DacUtilityState) {
        match self {
            Self::FilterMode(value) => state.filter_mode = *value,
            Self::AmpMode(value) => state.amp_mode_class_ab = *value,
            Self::GainMode(value) => state.high_gain_mode = *value,
            Self::MicVolume(value) => state.mic_volume_db = *value,
            Self::Balance(value) => state.channel_balance = *value,
        }
    }
}

fn utility_state_matches(
    expected: &DacUtilityState,
    actual: &DacUtilityState,
    changed: UtilityField,
) -> bool {
    let mic_volume_matches = if matches!(changed, UtilityField::MicVolume | UtilityField::All) {
        expected.mic_volume_db == actual.mic_volume_db
    } else {
        (i16::from(expected.mic_volume_db) - i16::from(actual.mic_volume_db)).abs() <= 1
    };
    expected.supported == actual.supported
        && expected.filter_mode == actual.filter_mode
        && expected.amp_mode_class_ab == actual.amp_mode_class_ab
        && expected.high_gain_mode == actual.high_gain_mode
        && mic_volume_matches
        && expected.channel_balance == actual.channel_balance
}

impl<I: DeviceIo> DeviceSession<'_, I> {
    pub(crate) async fn walkplay_firmware(&mut self) -> Result<Option<String>, DeviceError> {
        let mut last_err =
            DeviceError::new(ErrorKind::ReadTimeout, "Firmware version read timeout");
        for attempt in 1..=UTILITY_READ_RETRIES {
            self.send(&Packet::new(
                WalkplayProtocol::report_id(),
                vec![READ, CMD_VERSION, END],
            ))
            .await?;
            self.io.sleep_ms(50).await;
            match self
                .read_matching("Firmware version", 20, |data| {
                    data.len() >= 10 && data[0] == READ && data[1] == CMD_VERSION
                })
                .await
            {
                Ok(data) => {
                    let version: String = data
                        .iter()
                        .skip(3)
                        .take(7)
                        .take_while(|byte| byte.is_ascii_graphic())
                        .map(|byte| *byte as char)
                        .collect();
                    return Ok((!version.is_empty()).then_some(version));
                }
                Err(err) => {
                    last_err = err;
                    if attempt < UTILITY_READ_RETRIES {
                        self.drain().await;
                        self.io.sleep_ms(35).await;
                    }
                }
            }
        }
        Err(last_err)
    }

    pub(crate) async fn walkplay_status(&mut self) -> Result<DacUtilityState, DeviceError> {
        self.drain().await;
        let filter = self.read_utility(CMD_FILTER_MODE).await?;
        let filter_mode = filter
            .get(3)
            .copied()
            .ok_or("Filter mode response was incomplete")?;
        let filter_mode = DacFilterMode::from_wire(filter_mode)
            .ok_or_else(|| format!("Unknown filter mode value: {filter_mode}"))?;
        let amp_mode_class_ab = self
            .read_utility(CMD_AMP_MODE)
            .await?
            .get(3)
            .copied()
            .ok_or("Amp mode response was incomplete")?
            == 1;
        let high_gain_mode = self
            .read_utility(CMD_GAIN_MODE)
            .await?
            .get(3)
            .copied()
            .ok_or("Gain mode response was incomplete")?
            == 1;
        let mic_volume_db = self
            .read_utility(CMD_MIC_VOLUME)
            .await?
            .get(4)
            .copied()
            .ok_or("Mic volume response was incomplete")? as i8;
        let left = decode_attenuation(self.read_balance(0).await?)?;
        let right = decode_attenuation(self.read_balance(1).await?)?;
        Ok(DacUtilityState {
            supported: true,
            filter_mode,
            amp_mode_class_ab,
            high_gain_mode,
            mic_volume_db,
            channel_balance: if left > 0 {
                left
            } else {
                right.saturating_neg()
            },
        })
    }

    pub async fn set_filter_mode(
        &mut self,
        mode: DacFilterMode,
    ) -> Result<DacUtilityState, DeviceError> {
        self.require_walkplay()?;
        self.mutate_utility(UtilityChange::FilterMode(mode)).await
    }

    pub async fn set_amp_mode(&mut self, class_ab: bool) -> Result<DacUtilityState, DeviceError> {
        self.require_walkplay()?;
        self.mutate_utility(UtilityChange::AmpMode(class_ab)).await
    }

    pub async fn set_gain_mode(&mut self, high: bool) -> Result<DacUtilityState, DeviceError> {
        self.require_walkplay()?;
        self.mutate_utility(UtilityChange::GainMode(high)).await
    }

    pub async fn set_mic_volume(&mut self, db: i8) -> Result<DacUtilityState, DeviceError> {
        self.require_walkplay()?;
        validate_control_range("Mic volume", db)?;
        self.mutate_utility(UtilityChange::MicVolume(db)).await
    }

    pub async fn set_balance(&mut self, balance: i8) -> Result<DacUtilityState, DeviceError> {
        self.require_walkplay()?;
        validate_control_range("Balance", balance)?;
        self.mutate_utility(UtilityChange::Balance(balance)).await
    }

    async fn mutate_utility(
        &mut self,
        change: UtilityChange,
    ) -> Result<DacUtilityState, DeviceError> {
        let field = change.field();
        let previous = self.walkplay_status().await?;
        let mut expected = previous.clone();
        change.apply_to(&mut expected);

        let staged = match &change {
            UtilityChange::FilterMode(mode) => self.stage_filter_mode(*mode).await,
            UtilityChange::AmpMode(value) => {
                self.stage(WalkplayProtocol::build_amp_mode_write_packet(*value))
                    .await
            }
            UtilityChange::GainMode(value) => {
                self.stage(WalkplayProtocol::build_gain_mode_write_packet(*value))
                    .await
            }
            UtilityChange::MicVolume(value) => {
                self.stage(WalkplayProtocol::build_mic_volume_write_packet(*value))
                    .await
            }
            UtilityChange::Balance(value) => self.stage_balance(*value).await,
        };
        if let Err(error) = staged {
            return Err(self.restore_utilities(&previous, error, field).await);
        }
        if let Err(error) = self.commit_controls().await {
            return Err(self.restore_utilities(&previous, error, field).await);
        }

        let actual = match self.walkplay_status().await {
            Ok(actual) => actual,
            Err(error) => return Err(self.restore_utilities(&previous, error, field).await),
        };
        if !utility_state_matches(&expected, &actual, field) {
            let error =
                format!("Control verification failed: expected {expected:?}, got {actual:?}")
                    .into();
            return Err(self.restore_utilities(&previous, error, field).await);
        }
        Ok(actual)
    }

    pub(crate) async fn walkplay_reset_controls(&mut self) -> Result<DacUtilityState, DeviceError> {
        self.require_walkplay()?;
        // Every register is written first and one flash commit follows. A
        // commit between registers makes the DAC drop the next write, which
        // is how a reset used to leave most settings unchanged. A failure
        // part-way still leaves earlier registers changed, so capture what is
        // there now and put it back, the way persistent_push and apply_ram
        // roll back a failed EQ write.
        let previous = self.walkplay_status().await?;
        match self
            .apply_and_verify_utilities(&DacUtilityState::factory())
            .await
        {
            Ok(state) => Ok(state),
            Err(error) => Err(self
                .restore_utilities(&previous, error, UtilityField::All)
                .await),
        }
    }

    /// Re-applies a captured utility state after a reset failed part-way, and
    /// names the outcome in the error the caller reports.
    async fn restore_utilities(
        &mut self,
        previous: &DacUtilityState,
        cause: DeviceError,
        changed: UtilityField,
    ) -> DeviceError {
        match self.apply_and_verify_utilities_for(previous, changed).await {
            Ok(_) => cause.note("previous settings restored"),
            Err(restore) => {
                cause.note(format!("restoring the previous settings failed: {restore}"))
            }
        }
    }

    /// Writes all five settings 16 ms apart, commits once, then verifies.
    /// A successful transport write does not prove the DAC accepted a report.
    async fn apply_and_verify_utilities(
        &mut self,
        state: &DacUtilityState,
    ) -> Result<DacUtilityState, DeviceError> {
        self.apply_and_verify_utilities_for(state, UtilityField::All)
            .await
    }

    async fn apply_and_verify_utilities_for(
        &mut self,
        state: &DacUtilityState,
        changed: UtilityField,
    ) -> Result<DacUtilityState, DeviceError> {
        self.stage_filter_mode(state.filter_mode).await?;
        self.stage(WalkplayProtocol::build_amp_mode_write_packet(
            state.amp_mode_class_ab,
        ))
        .await?;
        self.stage(WalkplayProtocol::build_gain_mode_write_packet(
            state.high_gain_mode,
        ))
        .await?;
        self.stage(WalkplayProtocol::build_mic_volume_write_packet(
            state.mic_volume_db,
        ))
        .await?;
        self.stage_balance(state.channel_balance).await?;
        self.commit_controls().await?;
        let actual = self.walkplay_status().await?;
        if !utility_state_matches(state, &actual, changed) {
            return Err(
                format!("Control verification failed: expected {state:?}, got {actual:?}").into(),
            );
        }
        Ok(actual)
    }

    /// The official app's RESET control step: `01 17 00` restores filter, amp
    /// mode and balance to the DAC's defaults. That command leaves gain mode
    /// and mic volume alone, so those are written too.
    pub(crate) async fn walkplay_factory_reset_controls(&mut self) -> Result<(), DeviceError> {
        self.require_walkplay()?;
        self.stage(WalkplayProtocol::build_restore_defaults_packet())
            .await?;
        self.io.sleep_ms(FLASH_SETTLE_MS).await;
        self.apply_and_verify_utilities(&DacUtilityState::factory())
            .await
            .map(|_| ())
    }

    fn require_walkplay(&self) -> Result<(), DeviceError> {
        if self.profile.controls == Some(Controls::Walkplay) {
            Ok(())
        } else {
            Err(format!(
                "{} does not support Walkplay utility controls",
                self.profile.name
            )
            .into())
        }
    }

    async fn read_utility(&mut self, cmd: u8) -> Result<Vec<u8>, DeviceError> {
        let min_len = if cmd == CMD_MIC_VOLUME { 5 } else { 4 };
        let mut last_err = DeviceError::new(
            ErrorKind::ReadTimeout,
            format!("Utility register {cmd} read timeout"),
        );
        for attempt in 1..=UTILITY_READ_RETRIES {
            self.send(&Packet::new(
                WalkplayProtocol::report_id(),
                WalkplayProtocol::build_utility_read_request(cmd),
            ))
            .await?;
            match self
                .read_matching("Utility register", UTILITY_READ_ATTEMPTS, |data| {
                    data.len() >= min_len && data[0] == READ && data[1] == cmd
                })
                .await
            {
                Ok(data) => return Ok(data),
                Err(err) => {
                    last_err = err;
                    if attempt < UTILITY_READ_RETRIES {
                        self.drain().await;
                        self.io.sleep_ms(35).await;
                    }
                }
            }
        }
        Err(last_err)
    }

    async fn read_balance(&mut self, channel: u8) -> Result<u8, DeviceError> {
        let mut last_err = DeviceError::new(
            ErrorKind::ReadTimeout,
            format!("Balance register {channel} read timeout"),
        );
        for attempt in 1..=UTILITY_READ_RETRIES {
            self.send(&Packet::new(
                WalkplayProtocol::report_id(),
                WalkplayProtocol::build_balance_read_request(channel),
            ))
            .await?;
            match self
                .read_matching("Balance register", UTILITY_READ_ATTEMPTS, |data| {
                    data.len() >= 6
                        && data[0] == READ
                        && data[1] == CMD_BALANCE
                        && data[3] == channel
                })
                .await
            {
                Ok(data) => return Ok(data[5]),
                Err(err) => {
                    last_err = err;
                    if attempt < UTILITY_READ_RETRIES {
                        self.drain().await;
                        self.io.sleep_ms(35).await;
                    }
                }
            }
        }
        Err(last_err)
    }

    /// Sends one register write and waits one HID interval, like the official
    /// app. It does not commit: the caller commits after the last write.
    async fn stage(&mut self, payload: Vec<u8>) -> Result<(), DeviceError> {
        self.send(&Packet::new(WalkplayProtocol::report_id(), payload))
            .await?;
        self.io.sleep_ms(HID_INTERVAL_MS).await;
        Ok(())
    }

    async fn stage_filter_mode(&mut self, mode: DacFilterMode) -> Result<(), DeviceError> {
        self.stage(WalkplayProtocol::build_filter_mode_write_packet(mode as u8))
            .await
    }

    async fn stage_balance(&mut self, balance: i8) -> Result<(), DeviceError> {
        validate_control_range("Balance", balance)?;
        for payload in WalkplayProtocol::build_balance_write_packets(balance) {
            self.stage(payload).await?;
        }
        Ok(())
    }

    /// Persists the staged writes. The DAC then ignores everything for
    /// `FLASH_SETTLE_MS`, so the next request must wait.
    async fn commit_controls(&mut self) -> Result<(), DeviceError> {
        self.send(&Packet::new(
            WalkplayProtocol::report_id(),
            vec![WRITE, CMD_FLASH_EQ, 0],
        ))
        .await?;
        self.io.sleep_ms(FLASH_SETTLE_MS).await;
        Ok(())
    }
}

/// Writes only produce 0 or 241..=255 (256 - attenuation); anything else is
/// not a balance register value.
fn decode_attenuation(raw: u8) -> Result<i8, String> {
    match raw {
        0 => Ok(0),
        241..=255 => Ok((256 - i16::from(raw)) as i8),
        _ => Err(format!("Balance register returned invalid value {raw}")),
    }
}

fn validate_control_range(label: &str, value: i8) -> Result<(), String> {
    if (-15..=15).contains(&value) {
        Ok(())
    } else {
        Err(format!("{label} must be between -15 and 15"))
    }
}
