// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Emulated DACs, one per catalog model, for development without hardware.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard};

use glacier_core::device::capabilities::DeviceCapabilities;
use glacier_core::device::emulator::{Emulator, demo_eq};
use glacier_core::device::{
    Controls, Device, DeviceIdentity, DeviceProfile, Progress, SUPPORTED_DEVICES,
};
use glacier_core::{DeviceError, FilterType, PEQData};

use super::{Session, Transport, run_session};

const PATH_PREFIX: &str = "emulated:";

/// A generic Walkplay-style DAC with wide limits.
static DUMMY: DeviceProfile = DeviceProfile {
    name: "Glacier Dummy DAC",
    protocol: &glacier_core::device::families::walkplay::PROTOCOL,
    vendor_id: 0x3302,
    product_id: Some(0x43e6),
    status: "Emulated",
    family: "Walkplay",
    caps: DeviceCapabilities {
        num_bands: 10,
        global_gain_range: (-16, 16),
        band_gain_range: (-16.0, 16.0),
        freq_range: (20, 20000),
        q_range: (0.1, 10.0),
        supported_filter_types: FilterType::ALL,
        supports_per_band_enable: false,
        supports_ram_apply: true,
        dsp_sample_rate: 96000.0,
        gain_tolerance: 0.15,
        freq_tolerance: 1,
        q_tolerance: 0.05,
        integer_preamp: true,
    },
    controls: Some(Controls::Walkplay),
    spec: None,
};

static DACS: LazyLock<Mutex<HashMap<String, Emulator>>> = LazyLock::new(Mutex::default);

fn dacs() -> MutexGuard<'static, HashMap<String, Emulator>> {
    DACS.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn is_emulated(path: &str) -> bool {
    path.starts_with(PATH_PREFIX)
}

/// The dummy DAC first, then every catalog model by name.
pub fn devices() -> Vec<Device> {
    let mut models: Vec<&'static DeviceProfile> = Vec::new();
    for profile in SUPPORTED_DEVICES {
        let known = |model: &&DeviceProfile| {
            model.name == profile.name && model.protocol == profile.protocol
        };
        if !models.iter().any(known) {
            models.push(profile);
        }
    }
    models.sort_by_key(|profile| profile.name.to_lowercase());
    std::iter::once(&DUMMY)
        .chain(models)
        .enumerate()
        .map(|(index, profile)| Device {
            path: format!("{PATH_PREFIX}{index}"),
            vendor_id: profile.vendor_id,
            product_id: profile.product_id.unwrap_or(0),
            manufacturer: "Glacier".to_string(),
            product_string: "Emulated DAC".to_string(),
            profile,
        })
        .collect()
}

fn find(device: &DeviceIdentity) -> Result<&'static DeviceProfile, DeviceError> {
    devices()
        .into_iter()
        .find(|known| known.identity() == *device)
        .map(|known| known.profile)
        .ok_or_else(|| DeviceError::disconnected(format!("Device not found: {}", device.path)))
}

fn take(device: &DeviceIdentity) -> Result<(Emulator, &'static DeviceProfile), DeviceError> {
    let profile = find(device)?;
    let dac = match dacs().remove(&device.path) {
        Some(dac) => dac,
        None => Emulator::new(profile, &demo_eq(profile.caps.num_bands))?,
    };
    Ok((dac, profile))
}

/// What the DAC would play now, without a session. For tests.
pub fn playing(device: &DeviceIdentity) -> Result<PEQData, DeviceError> {
    let (dac, profile) = take(device)?;
    dacs().insert(device.path.clone(), dac.clone());
    let mut session = glacier_core::DeviceSession::from_io(dac, profile, None, 0);
    glacier_core::device::block_on(session.pull())
}

pub(super) fn power_cycle(device: &DeviceIdentity) -> Result<(), DeviceError> {
    let (mut dac, _) = take(device)?;
    dac.power_cycle();
    dacs().insert(device.path.clone(), dac);
    Ok(())
}

pub(super) async fn with_session<T>(
    device: &DeviceIdentity,
    progress: &dyn Fn(Progress),
    operation: impl AsyncFnOnce(&mut Session<'_>) -> Result<T, DeviceError>,
) -> Result<T, DeviceError> {
    let (dac, profile) = take(device)?;
    let (io, result) = run_session(Transport::Emulated(dac), profile, progress, operation).await;
    if let Transport::Emulated(dac) = io {
        dacs().insert(device.path.clone(), dac);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use glacier_core::device::block_on;

    /// The emulated DACs are shared, so tests that use them take turns.
    static TURN: Mutex<()> = Mutex::new(());

    fn take_turn() -> MutexGuard<'static, ()> {
        TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    #[test]
    fn every_emulated_dac_connects_and_answers_a_read() {
        let _turn = take_turn();
        for device in devices() {
            let identity = device.identity();
            block_on(super::super::probe(&identity)).unwrap();
            if device.profile.protocol.has_hardware_eq() {
                playing(&identity)
                    .unwrap_or_else(|error| panic!("{}: {error}", device.profile.name));
            }
        }
    }

    #[test]
    fn a_saved_eq_survives_replugging_and_a_temporary_one_does_not() {
        let _turn = take_turn();
        let device = devices().remove(0).identity();
        let flat = PEQData {
            filters: Vec::new(),
            global_gain: -2.0,
        };
        let louder = PEQData {
            global_gain: -1.0,
            ..flat.clone()
        };
        block_on(super::super::with_session(&device, &|_| {}, async |dac| {
            dac.persistent_push(flat).await?;
            dac.live_apply(louder).await
        }))
        .unwrap();
        assert_eq!(playing(&device).unwrap().global_gain, -1.0);
        block_on(super::super::probe(&device)).unwrap();
        assert_eq!(playing(&device).unwrap().global_gain, -2.0);
    }
}
