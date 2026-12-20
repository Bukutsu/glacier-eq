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

#[cfg(target_family = "wasm")]
use glacier_core::device::session::{DeviceCommand, DeviceOutcome};
#[cfg(target_family = "wasm")]
use wasm_bindgen::JsCast as _;

use crate::sim_device::SimDevice;

#[cfg(not(target_family = "wasm"))]
use std::ffi::CString;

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

#[cfg(not(target_family = "wasm"))]
struct HidDawnIo<'a> {
    device: &'a hidapi::HidDevice,
}

#[cfg(not(target_family = "wasm"))]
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

#[cfg(not(target_family = "wasm"))]
struct HidBlockingIo<'a> {
    device: &'a hidapi::HidDevice,
    protocol: &'static glacier_core::device::Protocol,
}

#[cfg(not(target_family = "wasm"))]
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

/// Blocking I/O over the opt-in elevated helper (Linux only). Mirrors
/// HidBlockingIo semantics so the same session code runs over either
/// transport.
#[cfg(target_os = "linux")]
struct ElevatedBlockingIo<'a> {
    transport: &'a mut crate::hid_helper::ElevatedTransport,
    path: &'a str,
}

#[cfg(target_os = "linux")]
impl BlockingDeviceIoTrait for ElevatedBlockingIo<'_> {
    fn write(&mut self, data: &[u8]) -> Result<(), String> {
        self.transport.write(self.path, data)
    }

    fn read(&mut self, timeout_ms: i32) -> Result<Vec<u8>, String> {
        self.transport.read(self.path, timeout_ms)
    }

    fn reads_include_report_id(&self) -> bool {
        true
    }
}

#[cfg(target_os = "linux")]
struct ElevatedDawnIo<'a> {
    transport: &'a mut crate::hid_helper::ElevatedTransport,
    path: &'a str,
}

#[cfg(target_os = "linux")]
impl DawnProIo for ElevatedDawnIo<'_> {
    fn write(&mut self, report: &[u8; OUTPUT_LEN]) -> Result<(), String> {
        self.transport.write(self.path, report)
    }

    fn get_input_report(&mut self, report: &mut [u8; INPUT_LEN]) -> Result<usize, String> {
        let bytes = self.transport.dawn_pro_input_report(self.path)?;
        if bytes.len() > report.len() {
            return Err(format!(
                "Oversized Dawn Pro reply: expected at most {} bytes, got {}",
                report.len(),
                bytes.len()
            ));
        }
        report[..bytes.len()].copy_from_slice(&bytes);
        Ok(bytes.len())
    }
}

#[cfg(target_os = "linux")]
static ELEVATED_TRANSPORT: Mutex<Option<crate::hid_helper::ElevatedTransport>> = Mutex::new(None);

/// Run one operation over the cached elevated transport: clear stale
/// per-operation state, open exactly the selected DAC, run, then close.
/// The caller holds HID_LOCK, so transport use stays serialized; the
/// elevated lock is only ever taken inside it.
#[cfg(target_os = "linux")]
fn with_elevated_transport<T>(
    identity: &DeviceIdentity,
    direct_error: &str,
    operation: impl FnOnce(&mut crate::hid_helper::ElevatedTransport) -> Result<T, String>,
) -> Result<T, String> {
    let mut slot = ELEVATED_TRANSPORT.lock().unwrap_or_else(|e| e.into_inner());
    if slot.as_ref().is_some_and(|t| t.is_dead()) {
        *slot = None;
    }
    if slot.is_none() {
        match crate::hid_helper::ElevatedTransport::spawn() {
            Ok(transport) => {
                crate::diagnostics::record(
                    crate::diagnostics::Level::Info,
                    "device",
                    "Using the opt-in elevated HID helper because direct USB access was denied; installing the udev rule avoids elevation.".to_string(),
                );
                *slot = Some(transport);
            }
            Err(error) => {
                return Err(format!(
                    "{direct_error}; elevated HID helper unavailable: {error}"
                ));
            }
        }
    }
    let transport = slot.as_mut().expect("transport ensured above");
    let _ = transport.close(&identity.path);
    if let Err(error) = transport.open(&identity.path) {
        return Err(format!(
            "{direct_error}; elevated HID helper could not open the device: {error}"
        ));
    }
    let result = operation(transport);
    let closed = transport.close(&identity.path);
    if transport.is_dead() {
        *slot = None;
    }
    match (result, closed) {
        (Err(error), _) => Err(error),
        (Ok(value), Ok(())) => Ok(value),
        (Ok(_), Err(error)) => Err(format!("elevated HID helper close failed: {error}")),
    }
}

fn is_permission_error(message: &str) -> bool {
    let lower = message.to_lowercase();
    lower.contains("permission denied") || lower.contains("os error 13")
}

#[cfg(not(target_family = "wasm"))]
fn matched_profile(
    api: &hidapi::HidApi,
    identity: &DeviceIdentity,
) -> Result<&'static DeviceProfile, String> {
    for info in api.device_list() {
        if info.path().to_string_lossy() != identity.path {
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
        return Ok(profile);
    }
    Err(format!("Device not found: {}", identity.path))
}

#[cfg(not(target_family = "wasm"))]
fn open_device(
    identity: &DeviceIdentity,
) -> Result<(hidapi::HidDevice, &'static DeviceProfile), String> {
    let api = hidapi::HidApi::new().map_err(|error| error.to_string())?;
    let profile = matched_profile(&api, identity)?;
    let cpath =
        CString::new(identity.path.as_bytes()).map_err(|_| "Invalid device path".to_string())?;
    // After a udev rule is installed the node can take a few hundred
    // milliseconds to settle before it becomes writable.
    let mut last_error = None;
    for attempt in 0..6 {
        match api.open_path(&cpath) {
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
    let message = last_error.unwrap_or_else(|| format!("Failed to open device: {}", identity.path));
    #[cfg(target_os = "linux")]
    let message = if is_permission_error(&message) && !crate::hid_helper::enabled() {
        format!(
            "{message}; set GLACIER_EQ_ELEVATED_HID=1 to use the opt-in elevated HID helper, or install the udev rule in Settings"
        )
    } else {
        message
    };
    Err(message)
}

#[cfg(not(target_family = "wasm"))]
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

pub async fn probe(identity: &DeviceIdentity) -> Result<(), String> {
    #[cfg(target_family = "wasm")]
    {
        let transport = web_transport(identity)?;
        let pending = transport.call_promise("open", &[])?;
        wasm_bindgen_futures::JsFuture::from(pending)
            .await
            .map_err(js_error)?;
        return Ok(());
    }
    #[cfg(not(target_family = "wasm"))]
    {
        let _guard = HID_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        match open_device(identity) {
            Ok(_) => Ok(()),
            Err(error) => {
                #[cfg(target_os = "linux")]
                if crate::hid_helper::enabled() && is_permission_error(&error) {
                    return with_elevated_transport(identity, &error, |_| Ok(()));
                }
                Err(error)
            }
        }
    }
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

    fn set(&self, message: &str, fraction: f32) {
        self.fraction
            .store(fraction.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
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

fn with_session<T>(
    identity: &DeviceIdentity,
    operation: impl FnOnce(
        &mut DeviceSession<'_, BlockingIo<'_>>,
        &'static DeviceProfile,
    ) -> Result<T, String>,
) -> Result<T, String> {
    with_session_progress(identity, None, operation)
}

fn with_session_progress<T>(
    identity: &DeviceIdentity,
    progress: Option<std::sync::Arc<OpProgress>>,
    operation: impl FnOnce(
        &mut DeviceSession<'_, BlockingIo<'_>>,
        &'static DeviceProfile,
    ) -> Result<T, String>,
) -> Result<T, String> {
    let _guard = HID_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    match open_device(identity) {
        Ok((hid, profile)) => {
            let mut io = HidBlockingIo {
                device: &hid,
                protocol: profile.protocol,
            };
            run_blocking_session(&mut io, profile, progress, operation)
        }
        Err(error) => {
            #[cfg(target_os = "linux")]
            if crate::hid_helper::enabled() && is_permission_error(&error) {
                let api = hidapi::HidApi::new().map_err(|e| e.to_string())?;
                let profile = matched_profile(&api, identity)?;
                return with_elevated_transport(identity, &error, |transport| {
                    let mut io = ElevatedBlockingIo {
                        transport,
                        path: &identity.path,
                    };
                    run_blocking_session(&mut io, profile, progress, operation)
                });
            }
            Err(error)
        }
    }
}

fn run_blocking_session<T>(
    io: &mut dyn BlockingDeviceIoTrait,
    profile: &'static DeviceProfile,
    progress: Option<std::sync::Arc<OpProgress>>,
    operation: impl FnOnce(
        &mut DeviceSession<'_, BlockingIo<'_>>,
        &'static DeviceProfile,
    ) -> Result<T, String>,
) -> Result<T, String> {
    let mut progress_cb = move |message: &str, percentage: f32| {
        if let Some(shared) = &progress {
            shared.set(message, percentage);
        }
    };
    let seed = NONCE.load(Ordering::Relaxed);
    let mut session = DeviceSession::with_progress_and_nonce(io, profile, &mut progress_cb, seed);
    let result = operation(&mut session, profile);
    NONCE.store(session.filter_nonce(), Ordering::Relaxed);
    result
}

pub async fn read_eq(
    identity: &DeviceIdentity,
    progress: Option<std::sync::Arc<OpProgress>>,
) -> Result<(PEQData, Vec<String>), String> {
    #[cfg(target_family = "wasm")]
    {
        return match web_execute(identity, progress, DeviceCommand::Pull).await? {
            outcome => expect_read(outcome),
        };
    }
    #[cfg(not(target_family = "wasm"))]
    {
        with_session_progress(identity, progress, |session, _profile| {
            glacier_core::device::block_on(session.read_eq())
        })
    }
}

pub async fn persistent_push(
    identity: &DeviceIdentity,
    peq: PEQData,
    skip_verification: bool,
    melody_slot: Option<u8>,
    fiio_slot: Option<u8>,
    progress: Option<std::sync::Arc<OpProgress>>,
) -> Result<PushOutcome, String> {
    #[cfg(target_family = "wasm")]
    {
        return expect_write(
            web_execute(
                identity,
                progress,
                DeviceCommand::Push {
                    peq,
                    skip_verification,
                    melody_slot,
                    fiio_slot,
                },
            )
            .await?,
        );
    }
    #[cfg(not(target_family = "wasm"))]
    {
        with_session_progress(identity, progress, |session, profile| {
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
}

/// Volatile apply with backup/rollback: writes the DAC's RAM only (no
/// flash commit), restoring the previous state if the write fails.
pub async fn apply_ram(
    identity: &DeviceIdentity,
    peq: PEQData,
) -> Result<(PEQData, Vec<String>), String> {
    #[cfg(target_family = "wasm")]
    {
        let outcome =
            expect_write(web_execute(identity, None, DeviceCommand::Apply { peq }).await?)?;
        return Ok((outcome.committed, outcome.warnings));
    }
    #[cfg(not(target_family = "wasm"))]
    {
        with_session(identity, |session, _profile| {
            glacier_core::device::block_on(session.apply_ram(peq))
        })
    }
}

pub async fn live_apply(
    identity: &DeviceIdentity,
    peq: PEQData,
    melody_slot: Option<u8>,
) -> Result<(PEQData, Vec<String>), String> {
    #[cfg(target_family = "wasm")]
    {
        return match web_execute(
            identity,
            None,
            DeviceCommand::LiveApply { peq, melody_slot },
        )
        .await?
        {
            DeviceOutcome::Write(write) => Ok((write.committed, write.warnings)),
            _ => Err("Unexpected outcome from live apply".into()),
        };
    }
    #[cfg(not(target_family = "wasm"))]
    {
        with_session(identity, |session, _profile| {
            session.set_live_melody_slot(melody_slot)?;
            glacier_core::device::block_on(session.live_apply(peq))
        })
    }
}

pub async fn firmware_version(identity: &DeviceIdentity) -> Result<Option<String>, String> {
    #[cfg(target_family = "wasm")]
    {
        return match web_execute(identity, None, DeviceCommand::Firmware).await? {
            DeviceOutcome::Firmware(version) => Ok(version),
            _ => Err("Unexpected outcome from firmware read".into()),
        };
    }
    #[cfg(not(target_family = "wasm"))]
    {
        with_session(identity, |session, _profile| {
            glacier_core::device::block_on(session.firmware_version())
        })
    }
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

pub async fn utility_status(identity: &DeviceIdentity) -> Result<UtilitySnapshot, String> {
    #[cfg(target_family = "wasm")]
    {
        return expect_utility(web_execute(identity, None, DeviceCommand::UtilityStatus).await?);
    }
    #[cfg(not(target_family = "wasm"))]
    {
        with_session(identity, |session, _profile| {
            glacier_core::device::block_on(session.utility_status()).map(to_snapshot)
        })
    }
}

pub async fn set_filter_mode(
    identity: &DeviceIdentity,
    mode: &str,
) -> Result<UtilitySnapshot, String> {
    #[cfg(target_family = "wasm")]
    {
        return expect_utility(
            web_execute(
                identity,
                None,
                DeviceCommand::FilterMode {
                    mode: mode.to_string(),
                },
            )
            .await?,
        );
    }
    #[cfg(not(target_family = "wasm"))]
    {
        with_session(identity, |session, _profile| {
            glacier_core::device::block_on(session.set_filter_mode(mode)).map(to_snapshot)
        })
    }
}

pub async fn set_amp_mode(
    identity: &DeviceIdentity,
    class_ab: bool,
) -> Result<UtilitySnapshot, String> {
    #[cfg(target_family = "wasm")]
    {
        return expect_utility(
            web_execute(identity, None, DeviceCommand::AmpMode { class_ab }).await?,
        );
    }
    #[cfg(not(target_family = "wasm"))]
    {
        with_session(identity, |session, _profile| {
            glacier_core::device::block_on(session.set_amp_mode(class_ab)).map(to_snapshot)
        })
    }
}

pub async fn set_gain_mode(
    identity: &DeviceIdentity,
    high: bool,
) -> Result<UtilitySnapshot, String> {
    #[cfg(target_family = "wasm")]
    {
        return expect_utility(
            web_execute(identity, None, DeviceCommand::GainMode { high }).await?,
        );
    }
    #[cfg(not(target_family = "wasm"))]
    {
        with_session(identity, |session, _profile| {
            glacier_core::device::block_on(session.set_gain_mode(high)).map(to_snapshot)
        })
    }
}

pub async fn set_mic_volume(identity: &DeviceIdentity, db: i8) -> Result<UtilitySnapshot, String> {
    #[cfg(target_family = "wasm")]
    {
        return expect_utility(web_execute(identity, None, DeviceCommand::MicVolume { db }).await?);
    }
    #[cfg(not(target_family = "wasm"))]
    {
        with_session(identity, |session, _profile| {
            glacier_core::device::block_on(session.set_mic_volume(db)).map(to_snapshot)
        })
    }
}

pub async fn set_balance(
    identity: &DeviceIdentity,
    balance: i8,
) -> Result<UtilitySnapshot, String> {
    #[cfg(target_family = "wasm")]
    {
        return expect_utility(
            web_execute(identity, None, DeviceCommand::Balance { balance }).await?,
        );
    }
    #[cfg(not(target_family = "wasm"))]
    {
        with_session(identity, |session, _profile| {
            glacier_core::device::block_on(session.set_balance(balance)).map(to_snapshot)
        })
    }
}

pub async fn reset_eq(
    identity: &DeviceIdentity,
    melody_slot: Option<u8>,
    fiio_slot: Option<u8>,
) -> Result<bool, String> {
    #[cfg(target_family = "wasm")]
    {
        return match web_execute(
            identity,
            None,
            DeviceCommand::ResetEq {
                melody_slot,
                fiio_slot,
            },
        )
        .await?
        {
            DeviceOutcome::Restarts(restarts) => Ok(restarts),
            _ => Err("Unexpected outcome from EQ reset".into()),
        };
    }
    #[cfg(not(target_family = "wasm"))]
    {
        with_session(identity, |session, _profile| {
            if let Some(slot) = fiio_slot {
                session.set_fiio_write_slot(slot)?;
            } else if let Some(slot) = melody_slot {
                session.set_melody_write_slot(slot)?;
            }
            glacier_core::device::block_on(session.reset_eq())
        })
    }
}

pub async fn reset_controls(identity: &DeviceIdentity) -> Result<UtilitySnapshot, String> {
    #[cfg(target_family = "wasm")]
    {
        if web_profile(identity)?.controls == Some(Controls::Cayin) {
            web_execute(identity, None, DeviceCommand::CayinReset { factory: false }).await?;
            return expect_utility(
                web_execute(identity, None, DeviceCommand::UtilityStatus).await?,
            );
        }
        return expect_utility(web_execute(identity, None, DeviceCommand::ResetControls).await?);
    }
    #[cfg(not(target_family = "wasm"))]
    {
        with_session(identity, |session, profile| {
            if profile.controls == Some(Controls::Cayin) {
                glacier_core::device::block_on(session.cayin_reset_controls())?;
                return glacier_core::device::block_on(session.utility_status()).map(to_snapshot);
            }
            glacier_core::device::block_on(session.reset_controls()).map(to_snapshot)
        })
    }
}

pub async fn factory_reset(identity: &DeviceIdentity) -> Result<(), String> {
    #[cfg(target_family = "wasm")]
    {
        web_execute(identity, None, DeviceCommand::FactoryReset).await?;
        return Ok(());
    }
    #[cfg(not(target_family = "wasm"))]
    {
        with_session(identity, |session, _profile| {
            glacier_core::device::block_on(session.factory_reset())
        })
    }
}

pub async fn melody_name(identity: &DeviceIdentity, slot: u8) -> Result<String, String> {
    #[cfg(target_family = "wasm")]
    {
        return match web_execute(
            identity,
            None,
            DeviceCommand::MelodyName { slot, name: None },
        )
        .await?
        {
            DeviceOutcome::Name(name) => Ok(name),
            _ => Err("Unexpected outcome from Melody name read".into()),
        };
    }
    #[cfg(not(target_family = "wasm"))]
    {
        with_session(identity, |session, _profile| {
            glacier_core::device::block_on(session.melody_name(slot))
        })
    }
}

pub async fn set_melody_name(
    identity: &DeviceIdentity,
    slot: u8,
    name: &str,
) -> Result<String, String> {
    #[cfg(target_family = "wasm")]
    {
        return match web_execute(
            identity,
            None,
            DeviceCommand::MelodyName {
                slot,
                name: Some(name.to_string()),
            },
        )
        .await?
        {
            DeviceOutcome::Name(name) => Ok(name),
            _ => Err("Unexpected outcome from Melody name write".into()),
        };
    }
    #[cfg(not(target_family = "wasm"))]
    {
        with_session(identity, |session, _profile| {
            glacier_core::device::block_on(session.set_melody_name(slot, name))
        })
    }
}

pub async fn melody_preset(
    identity: &DeviceIdentity,
    preset: Option<u8>,
) -> Result<Option<u8>, String> {
    #[cfg(target_family = "wasm")]
    {
        return expect_control(
            web_execute(
                identity,
                None,
                DeviceCommand::MelodyControl { value: preset },
            )
            .await?,
        );
    }
    #[cfg(not(target_family = "wasm"))]
    {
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
}

pub async fn select_user_bank_and_read(
    identity: &DeviceIdentity,
    slot: u8,
    is_melody: bool,
) -> Result<(PEQData, Vec<String>), String> {
    #[cfg(target_family = "wasm")]
    {
        if is_melody {
            web_execute(
                identity,
                None,
                DeviceCommand::MelodyControl { value: Some(slot) },
            )
            .await?;
        } else {
            web_execute(identity, None, DeviceCommand::UserEqBank { slot }).await?;
        }
        return expect_read(web_execute(identity, None, DeviceCommand::Pull).await?);
    }
    #[cfg(not(target_family = "wasm"))]
    {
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
}

pub async fn ja11_read_all(identity: &DeviceIdentity) -> Result<Ja11ReadResults, String> {
    #[cfg(target_family = "wasm")]
    {
        let mut results = Vec::new();
        for key in ["microphone", "uac", "volume"] {
            let mut last_error = String::from("JA11 read timeout");
            let mut outcome = None;
            for attempt in 0..3 {
                if attempt > 0 {
                    web_sleep(identity, 400).await;
                }
                match web_execute(
                    identity,
                    None,
                    DeviceCommand::Ja11Control {
                        control: key.to_string(),
                        value: None,
                    },
                )
                .await
                {
                    Ok(DeviceOutcome::Control(Some(value))) => {
                        outcome = Some(Ok(value));
                        break;
                    }
                    Ok(_) => last_error = "JA11 read returned no value".into(),
                    Err(error) => last_error = error,
                }
            }
            results.push((key.to_string(), outcome.unwrap_or(Err(last_error))));
        }
        return Ok(results);
    }
    #[cfg(not(target_family = "wasm"))]
    {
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
}

pub async fn ja11_control(
    identity: &DeviceIdentity,
    control: &str,
    value: Option<u8>,
) -> Result<Option<u8>, String> {
    #[cfg(target_family = "wasm")]
    {
        return expect_control(
            web_execute(
                identity,
                None,
                DeviceCommand::Ja11Control {
                    control: control.to_string(),
                    value,
                },
            )
            .await?,
        );
    }
    #[cfg(not(target_family = "wasm"))]
    {
        with_session(identity, |session, _profile| {
            glacier_core::device::block_on(async {
                match value {
                    Some(value) => session.set_ja11_control(control, value).await,
                    None => session.ja11_control(control).await.map(Some),
                }
            })
        })
    }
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

pub async fn cayin_read_all(identity: &DeviceIdentity) -> Result<CayinReadResults, String> {
    #[cfg(target_family = "wasm")]
    {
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
            let result = match web_execute(
                identity,
                None,
                DeviceCommand::CayinControl {
                    control,
                    value: None,
                },
            )
            .await
            {
                Ok(DeviceOutcome::Setting(Some(value))) => Ok(value),
                Ok(DeviceOutcome::Setting(None)) => Err("Cayin read returned no value".into()),
                Ok(_) => Err("Unexpected outcome from Cayin read".into()),
                Err(error) => Err(error),
            };
            results.push((key.to_string(), result));
        }
        return Ok(results);
    }
    #[cfg(not(target_family = "wasm"))]
    {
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
}

pub async fn cayin_control(
    identity: &DeviceIdentity,
    control: &str,
    value: Option<i16>,
) -> Result<Option<i16>, String> {
    #[cfg(target_family = "wasm")]
    {
        return expect_setting(
            web_execute(
                identity,
                None,
                DeviceCommand::CayinControl {
                    control: parse_cayin_control(control)?,
                    value,
                },
            )
            .await?,
        );
    }
    #[cfg(not(target_family = "wasm"))]
    {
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
    match open_device(identity) {
        Ok((hid, profile)) => {
            if profile.controls != Some(Controls::DawnPro) {
                return Err("These controls require the original Dawn Pro (2FC6:F06A)".to_string());
            }
            let mut io = HidDawnIo { device: &hid };
            operation(&mut DawnPro::new(&mut io))
        }
        Err(error) => {
            #[cfg(target_os = "linux")]
            if crate::hid_helper::enabled() && is_permission_error(&error) {
                let api = hidapi::HidApi::new().map_err(|e| e.to_string())?;
                let profile = matched_profile(&api, identity)?;
                if profile.controls != Some(Controls::DawnPro) {
                    return Err(
                        "These controls require the original Dawn Pro (2FC6:F06A)".to_string()
                    );
                }
                return with_elevated_transport(identity, &error, |transport| {
                    let mut io = ElevatedDawnIo {
                        transport,
                        path: &identity.path,
                    };
                    operation(&mut DawnPro::new(&mut io))
                });
            }
            Err(error)
        }
    }
}

pub async fn dawn_state(identity: &DeviceIdentity) -> Result<DawnSnapshot, String> {
    #[cfg(target_family = "wasm")]
    {
        return Err(dawn_unsupported());
    }
    #[cfg(not(target_family = "wasm"))]
    {
        with_dawn(identity, read_dawn_state)
    }
}

pub async fn set_dawn_control(
    identity: &DeviceIdentity,
    control: &str,
    value: u8,
) -> Result<DawnSnapshot, String> {
    #[cfg(target_family = "wasm")]
    {
        return Err(dawn_unsupported());
    }
    #[cfg(not(target_family = "wasm"))]
    {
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
}

// ─── Web (wasm) transport ────────────────────────────────────────────────────
// The browser build runs the same async session over WebHID promises. The JS
// side (web/web-hid.js) owns device claiming, the input-report queue and
// timeouts; this side only adapts promises to DeviceIo and runs commands.

#[cfg(target_family = "wasm")]
struct WebTransport(js_sys::Object);

#[cfg(target_family = "wasm")]
impl WebTransport {
    fn call_promise(
        &self,
        name: &str,
        args: &[wasm_bindgen::JsValue],
    ) -> Result<js_sys::Promise, String> {
        let function = js_sys::Reflect::get(&self.0, &name.into())
            .map_err(|error| format!("WebHID {name} is unavailable: {error:?}"))?
            .dyn_into::<js_sys::Function>()
            .map_err(|_| format!("WebHID {name} is not a function"))?;
        let arguments = js_sys::Array::new();
        for argument in args {
            arguments.push(argument);
        }
        let value = function
            .apply(&self.0, &arguments)
            .map_err(|error| format!("WebHID {name} failed: {error:?}"))?;
        wasm_bindgen::JsCast::dyn_into(value)
            .map_err(|_| format!("WebHID {name} did not return a promise"))
    }
}

#[cfg(target_family = "wasm")]
fn js_error(error: wasm_bindgen::JsValue) -> String {
    error
        .as_string()
        .or_else(|| {
            error
                .dyn_ref::<js_sys::Error>()
                .map(|error| String::from(error.message()))
        })
        .unwrap_or_else(|| format!("{error:?}"))
}

#[cfg(target_family = "wasm")]
impl glacier_core::device::session::DeviceIo for WebTransport {
    async fn write(&mut self, data: &[u8]) -> Result<(), String> {
        let pending = self.call_promise("write", &[js_sys::Uint8Array::from(data).into()])?;
        wasm_bindgen_futures::JsFuture::from(pending)
            .await
            .map_err(js_error)?;
        Ok(())
    }

    async fn read(&mut self, timeout_ms: i32) -> Result<Vec<u8>, String> {
        let pending = self.call_promise("read", &[timeout_ms.into()])?;
        let bytes = wasm_bindgen_futures::JsFuture::from(pending)
            .await
            .map_err(js_error)?;
        if !bytes.is_instance_of::<js_sys::Uint8Array>() {
            return Err("WebHID read must return a Uint8Array".into());
        }
        Ok(js_sys::Uint8Array::new(&bytes).to_vec())
    }

    fn reads_include_report_id(&self) -> bool {
        true
    }

    async fn sleep_ms(&mut self, ms: u64) {
        let pending = self
            .call_promise("sleep", &[u64_to_f64(ms).into()])
            .expect("WebHID sleep must return a Promise");
        wasm_bindgen_futures::JsFuture::from(pending)
            .await
            .expect("WebHID timer failed");
    }
}

#[cfg(target_family = "wasm")]
fn u64_to_f64(value: u64) -> f64 {
    value as f64
}

#[cfg(target_family = "wasm")]
fn web_index(identity: &DeviceIdentity) -> usize {
    identity
        .path
        .rsplit(':')
        .next()
        .and_then(|index| index.parse().ok())
        .unwrap_or(0)
}

#[cfg(target_family = "wasm")]
fn web_transport(identity: &DeviceIdentity) -> Result<WebTransport, String> {
    let object = web_hid::object()?;
    let value = web_hid::call(&object, "transport", &[web_index(identity).into()])?;
    let transport = wasm_bindgen::JsCast::dyn_into::<js_sys::Object>(value)
        .map_err(|_| "WebHID transport is unavailable for this device".to_string())?;
    Ok(WebTransport(transport))
}

#[cfg(target_family = "wasm")]
fn web_profile(identity: &DeviceIdentity) -> Result<&'static DeviceProfile, String> {
    let object = web_hid::object()?;
    let product_name = web_hid::call(&object, "productName", &[web_index(identity).into()])?
        .as_string()
        .unwrap_or_default();
    get_supported_device_with_name(identity.vendor_id, identity.product_id, Some(&product_name))
        .ok_or_else(|| {
            format!(
                "No profile registered for {:04x}:{:04x}",
                identity.vendor_id, identity.product_id
            )
        })
}

#[cfg(target_family = "wasm")]
async fn web_execute(
    identity: &DeviceIdentity,
    progress: Option<std::sync::Arc<OpProgress>>,
    command: DeviceCommand,
) -> Result<DeviceOutcome, String> {
    let profile = web_profile(identity)?;
    let mut io = web_transport(identity)?;
    let mut progress_cb = move |message: &str, percentage: f32| {
        if let Some(shared) = &progress {
            shared.set(message, percentage);
        }
    };
    let seed = NONCE.load(Ordering::Relaxed);
    let mut session = DeviceSession::from_io(io, profile, Some(&mut progress_cb), seed);
    let result = session.execute(command).await;
    NONCE.store(session.filter_nonce(), Ordering::Relaxed);
    result
}

#[cfg(target_family = "wasm")]
async fn web_sleep(identity: &DeviceIdentity, ms: u64) {
    if let Ok(transport) = web_transport(identity)
        && let Ok(pending) = transport.call_promise("sleep", &[u64_to_f64(ms).into()])
    {
        let _ = wasm_bindgen_futures::JsFuture::from(pending).await;
    }
}

#[cfg(target_family = "wasm")]
fn expect_read(outcome: DeviceOutcome) -> Result<(PEQData, Vec<String>), String> {
    match outcome {
        DeviceOutcome::Read(read) => Ok((read.peq, read.warnings)),
        _ => Err("Unexpected outcome from device read".into()),
    }
}

#[cfg(target_family = "wasm")]
fn expect_write(outcome: DeviceOutcome) -> Result<PushOutcome, String> {
    match outcome {
        DeviceOutcome::Write(write) => Ok(PushOutcome {
            committed: write.committed,
            warnings: write.warnings,
            restarts: write.restarts,
        }),
        _ => Err("Unexpected outcome from device write".into()),
    }
}

#[cfg(target_family = "wasm")]
fn expect_utility(outcome: DeviceOutcome) -> Result<UtilitySnapshot, String> {
    match outcome {
        DeviceOutcome::Utility(state) => Ok(to_snapshot(state)),
        _ => Err("Unexpected outcome from device control".into()),
    }
}

#[cfg(target_family = "wasm")]
fn expect_control(outcome: DeviceOutcome) -> Result<Option<u8>, String> {
    match outcome {
        DeviceOutcome::Control(value) => Ok(value),
        _ => Err("Unexpected outcome from device control".into()),
    }
}

#[cfg(target_family = "wasm")]
fn expect_setting(outcome: DeviceOutcome) -> Result<Option<i16>, String> {
    match outcome {
        DeviceOutcome::Setting(value) => Ok(value),
        _ => Err("Unexpected outcome from device setting".into()),
    }
}

#[cfg(target_family = "wasm")]
fn dawn_unsupported() -> String {
    "Original Dawn Pro controls require the desktop app; WebHID cannot request its input GET_REPORT."
        .to_string()
}

// ─── Web (wasm) transport stubs ───────────────────────────────────────────────
// The desktop build talks to DACs through hidapi. The browser has no such API,
// so a web build would implement these with WebHID instead; until it does,
// every transport call fails loudly instead of pretending to work.
#[cfg(target_family = "wasm")]
pub struct WasmHidDevice;

#[cfg(target_family = "wasm")]
fn web_hid_unsupported() -> String {
    "WebHID transport is not implemented in this build".to_string()
}

#[cfg(target_family = "wasm")]
struct HidDawnIo<'a> {
    #[allow(dead_code)]
    device: &'a WasmHidDevice,
}

#[cfg(target_family = "wasm")]
impl DawnProIo for HidDawnIo<'_> {
    fn write(&mut self, _report: &[u8; OUTPUT_LEN]) -> Result<(), String> {
        Err(web_hid_unsupported())
    }

    fn get_input_report(&mut self, _report: &mut [u8; INPUT_LEN]) -> Result<usize, String> {
        Err(web_hid_unsupported())
    }
}

#[cfg(target_family = "wasm")]
struct HidBlockingIo<'a> {
    #[allow(dead_code)]
    device: &'a WasmHidDevice,
    #[allow(dead_code)]
    protocol: &'static glacier_core::device::Protocol,
}

#[cfg(target_family = "wasm")]
impl BlockingDeviceIoTrait for HidBlockingIo<'_> {
    fn write(&mut self, _data: &[u8]) -> Result<(), String> {
        Err(web_hid_unsupported())
    }

    fn read(&mut self, _timeout_ms: i32) -> Result<Vec<u8>, String> {
        Err(web_hid_unsupported())
    }

    fn reads_include_report_id(&self) -> bool {
        true
    }
}

#[cfg(target_family = "wasm")]
fn open_device(
    _identity: &DeviceIdentity,
) -> Result<(WasmHidDevice, &'static DeviceProfile), String> {
    Err(web_hid_unsupported())
}

#[cfg(target_family = "wasm")]
pub(crate) mod web_hid {
    use wasm_bindgen::{JsCast as _, JsValue};

    pub fn object() -> Result<js_sys::Object, String> {
        let window =
            web_sys::window().ok_or_else(|| "Browser window is unavailable".to_string())?;
        js_sys::Reflect::get(&window, &"glacierHid".into())
            .map_err(|error| format!("WebHID transport is unavailable: {error:?}"))?
            .dyn_into::<js_sys::Object>()
            .map_err(|_| "WebHID transport is not loaded".to_string())
    }

    pub fn call(object: &js_sys::Object, name: &str, args: &[JsValue]) -> Result<JsValue, String> {
        let function = js_sys::Reflect::get(object, &name.into())
            .map_err(|error| format!("WebHID {name} is unavailable: {error:?}"))?
            .dyn_into::<js_sys::Function>()
            .map_err(|_| format!("WebHID {name} is not a function"))?;
        let arguments = js_sys::Array::new();
        for argument in args {
            arguments.push(argument);
        }
        function
            .apply(object, &arguments)
            .map_err(|error| format!("WebHID {name} failed: {error:?}"))
    }
}

/// Authorized WebHID devices, resolved through the same catalog as desktop.
/// The browser keeps authorization; this reads what it already granted.
#[cfg(target_family = "wasm")]
pub fn scan_devices() -> Result<Vec<SimDevice>, String> {
    let object = web_hid::object()?;
    let count = web_hid::call(&object, "deviceCount", &[])?
        .as_f64()
        .unwrap_or(0.0) as usize;
    let mut devices = Vec::new();
    for index in 0..count {
        let number = |name: &str| -> Result<u16, String> {
            Ok(web_hid::call(&object, name, &[index.into()])?
                .as_f64()
                .unwrap_or(0.0) as u16)
        };
        let vendor_id = number("vendorId")?;
        let product_id = number("productId")?;
        let product_name = web_hid::call(&object, "productName", &[index.into()])?
            .as_string()
            .unwrap_or_default();
        let Some(profile) =
            get_supported_device_with_name(vendor_id, product_id, Some(&product_name))
        else {
            continue;
        };
        let mut device = SimDevice::from_profile(profile);
        device.path = format!("webhid:{vendor_id:04x}:{product_id:04x}:{index}");
        device.is_dummy = false;
        device.product_string = product_name;
        device.profile_name = SupportedDeviceInfo::from(profile).name.to_string();
        devices.push(device);
    }
    devices.sort_by(|a, b| a.profile_name.cmp(&b.profile_name));
    Ok(devices)
}

/// Must run inside the user's click: browsers only show the device chooser
/// during a gesture. The granted devices land in the cache the scan reads.
#[cfg(target_family = "wasm")]
pub fn request_web_hid_devices() {
    let result = (|| -> Result<(), String> {
        let object = web_hid::object()?;
        let filters = js_sys::Array::new();
        for profile in glacier_core::device::SUPPORTED_DEVICES {
            let filter = js_sys::Object::new();
            js_sys::Reflect::set(&filter, &"vendorId".into(), &profile.vendor_id.into())
                .map_err(|error| format!("Failed to build WebHID filter: {error:?}"))?;
            if let Some(product_id) = profile.product_id {
                js_sys::Reflect::set(&filter, &"productId".into(), &product_id.into())
                    .map_err(|error| format!("Failed to build WebHID filter: {error:?}"))?;
            }
            filters.push(&filter);
        }
        let promise: js_sys::Promise =
            wasm_bindgen::JsCast::dyn_into(web_hid::call(&object, "request", &[filters.into()])?)
                .map_err(|_| "WebHID request did not return a promise".to_string())?;
        wasm_bindgen_futures::spawn_local(async move {
            if let Err(error) = wasm_bindgen_futures::JsFuture::from(promise).await {
                crate::diagnostics::record(
                    crate::diagnostics::Level::Warn,
                    "hid",
                    format!("WebHID authorization failed: {error:?}"),
                );
            }
        });
        Ok(())
    })();
    if let Err(error) = result {
        crate::diagnostics::record(crate::diagnostics::Level::Warn, "hid", error);
    }
}
