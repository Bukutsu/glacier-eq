// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! DAC settings beyond EQ, as numbers with stable IDs, for every family.
//! Frontends render them from one table and never see a protocol.

use std::collections::BTreeMap;

use glacier_core::DeviceError;
use glacier_core::device::dawn_pro::{DawnChange, DawnState};
use glacier_core::device::families::cayin::Ru3Control;
use glacier_core::device::families::fiio::ja11::Ja11Control;
use glacier_core::device::families::fiio::melody;
use glacier_core::device::{Controls, DacFilterMode, DacUtilityState, DeviceIo, DeviceSession};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ControlId {
    /// Index into `DacFilterMode::ALL`, on Walkplay and the original Dawn Pro.
    ReconstructionFilter,
    /// 0 Class-H, 1 Class-AB.
    AmpMode,
    /// 0 low, 1 high.
    Gain,
    /// -15 (left) to 15 (right).
    Balance,
    MicVolume,
    /// Dawn Pro volume step, 0 to 60.
    DawnVolume,
    DawnLed,
    MelodyPreset,
    Ja11(Ja11Control),
    Cayin(Ru3Control),
}

/// Why a change should be confirmed first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Caution {
    /// More than ten steps louder than now.
    MuchLouder,
    /// Can change the output level or drop the USB connection.
    Disruptive,
}

pub type Values = BTreeMap<ControlId, i32>;

#[derive(Clone, Debug, Default)]
pub struct Reading {
    pub values: Values,
    /// Controls that did not answer, with the reason.
    pub errors: BTreeMap<ControlId, String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Applied {
    /// Read back from the DAC.
    Confirmed(Values),
    /// The DAC cannot report this setting.
    Unreadable,
    /// The readback was missing or different.
    Unverified,
}

impl ControlId {
    /// The controls a family has, in display order.
    pub fn all(family: Controls) -> Vec<Self> {
        match family {
            Controls::Walkplay => vec![
                Self::ReconstructionFilter,
                Self::AmpMode,
                Self::Gain,
                Self::Balance,
                Self::MicVolume,
            ],
            Controls::DawnPro => vec![
                Self::ReconstructionFilter,
                Self::Gain,
                Self::DawnVolume,
                Self::DawnLed,
            ],
            Controls::Melody => vec![Self::MelodyPreset],
            Controls::Ja11 => Ja11Control::ALL.map(Self::Ja11).to_vec(),
            Controls::Cayin => Ru3Control::ALL.map(Self::Cayin).to_vec(),
        }
    }

    pub fn range(self) -> (i32, i32) {
        match self {
            Self::ReconstructionFilter => (0, DacFilterMode::ALL.len() as i32 - 1),
            Self::AmpMode | Self::Gain => (0, 1),
            Self::Balance | Self::MicVolume => (-15, 15),
            Self::DawnVolume => (0, 60),
            Self::DawnLed => (0, 2),
            Self::MelodyPreset => (0, i32::from(u8::MAX)),
            Self::Ja11(control) => (0, i32::from(control.max())),
            Self::Cayin(control) => {
                let (min, max) = control.range();
                (i32::from(min), i32::from(max))
            }
        }
    }

    /// Whether the DAC can tell what the setting is now.
    pub fn is_readable(self) -> bool {
        self != Self::MelodyPreset && self != Self::Cayin(Ru3Control::WorkMode)
    }

    /// Whether the DAC drops off USB to apply this.
    pub fn restarts_dac(self) -> bool {
        self == Self::Cayin(Ru3Control::Uac)
    }

    pub fn caution(self, current: Option<i32>, target: i32) -> Option<Caution> {
        match self {
            Self::Ja11(Ja11Control::Volume) | Self::Cayin(Ru3Control::Volume) => current
                .is_some_and(|current| target > current + 10)
                .then_some(Caution::MuchLouder),
            Self::Cayin(Ru3Control::OutputMode | Ru3Control::Uac) => Some(Caution::Disruptive),
            _ => None,
        }
    }
}

fn walkplay_values(state: &DacUtilityState) -> Values {
    let filter = DacFilterMode::ALL
        .iter()
        .position(|mode| *mode == state.filter_mode)
        .expect("ALL lists every filter mode");
    Values::from([
        (ControlId::ReconstructionFilter, filter as i32),
        (ControlId::AmpMode, i32::from(state.amp_mode_class_ab)),
        (ControlId::Gain, i32::from(state.high_gain_mode)),
        (ControlId::Balance, i32::from(state.channel_balance)),
        (ControlId::MicVolume, i32::from(state.mic_volume_db)),
    ])
}

fn dawn_values(state: &DawnState) -> Values {
    Values::from([
        (ControlId::ReconstructionFilter, i32::from(state.filter)),
        (ControlId::Gain, i32::from(state.high_gain)),
        (ControlId::DawnVolume, i32::from(state.volume_step)),
        (ControlId::DawnLed, i32::from(state.led)),
    ])
}

/// Reads every control. One that does not answer is reported in `errors`;
/// only a lost connection fails the whole read.
pub async fn read<I: DeviceIo>(dac: &mut DeviceSession<'_, I>) -> Result<Reading, DeviceError> {
    let mut reading = Reading::default();
    let Some(family) = dac.profile().controls else {
        return Ok(reading);
    };
    match family {
        Controls::Walkplay => reading.values = walkplay_values(&dac.utility_status().await?),
        Controls::DawnPro => reading.values = dawn_values(&dac.dawn_state().await?),
        Controls::Melody => {}
        Controls::Ja11 | Controls::Cayin => {
            for id in ControlId::all(family) {
                if !id.is_readable() {
                    continue;
                }
                match read_one(dac, id).await {
                    Ok(value) => drop(reading.values.insert(id, value)),
                    Err(error) if error.is_disconnected() => return Err(error),
                    Err(error) => drop(reading.errors.insert(id, error.to_string())),
                }
            }
        }
    }
    Ok(reading)
}

async fn read_one<I: DeviceIo>(
    dac: &mut DeviceSession<'_, I>,
    id: ControlId,
) -> Result<i32, DeviceError> {
    match id {
        ControlId::Cayin(control) => dac.cayin_control(control).await.map(i32::from),
        ControlId::Ja11(control) => {
            const ATTEMPTS: usize = 3;
            let mut attempt = 1;
            loop {
                match dac.ja11_control(control).await {
                    Ok(value) => return Ok(i32::from(value)),
                    Err(error) if attempt == ATTEMPTS || error.is_disconnected() => {
                        return Err(error);
                    }
                    Err(_) => dac.pause(400).await,
                }
                attempt += 1;
            }
        }
        _ => Err(format!("{id:?} is not read on its own").into()),
    }
}

/// Changes one control and checks the result where the DAC allows it.
pub async fn apply<I: DeviceIo>(
    dac: &mut DeviceSession<'_, I>,
    id: ControlId,
    value: i32,
) -> Result<Applied, DeviceError> {
    let (min, max) = id.range();
    if !(min..=max).contains(&value) {
        return Err(format!("{id:?} must be {min}..{max}, not {value}").into());
    }
    let on = value != 0;
    let byte = value as u8;
    let family = dac.profile().controls;
    if family == Some(Controls::DawnPro) {
        let change = match id {
            ControlId::ReconstructionFilter => DawnChange::Filter(byte),
            ControlId::Gain => DawnChange::HighGain(on),
            ControlId::DawnVolume => DawnChange::Volume(byte),
            ControlId::DawnLed => DawnChange::Led(byte),
            _ => return Err(format!("{id:?} is not a Dawn Pro control").into()),
        };
        let state = dac.set_dawn_control(change).await?;
        return Ok(Applied::Confirmed(dawn_values(&state)));
    }
    let single = |actual: Option<i32>| match actual {
        Some(actual) => Applied::Confirmed(Values::from([(id, actual)])),
        None if id.is_readable() && !id.restarts_dac() => Applied::Unverified,
        None => Applied::Unreadable,
    };
    let state = match id {
        ControlId::ReconstructionFilter => {
            dac.set_filter_mode(DacFilterMode::ALL[value as usize])
                .await?
        }
        ControlId::AmpMode => dac.set_amp_mode(on).await?,
        ControlId::Gain => dac.set_gain_mode(on).await?,
        ControlId::Balance => dac.set_balance(value as i8).await?,
        ControlId::MicVolume => dac.set_mic_volume(value as i8).await?,
        ControlId::Ja11(control) => {
            let actual = dac.set_ja11_control(control, byte).await?;
            return Ok(single(actual.map(i32::from)));
        }
        ControlId::Cayin(control) => {
            let actual = dac.set_cayin_control(control, value as i16).await?;
            return Ok(single(actual.map(i32::from)));
        }
        ControlId::MelodyPreset => {
            let actual = dac.set_melody_preset(byte).await?;
            return Ok(single(Some(i32::from(actual))));
        }
        ControlId::DawnVolume | ControlId::DawnLed => {
            return Err("These controls require the original Dawn Pro".into());
        }
    };
    Ok(Applied::Confirmed(walkplay_values(&state)))
}

/// Presets a Melody can switch to, in display order.
pub fn melody_presets() -> impl Iterator<Item = i32> {
    melody::PRESETS.into_iter().map(i32::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glacier_core::SUPPORTED_DEVICES;
    use glacier_core::device::block_on;
    use glacier_core::device::emulator::{Emulator, demo_eq};

    const FAMILIES: [Controls; 5] = [
        Controls::Walkplay,
        Controls::DawnPro,
        Controls::Ja11,
        Controls::Melody,
        Controls::Cayin,
    ];

    fn session(family: Controls) -> DeviceSession<'static, Emulator> {
        let profile = SUPPORTED_DEVICES
            .iter()
            .find(|profile| profile.controls == Some(family))
            .unwrap();
        let dac = Emulator::new(profile, &demo_eq(profile.caps.num_bands)).unwrap();
        DeviceSession::from_io(dac, profile, None, 0)
    }

    #[test]
    fn every_readable_control_is_read_within_its_range() {
        for family in FAMILIES {
            let reading = block_on(read(&mut session(family))).unwrap();
            assert_eq!(reading.errors, BTreeMap::new(), "{family:?}");
            for id in ControlId::all(family)
                .into_iter()
                .filter(|id| id.is_readable())
            {
                let (min, max) = id.range();
                let value = reading.values[&id];
                assert!((min..=max).contains(&value), "{id:?} = {value}");
            }
        }
    }

    #[test]
    fn every_control_can_be_set_to_its_maximum() {
        for family in FAMILIES {
            for id in ControlId::all(family) {
                let mut dac = session(family);
                let target = match id {
                    ControlId::MelodyPreset => 240,
                    _ => id.range().1,
                };
                match block_on(apply(&mut dac, id, target)).unwrap() {
                    Applied::Confirmed(values) => assert_eq!(values[&id], target, "{id:?}"),
                    Applied::Unreadable => assert!(!id.is_readable() || id.restarts_dac()),
                    Applied::Unverified => panic!("{id:?} did not read back"),
                }
                assert!(block_on(apply(&mut dac, id, 10_000)).is_err());
            }
        }
    }

    #[test]
    fn loud_jumps_and_disruptive_changes_need_care() {
        for volume in [
            ControlId::Ja11(Ja11Control::Volume),
            ControlId::Cayin(Ru3Control::Volume),
        ] {
            assert_eq!(volume.caution(Some(20), 31), Some(Caution::MuchLouder));
            assert_eq!(volume.caution(Some(20), 30), None);
            assert_eq!(volume.caution(Some(20), 5), None);
            assert_eq!(volume.caution(None, 60), None);
        }
        let output = ControlId::Cayin(Ru3Control::OutputMode);
        assert_eq!(output.caution(Some(0), 1), Some(Caution::Disruptive));
        assert_eq!(ControlId::Ja11(Ja11Control::Uac).caution(Some(0), 1), None);
        assert_eq!(ControlId::Gain.caution(Some(0), 1), None);
    }
}
