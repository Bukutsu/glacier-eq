// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Native HID transport and hardware operations shared with the desktop app.
//! Uses hidapi directly and glacier-core's blocking device session. Every
//! operation takes one process-wide lock so overlapping UI requests cannot
//! interleave report writes on the same DAC.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;

use glacier_core::device::dawn_pro::{DawnPro, DawnProIo, INPUT_LEN, OUTPUT_LEN};
use glacier_core::device::families::cayin::Ru3Control;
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

/// Identity of one connected DAC, captured at connect and required for every
/// subsequent operation. Path alone is not enough because the kernel reuses
/// hidraw names and multiple profiles share VID/PID pairs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceIdentity {
    pub path: String,
    pub vendor_id: u16,
    pub product_id: u16,
    pub profile_name: String,
}

impl DeviceIdentity {
    pub fn from_device(device: &SimDevice) -> Self {
        Self {
            path: device.path.clone(),
            vendor_id: device.vendor_id,
            product_id: device.product_id,
            profile_name: device.profile_name.clone(),
        }
    }
}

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

pub type Ja11ReadResults = Vec<(String, Result<u8, String>)>;
pub type CayinReadResults = Vec<(String, Result<i16, String>)>;

pub struct DawnSnapshot {
    pub filter: u8,
    pub high_gain: bool,
    pub led: u8,
    pub volume_step: u8,
    pub volume_raw: u8,
}

struct HidDawnIo<'a> {
    device: &'a hidapi::HidDevice,
}

impl DawnProIo for HidDawnIo<'_> {
    fn write(&mut self, report: &[u8; OUTPUT_LEN]) -> Result<(), String> {
        let _ = self
            .device
            .write(report)
            .map_err(|error| error.to_string())?;
        Ok(())
    }

    fn get_input_report(&mut self, report: &mut [u8; INPUT_LEN]) -> Result<usize, String> {
        match self.device.get_input_report(report) {
            Ok(length) if length <= report.len() => Ok(length),
            Ok(length) => Err(format!(
                "Oversized Dawn Pro reply: expected at most {} bytes, got {length}",
                report.len()
            )),
            Err(error) => {
                let length =
                    self.device
                        .read_timeout(&mut report[1..], 500)
                        .map_err(|read_error| {
                            format!("Dawn Pro report: {error}; interrupt read: {read_error}")
                        })?;
                if length == 0 {
                    return Err(error.to_string());
                }
                if length >= report.len() {
                    return Err(format!(
                        "Oversized Dawn Pro interrupt reply: expected at most {} bytes, got {length}",
                        report.len() - 1
                    ));
                }
                Ok(length + 1)
            }
        }
    }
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
                .map(|_| ())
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

fn open_device(
    identity: &DeviceIdentity,
) -> Result<(hidapi::HidDevice, &'static DeviceProfile), String> {
    let api = hidapi::HidApi::new().map_err(|error| error.to_string())?;
    for info in api.device_list() {
        let candidate = info.path().to_string_lossy();
        if candidate != identity.path {
            continue;
        }
        if info.vendor_id() != identity.vendor_id || info.product_id() != identity.product_id {
            return Err("Device at this path changed (previous DAC disconnected)".to_string());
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
        if profile.name != identity.profile_name {
            return Err("Device at this path changed (previous DAC disconnected)".to_string());
        }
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
        return Err(
            last_error.unwrap_or_else(|| format!("Failed to open device: {}", identity.path))
        );
    }
    Err(format!("Device not found: {}", identity.path))
}

pub fn scan_devices() -> Result<Vec<SimDevice>, String> {
    let api = hidapi::HidApi::new().map_err(|error| error.to_string())?;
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
    Ok(devices)
}

pub fn probe(identity: &DeviceIdentity) -> Result<(), String> {
    let _guard = HID_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _ = open_device(identity)?;
    Ok(())
}

/// Shared progress sink for long device operations (core emits English
/// phase/band messages with a 0..1 fraction; UI localizes at its boundary).
#[derive(Default)]
pub struct OpProgress {
    fraction: std::sync::atomic::AtomicU32,
    message: std::sync::Mutex<String>,
}

impl OpProgress {
    pub fn new() -> Self {
        Self {
            fraction: std::sync::atomic::AtomicU32::new(0f32.to_bits()),
            message: std::sync::Mutex::new(String::new()),
        }
    }

    /// Core reports percentages on a 0..100 scale; store a 0..1 fraction.
    fn set(&self, message: &str, percentage: f32) {
        let fraction = (percentage / 100.0).clamp(0.0, 1.0);
        self.fraction.store(fraction.to_bits(), Ordering::Relaxed);
        if let Ok(mut slot) = self.message.lock() {
            *slot = message.to_string();
        }
    }

    pub fn snapshot(&self) -> (String, f32) {
        let message = self
            .message
            .lock()
            .map(|slot| slot.clone())
            .unwrap_or_default();
        let fraction = f32::from_bits(self.fraction.load(Ordering::Relaxed));
        (message, fraction)
    }
}

static OP_PROGRESS: std::sync::Mutex<Option<std::sync::Arc<OpProgress>>> =
    std::sync::Mutex::new(None);

/// Route core progress from the running hardware task into this sink.
pub fn install_op_progress(progress: std::sync::Arc<OpProgress>) {
    if let Ok(mut slot) = OP_PROGRESS.lock() {
        *slot = Some(progress);
    }
}

pub fn clear_op_progress(progress: &std::sync::Arc<OpProgress>) {
    if let Ok(mut slot) = OP_PROGRESS.lock()
        && slot
            .as_ref()
            .is_some_and(|current| std::sync::Arc::ptr_eq(current, progress))
    {
        *slot = None;
    }
}

fn report_progress(message: &str, percentage: f32) {
    let progress = OP_PROGRESS
        .lock()
        .ok()
        .and_then(|slot| slot.as_ref().cloned());
    if let Some(progress) = progress {
        progress.set(message, percentage);
    }
}

fn with_session<T>(
    identity: &DeviceIdentity,
    operation: impl FnOnce(
        &mut DeviceSession<'_, BlockingIo<'_>>,
        &'static DeviceProfile,
    ) -> Result<T, String>,
) -> Result<T, String> {
    let _guard = HID_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (hid, profile) = open_device(identity)?;
    let mut io = HidBlockingIo {
        device: &hid,
        protocol: profile.protocol,
    };
    let mut progress_cb = |message: &str, percentage: f32| {
        report_progress(message, percentage);
    };
    let seed = NONCE.load(Ordering::Relaxed);
    let mut session =
        DeviceSession::with_progress_and_nonce(&mut io, profile, &mut progress_cb, seed);
    let result = operation(&mut session, profile);
    NONCE.store(session.filter_nonce(), Ordering::Relaxed);
    result
}

pub fn read_eq(identity: &DeviceIdentity) -> Result<(PEQData, Vec<String>), String> {
    with_session(identity, |session, _profile| {
        glacier_core::device::block_on(session.read_eq())
    })
}

pub fn persistent_push(
    identity: &DeviceIdentity,
    peq: PEQData,
    skip_verification: bool,
    melody_slot: Option<u8>,
    fiio_slot: Option<u8>,
) -> Result<PushOutcome, String> {
    with_session(identity, |session, profile| {
        if let Some(slot) = fiio_slot {
            session.set_fiio_write_slot(slot)?;
        } else if let Some(slot) = melody_slot {
            session.set_melody_write_slot(slot)?;
        } else {
            let _ = profile;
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

/// Volatile apply with backup/rollback: writes the DAC's RAM only (no
/// flash commit), restoring the previous state if the write fails.
pub fn apply_ram(
    identity: &DeviceIdentity,
    peq: PEQData,
) -> Result<(PEQData, Vec<String>), String> {
    with_session(identity, |session, _profile| {
        glacier_core::device::block_on(session.apply_ram(peq))
    })
}

pub fn live_apply(
    identity: &DeviceIdentity,
    peq: PEQData,
    melody_slot: Option<u8>,
) -> Result<(PEQData, Vec<String>), String> {
    with_session(identity, |session, _profile| {
        session.set_live_melody_slot(melody_slot)?;
        glacier_core::device::block_on(session.live_apply(peq))
    })
}

pub fn firmware_version(identity: &DeviceIdentity) -> Result<Option<String>, String> {
    with_session(identity, |session, _profile| {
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

pub fn utility_status(identity: &DeviceIdentity) -> Result<UtilitySnapshot, String> {
    with_session(identity, |session, _profile| {
        glacier_core::device::block_on(session.utility_status()).map(to_snapshot)
    })
}

pub fn set_filter_mode(identity: &DeviceIdentity, mode: &str) -> Result<UtilitySnapshot, String> {
    with_session(identity, |session, _profile| {
        glacier_core::device::block_on(session.set_filter_mode(mode)).map(to_snapshot)
    })
}

pub fn set_amp_mode(identity: &DeviceIdentity, class_ab: bool) -> Result<UtilitySnapshot, String> {
    with_session(identity, |session, _profile| {
        glacier_core::device::block_on(session.set_amp_mode(class_ab)).map(to_snapshot)
    })
}

pub fn set_gain_mode(identity: &DeviceIdentity, high: bool) -> Result<UtilitySnapshot, String> {
    with_session(identity, |session, _profile| {
        glacier_core::device::block_on(session.set_gain_mode(high)).map(to_snapshot)
    })
}

pub fn set_mic_volume(identity: &DeviceIdentity, db: i8) -> Result<UtilitySnapshot, String> {
    with_session(identity, |session, _profile| {
        glacier_core::device::block_on(session.set_mic_volume(db)).map(to_snapshot)
    })
}

pub fn set_balance(identity: &DeviceIdentity, balance: i8) -> Result<UtilitySnapshot, String> {
    with_session(identity, |session, _profile| {
        glacier_core::device::block_on(session.set_balance(balance)).map(to_snapshot)
    })
}

pub fn reset_eq(
    identity: &DeviceIdentity,
    melody_slot: Option<u8>,
    fiio_slot: Option<u8>,
) -> Result<bool, String> {
    with_session(identity, |session, _profile| {
        if let Some(slot) = fiio_slot {
            session.set_fiio_write_slot(slot)?;
        } else if let Some(slot) = melody_slot {
            session.set_melody_write_slot(slot)?;
        }
        glacier_core::device::block_on(session.reset_eq())
    })
}

pub fn reset_controls(identity: &DeviceIdentity) -> Result<UtilitySnapshot, String> {
    with_session(identity, |session, profile| {
        if profile.controls == Some(Controls::Cayin) {
            glacier_core::device::block_on(session.cayin_reset_controls())?;
            return glacier_core::device::block_on(session.utility_status()).map(to_snapshot);
        }
        glacier_core::device::block_on(session.reset_controls()).map(to_snapshot)
    })
}

pub fn factory_reset(identity: &DeviceIdentity) -> Result<(), String> {
    with_session(identity, |session, _profile| {
        glacier_core::device::block_on(session.factory_reset())
    })
}

pub fn melody_name(identity: &DeviceIdentity, slot: u8) -> Result<String, String> {
    with_session(identity, |session, _profile| {
        glacier_core::device::block_on(session.melody_name(slot))
    })
}

pub fn set_melody_name(identity: &DeviceIdentity, slot: u8, name: &str) -> Result<String, String> {
    with_session(identity, |session, _profile| {
        glacier_core::device::block_on(session.set_melody_name(slot, name))
    })
}

pub fn melody_preset(identity: &DeviceIdentity, preset: Option<u8>) -> Result<Option<u8>, String> {
    with_session(identity, |session, profile| {
        if let Some(preset) = preset {
            glacier_core::device::block_on(session.set_melody_preset(preset)).map(Some)
        } else {
            let _ = profile;
            session.require_melody()?;
            Ok(None)
        }
    })
}

pub fn select_user_bank_and_read(
    identity: &DeviceIdentity,
    slot: u8,
    is_melody: bool,
) -> Result<(PEQData, Vec<String>), String> {
    with_session(identity, |session, _profile| {
        glacier_core::device::block_on(async {
            if is_melody {
                session.set_melody_preset(slot).await?;
            } else {
                session.set_user_eq_bank(slot).await?;
            }
            session.read_eq().await
        })
    })
}

pub fn ja11_read_all(identity: &DeviceIdentity) -> Result<Ja11ReadResults, String> {
    with_session(identity, |session, _profile| {
        let mut results = Vec::new();
        for key in ["microphone", "uac", "volume"] {
            let mut last_error = String::from("JA11 read timeout");
            let mut outcome = None;
            for attempt in 0..3 {
                if attempt > 0 {
                    std::thread::sleep(Duration::from_millis(400));
                }
                match glacier_core::device::block_on(session.ja11_control(key)) {
                    Ok(value) => {
                        outcome = Some(Ok(value));
                        break;
                    }
                    Err(error) => last_error = error,
                }
            }
            results.push((key.to_string(), outcome.unwrap_or(Err(last_error))));
        }
        Ok(results)
    })
}

pub fn ja11_control(
    identity: &DeviceIdentity,
    control: &str,
    value: Option<u8>,
) -> Result<Option<u8>, String> {
    with_session(identity, |session, _profile| {
        glacier_core::device::block_on(async {
            match value {
                Some(value) => session.set_ja11_control(control, value).await,
                None => session.ja11_control(control).await.map(Some),
            }
        })
    })
}

fn parse_cayin_control(control: &str) -> Result<Ru3Control, String> {
    match control {
        "eq_mode" => Ok(Ru3Control::EqMode),
        "volume" => Ok(Ru3Control::Volume),
        "work_mode" => Ok(Ru3Control::WorkMode),
        "output_mode" => Ok(Ru3Control::OutputMode),
        "gain" => Ok(Ru3Control::Gain),
        "balance" => Ok(Ru3Control::Balance),
        "filter" => Ok(Ru3Control::Filter),
        "brightness" => Ok(Ru3Control::Brightness),
        "auto_off" => Ok(Ru3Control::AutoOff),
        "theme" => Ok(Ru3Control::Theme),
        "uac" => Ok(Ru3Control::Uac),
        _ => Err(format!("Unknown Cayin control: {control}")),
    }
}

pub fn cayin_read_all(identity: &DeviceIdentity) -> Result<CayinReadResults, String> {
    with_session(identity, |session, _profile| {
        let mut results = Vec::new();
        for (key, control) in [
            ("eq_mode", Ru3Control::EqMode),
            ("volume", Ru3Control::Volume),
            ("output_mode", Ru3Control::OutputMode),
            ("gain", Ru3Control::Gain),
            ("balance", Ru3Control::Balance),
            ("filter", Ru3Control::Filter),
            ("brightness", Ru3Control::Brightness),
            ("auto_off", Ru3Control::AutoOff),
            ("theme", Ru3Control::Theme),
            ("uac", Ru3Control::Uac),
        ] {
            let result = glacier_core::device::block_on(session.cayin_control(control));
            results.push((key.to_string(), result));
        }
        Ok(results)
    })
}

pub fn cayin_control(
    identity: &DeviceIdentity,
    control: &str,
    value: Option<i16>,
) -> Result<Option<i16>, String> {
    let control = parse_cayin_control(control)?;
    with_session(identity, |session, _profile| {
        glacier_core::device::block_on(async {
            match value {
                Some(value) => session.set_cayin_control(control, value).await,
                None => session.cayin_control(control).await.map(Some),
            }
        })
    })
}

fn read_dawn_state(dawn: &mut DawnPro<'_>) -> Result<DawnSnapshot, String> {
    let settings = dawn.settings()?;
    let volume = dawn.volume()?;
    Ok(DawnSnapshot {
        filter: settings.filter,
        high_gain: settings.high_gain,
        led: settings.led,
        volume_step: volume.step,
        volume_raw: volume.raw,
    })
}

fn with_dawn<T>(
    identity: &DeviceIdentity,
    operation: impl FnOnce(&mut DawnPro<'_>) -> Result<T, String>,
) -> Result<T, String> {
    let _guard = HID_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (hid, profile) = open_device(identity)?;
    if profile.controls != Some(Controls::DawnPro) {
        return Err("These controls require the original Dawn Pro (2FC6:F06A)".to_string());
    }
    let mut io = HidDawnIo { device: &hid };
    operation(&mut DawnPro::new(&mut io))
}

pub fn dawn_state(identity: &DeviceIdentity) -> Result<DawnSnapshot, String> {
    with_dawn(identity, read_dawn_state)
}

pub fn set_dawn_control(
    identity: &DeviceIdentity,
    control: &str,
    value: u8,
) -> Result<DawnSnapshot, String> {
    with_dawn(identity, |dawn| {
        match control {
            "filter" => dawn.set_filter(value)?,
            "gain" => {
                if value > 1 {
                    return Err("Dawn Pro gain must be 0 or 1".into());
                }
                dawn.set_gain(value == 1)?;
            }
            "volume" => dawn.set_volume(value)?,
            "led" => dawn.set_led(value)?,
            _ => return Err("Unknown Dawn Pro control".into()),
        }
        read_dawn_state(dawn)
    })
}
