// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Native HID transport and hardware operations shared with the desktop app.
//! Uses hidapi directly and glacier-core's blocking device session. Every
//! operation takes one process-wide lock so overlapping UI requests cannot
//! interleave report writes on the same DAC.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;

use glacier_core::device::profile::SupportedDeviceInfo;
use glacier_core::device::session::{BlockingIo, HID_READ_BUFFER_BYTES};
use glacier_core::device::{
    BlockingDeviceIo as BlockingDeviceIoTrait, Controls, DeviceProfile, DeviceSession,
    get_supported_device_with_name,
};
use glacier_core::eq::PEQData;

use crate::sim_device::SimDevice;

static NONCE: AtomicU8 = AtomicU8::new(0);
static HID_LOCK: Mutex<()> = Mutex::new(());

pub struct UtilitySnapshot {
    pub supported: bool,
    pub filter_mode: String,
    pub amp_mode_class_ab: bool,
    pub high_gain_mode: bool,
    pub mic_volume_db: i32,
    pub channel_balance: i32,
}

pub struct PushOutcome {
    pub committed: PEQData,
    pub warnings: Vec<String>,
    pub restarts: bool,
}

struct HidBlockingIo<'a> {
    device: &'a hidapi::HidDevice,
    protocol: &'static glacier_core::device::Protocol,
}

impl BlockingDeviceIoTrait for HidBlockingIo<'_> {
    fn write(&mut self, data: &[u8]) -> Result<(), String> {
        #[cfg(target_os = "windows")]
        if self.protocol.quirks().set_report_writes {
            return self
                .device
                .send_output_report(data)
                .map_err(|error| error.to_string());
        }
        #[cfg(not(target_os = "windows"))]
        let _ = self.protocol;
        let written = self.device.write(data).map_err(|error| error.to_string())?;
        if written < data.len() {
            return Err(format!(
                "Short HID write: expected at least {} bytes, actual {written}",
                data.len()
            ));
        }
        Ok(())
    }

    fn read(&mut self, timeout_ms: i32) -> Result<Vec<u8>, String> {
        let mut buffer = [0u8; HID_READ_BUFFER_BYTES];
        let length = self
            .device
            .read_timeout(&mut buffer, timeout_ms)
            .map_err(|error| error.to_string())?;
        Ok(buffer[..length].to_vec())
    }

    fn reads_include_report_id(&self) -> bool {
        true
    }
}

fn is_permission_error(message: &str) -> bool {
    let lower = message.to_lowercase();
    lower.contains("permission denied") || lower.contains("os error 13")
}

fn open_device(path: &str) -> Result<(hidapi::HidDevice, &'static DeviceProfile), String> {
    let api = hidapi::HidApi::new().map_err(|error| error.to_string())?;
    for info in api.device_list() {
        let candidate = info.path().to_string_lossy();
        if candidate != path {
            continue;
        }
        let profile = get_supported_device_with_name(
            info.vendor_id(),
            info.product_id(),
            info.product_string(),
        )
        .ok_or_else(|| {
            format!(
                "No profile registered for {:04x}:{:04x}",
                info.vendor_id(),
                info.product_id()
            )
        })?;
        // After a udev rule is installed the node can take a few hundred
        // milliseconds to settle before it becomes writable.
        let mut last_error = None;
        for attempt in 0..6 {
            match api.open_path(info.path()) {
                Ok(device) => return Ok((device, profile)),
                Err(error) => {
                    let message = error.to_string();
                    let retry = is_permission_error(&message) && attempt < 5;
                    last_error = Some(message);
                    if !retry {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        }
        return Err(last_error.unwrap_or_else(|| format!("Failed to open device: {path}")));
    }
    Err(format!("Device not found: {path}"))
}

pub fn scan_devices() -> Vec<SimDevice> {
    let Ok(api) = hidapi::HidApi::new() else {
        return Vec::new();
    };
    let mut devices: Vec<SimDevice> = Vec::new();
    for info in api.device_list() {
        let Some(profile) = get_supported_device_with_name(
            info.vendor_id(),
            info.product_id(),
            info.product_string(),
        ) else {
            continue;
        };
        let path = info.path().to_string_lossy().into_owned();
        if devices.iter().any(|device| device.path == path) {
            continue;
        }
        let mut device = SimDevice::from_profile(profile);
        device.path = path;
        device.is_dummy = false;
        if let Some(manufacturer) = info.manufacturer_string() {
            device.manufacturer = manufacturer.to_string();
        }
        if let Some(product) = info.product_string() {
            device.product_string = product.to_string();
        }
        let supported = SupportedDeviceInfo::from(profile);
        device.profile_name = supported.name.to_string();
        devices.push(device);
    }
    devices.sort_by(|a, b| a.profile_name.cmp(&b.profile_name));
    devices
}

pub fn verify_identity(path: &str, vendor_id: u16, product_id: u16) -> Result<(), String> {
    let api = hidapi::HidApi::new().map_err(|error| error.to_string())?;
    for info in api.device_list() {
        if info.path().to_string_lossy() != path {
            continue;
        }
        if info.vendor_id() == vendor_id && info.product_id() == product_id {
            return Ok(());
        }
        return Err("Device at this path changed (previous DAC disconnected)".to_string());
    }
    Err(format!("Device not found: {path}"))
}

pub fn probe(path: &str) -> Result<(), String> {
    let _guard = HID_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _ = open_device(path)?;
    Ok(())
}

fn with_session<T>(
    path: &str,
    operation: impl FnOnce(
        &mut DeviceSession<'_, BlockingIo<'_>>,
        &'static DeviceProfile,
    ) -> Result<T, String>,
) -> Result<T, String> {
    let _guard = HID_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (hid, profile) = open_device(path)?;
    let mut io = HidBlockingIo {
        device: &hid,
        protocol: profile.protocol,
    };
    let mut progress = |_message: &str, _percentage: f32| {};
    let seed = NONCE.load(Ordering::Relaxed);
    let mut session = DeviceSession::with_progress_and_nonce(&mut io, profile, &mut progress, seed);
    let result = operation(&mut session, profile);
    NONCE.store(session.filter_nonce(), Ordering::Relaxed);
    result
}

pub fn read_eq(path: &str) -> Result<(PEQData, Vec<String>), String> {
    with_session(path, |session, _profile| {
        glacier_core::device::block_on(session.read_eq())
    })
}

pub fn persistent_push(
    path: &str,
    peq: PEQData,
    skip_verification: bool,
) -> Result<PushOutcome, String> {
    with_session(path, |session, profile| {
        if profile.controls == Some(Controls::Melody) {
            let slot = profile
                .protocol
                .user_eq_slots()
                .first()
                .copied()
                .ok_or_else(|| "Melody writes require an explicit USER bank".to_string())?;
            session.set_melody_write_slot(slot)?;
        }
        let (committed, warnings) = if skip_verification {
            glacier_core::device::block_on(session.unverified_push(peq))?
        } else {
            glacier_core::device::block_on(session.persistent_push(peq))?
        };
        Ok(PushOutcome {
            committed,
            warnings,
            restarts: session.save_restarts_device(),
        })
    })
}

pub fn firmware_version(path: &str) -> Result<Option<String>, String> {
    with_session(path, |session, _profile| {
        glacier_core::device::block_on(session.firmware_version())
    })
}

fn to_snapshot(state: glacier_core::device::DacUtilityState) -> UtilitySnapshot {
    UtilitySnapshot {
        supported: state.supported,
        filter_mode: state.filter_mode,
        amp_mode_class_ab: state.amp_mode_class_ab,
        high_gain_mode: state.high_gain_mode,
        mic_volume_db: i32::from(state.mic_volume_db),
        channel_balance: i32::from(state.channel_balance),
    }
}

pub fn utility_status(path: &str) -> Result<UtilitySnapshot, String> {
    with_session(path, |session, _profile| {
        glacier_core::device::block_on(session.utility_status()).map(to_snapshot)
    })
}

pub fn set_filter_mode(path: &str, mode: &str) -> Result<UtilitySnapshot, String> {
    with_session(path, |session, _profile| {
        glacier_core::device::block_on(session.set_filter_mode(mode)).map(to_snapshot)
    })
}

pub fn set_amp_mode(path: &str, class_ab: bool) -> Result<UtilitySnapshot, String> {
    with_session(path, |session, _profile| {
        glacier_core::device::block_on(session.set_amp_mode(class_ab)).map(to_snapshot)
    })
}

pub fn set_gain_mode(path: &str, high: bool) -> Result<UtilitySnapshot, String> {
    with_session(path, |session, _profile| {
        glacier_core::device::block_on(session.set_gain_mode(high)).map(to_snapshot)
    })
}

pub fn set_mic_volume(path: &str, db: i8) -> Result<UtilitySnapshot, String> {
    with_session(path, |session, _profile| {
        glacier_core::device::block_on(session.set_mic_volume(db)).map(to_snapshot)
    })
}

pub fn set_balance(path: &str, balance: i8) -> Result<UtilitySnapshot, String> {
    with_session(path, |session, _profile| {
        glacier_core::device::block_on(session.set_balance(balance)).map(to_snapshot)
    })
}

pub fn reset_eq(path: &str) -> Result<bool, String> {
    with_session(path, |session, _profile| {
        glacier_core::device::block_on(session.reset_eq())
    })
}

pub fn reset_controls(path: &str) -> Result<UtilitySnapshot, String> {
    with_session(path, |session, profile| {
        if profile.controls == Some(Controls::Cayin) {
            glacier_core::device::block_on(session.cayin_reset_controls())?;
            return glacier_core::device::block_on(session.utility_status()).map(to_snapshot);
        }
        glacier_core::device::block_on(session.reset_controls()).map(to_snapshot)
    })
}

pub fn factory_reset(path: &str) -> Result<(), String> {
    with_session(path, |session, _profile| {
        glacier_core::device::block_on(session.factory_reset())
    })
}
