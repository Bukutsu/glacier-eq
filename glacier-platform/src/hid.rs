// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Native HID transport: device discovery, opening and the io adapters the
//! core device session runs on.

use std::ffi::CString;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};

use glacier_core::device::DeviceIdentity;
use glacier_core::device::dawn_pro::{DawnPro, DawnProIo, INPUT_LEN, OUTPUT_LEN};
use glacier_core::device::profile::SupportedDeviceInfo;
use glacier_core::device::session::{
    BlockingDeviceIo as BlockingDeviceIoTrait, BlockingIo, DeviceCommand, DeviceOutcome,
    HID_READ_BUFFER_BYTES,
};
use glacier_core::device::{
    Controls, DeviceProfile, DeviceSession, get_supported_device_with_name,
};

static NONCE: AtomicU8 = AtomicU8::new(0);
static HID_LOCK: Mutex<()> = Mutex::new(());

/// Caller-owned notifications for one native device operation. The platform
/// layer owns the transport; the frontend decides what progress and an
/// elevated-helper spawn mean (a progress bar, stderr lines, diagnostics).
pub type ProgressHook<'a> = dyn Fn(&str, f32) + Send + Sync + 'a;
pub type SpawnHook<'a> = dyn Fn() + Send + Sync + 'a;

#[derive(Default)]
pub struct Hooks<'a> {
    pub progress: Option<&'a ProgressHook<'a>>,
    pub on_elevated_spawn: Option<&'a SpawnHook<'a>>,
}

pub struct HidDawnIo<'a> {
    pub device: &'a hidapi::HidDevice,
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

pub struct HidBlockingIo<'a> {
    pub device: &'a hidapi::HidDevice,
    pub protocol: &'static glacier_core::device::Protocol,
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
        trace("TX", data);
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
        if length > 0 {
            trace("RX", &buffer[..length]);
        }
        Ok(buffer[..length].to_vec())
    }

    fn reads_include_report_id(&self) -> bool {
        true
    }
}

fn trace(direction: &str, data: &[u8]) {
    static START: OnceLock<Instant> = OnceLock::new();
    if std::env::var_os("GLACIER_TRACE").is_none() {
        return;
    }
    let ms = START.get_or_init(Instant::now).elapsed().as_millis();
    let end = data
        .iter()
        .rposition(|byte| *byte != 0)
        .map_or(0, |i| i + 1);
    let hex: Vec<String> = data[..end.max(3.min(data.len()))]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    eprintln!("{ms:>6} {direction} {}", hex.join(" "));
}

pub fn is_permission_error(message: &str) -> bool {
    let lower = message.to_lowercase();
    lower.contains("permission denied") || lower.contains("os error 13")
}

pub fn matched_profile(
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

pub fn open_device(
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
    let message = if is_permission_error(&message) && !crate::hid_elevated::enabled() {
        format!(
            "{message}; set GLACIER_EQ_ELEVATED_HID=1 to use the opt-in elevated HID helper, or install the udev rule in Settings"
        )
    } else {
        message
    };
    Err(message)
}

/// One DAC found on the USB bus, as plain data.
pub struct FoundDevice {
    pub path: String,
    pub profile: &'static DeviceProfile,
    pub manufacturer: String,
    pub product_string: String,
    pub profile_name: String,
}

pub fn scan() -> Result<Vec<FoundDevice>, String> {
    let api = hidapi::HidApi::new().map_err(|error| error.to_string())?;
    let mut devices: Vec<FoundDevice> = Vec::new();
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
        let supported = SupportedDeviceInfo::from(profile);
        devices.push(FoundDevice {
            path,
            profile,
            manufacturer: info.manufacturer_string().unwrap_or_default().to_string(),
            product_string: info.product_string().unwrap_or_default().to_string(),
            profile_name: supported.name.to_string(),
        });
    }
    devices.sort_by(|a, b| a.profile_name.cmp(&b.profile_name));
    Ok(devices)
}
/// Blocking I/O over the opt-in elevated helper (Linux only). Mirrors
/// HidBlockingIo semantics so the same session code runs over either
/// transport.
#[cfg(target_os = "linux")]
struct ElevatedBlockingIo<'a> {
    transport: &'a mut crate::hid_elevated::ElevatedTransport,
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
    transport: &'a mut crate::hid_elevated::ElevatedTransport,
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
static ELEVATED_TRANSPORT: Mutex<Option<crate::hid_elevated::ElevatedTransport>> = Mutex::new(None);

/// Run one operation over the cached elevated transport: clear stale
/// per-operation state, open exactly the selected DAC, run, then close.
/// The caller holds HID_LOCK, so transport use stays serialized; the
/// elevated lock is only ever taken inside it.
#[cfg(target_os = "linux")]
fn with_elevated_transport<T>(
    identity: &DeviceIdentity,
    direct_error: &str,
    hooks: &Hooks<'_>,
    operation: impl FnOnce(&mut crate::hid_elevated::ElevatedTransport) -> Result<T, String>,
) -> Result<T, String> {
    let mut slot = ELEVATED_TRANSPORT.lock().unwrap_or_else(|e| e.into_inner());
    if slot.as_ref().is_some_and(|t| t.is_dead()) {
        *slot = None;
    }
    if slot.is_none() {
        match crate::hid_elevated::ElevatedTransport::spawn() {
            Ok(transport) => {
                if let Some(notice) = hooks.on_elevated_spawn {
                    notice();
                }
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

fn run_blocking_session<T>(
    io: &mut dyn BlockingDeviceIoTrait,
    profile: &'static DeviceProfile,
    hooks: &Hooks<'_>,
    operation: impl FnOnce(
        &mut DeviceSession<'_, BlockingIo<'_>>,
        &'static DeviceProfile,
    ) -> Result<T, String>,
) -> Result<T, String> {
    let mut progress_cb = |message: &str, percentage: f32| {
        if let Some(progress) = hooks.progress {
            progress(message, percentage);
        }
    };
    let seed = NONCE.load(Ordering::Relaxed);
    let mut session = DeviceSession::with_progress_and_nonce(io, profile, &mut progress_cb, seed);
    let result = operation(&mut session, profile);
    NONCE.store(session.filter_nonce(), Ordering::Relaxed);
    result
}

/// Open the selected DAC, run one session operation over the blocking
/// transport (direct hidapi, or the elevated helper on Linux when direct
/// access is denied), and close it. Operations are serialized process-wide
/// so overlapping requests cannot interleave report writes on one DAC.
pub fn with_session<T>(
    identity: &DeviceIdentity,
    hooks: &Hooks<'_>,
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
            run_blocking_session(&mut io, profile, hooks, operation)
        }
        Err(error) => {
            #[cfg(target_os = "linux")]
            if crate::hid_elevated::enabled() && is_permission_error(&error) {
                let api = hidapi::HidApi::new().map_err(|e| e.to_string())?;
                let profile = matched_profile(&api, identity)?;
                return with_elevated_transport(identity, &error, hooks, |transport| {
                    let mut io = ElevatedBlockingIo {
                        transport,
                        path: &identity.path,
                    };
                    run_blocking_session(&mut io, profile, hooks, operation)
                });
            }
            Err(error)
        }
    }
}

/// Run one typed device command over the native transport. This is the same
/// command/outcome surface the wasm transport drives, so frontends share one
/// operation vocabulary and only the byte transport differs.
pub fn execute(
    identity: &DeviceIdentity,
    hooks: &Hooks<'_>,
    command: DeviceCommand,
) -> Result<DeviceOutcome, String> {
    with_session(identity, hooks, |session, _profile| {
        glacier_core::device::block_on(session.execute(command))
    })
}

/// Check that the selected DAC can be opened (directly, or through the
/// elevated helper on Linux).
pub fn probe(identity: &DeviceIdentity, hooks: &Hooks<'_>) -> Result<(), String> {
    let _guard = HID_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    match open_device(identity) {
        Ok(_) => Ok(()),
        Err(error) => {
            #[cfg(target_os = "linux")]
            if crate::hid_elevated::enabled() && is_permission_error(&error) {
                return with_elevated_transport(identity, &error, hooks, |_| Ok(()));
            }
            Err(error)
        }
    }
}

/// Original Dawn Pro utility state, as reported by the device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DawnStatus {
    pub filter: u8,
    pub high_gain: bool,
    pub led: u8,
    pub volume_step: u8,
    pub volume_raw: u8,
}

fn read_dawn_status(dawn: &mut DawnPro<'_>) -> Result<DawnStatus, String> {
    let settings = dawn.settings()?;
    let volume = dawn.volume()?;
    Ok(DawnStatus {
        filter: settings.filter,
        high_gain: settings.high_gain,
        led: settings.led,
        volume_step: volume.step,
        volume_raw: volume.raw,
    })
}

fn with_dawn<T>(
    identity: &DeviceIdentity,
    hooks: &Hooks<'_>,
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
            if crate::hid_elevated::enabled() && is_permission_error(&error) {
                let api = hidapi::HidApi::new().map_err(|e| e.to_string())?;
                let profile = matched_profile(&api, identity)?;
                if profile.controls != Some(Controls::DawnPro) {
                    return Err(
                        "These controls require the original Dawn Pro (2FC6:F06A)".to_string()
                    );
                }
                return with_elevated_transport(identity, &error, hooks, |transport| {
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

pub fn dawn_status(identity: &DeviceIdentity, hooks: &Hooks<'_>) -> Result<DawnStatus, String> {
    with_dawn(identity, hooks, read_dawn_status)
}

pub fn dawn_set(
    identity: &DeviceIdentity,
    hooks: &Hooks<'_>,
    control: &str,
    value: u8,
) -> Result<DawnStatus, String> {
    with_dawn(identity, hooks, |dawn| {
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
        read_dawn_status(dawn)
    })
}
