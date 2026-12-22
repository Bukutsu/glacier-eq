// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Native HID: discovery, opening, and the opt-in elevated helper on Linux.

use std::ffi::CString;
#[cfg(target_os = "linux")]
use std::sync::MutexGuard;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use glacier_core::DeviceError;
use glacier_core::device::emulator::Emulator;
use glacier_core::device::{
    Device, DeviceIdentity, DeviceIo, DeviceProfile, HID_READ_BUFFER_BYTES, Progress, Protocol,
    block_on, get_supported_device_with_name,
};

use super::{Session, run_session};
#[cfg(target_os = "linux")]
use crate::hid_elevated::{self, ElevatedTransport};

/// Overlapping operations would interleave their reports on one DAC.
static HID_LOCK: Mutex<()> = Mutex::new(());

pub enum Transport {
    Hid(HidIo),
    #[cfg(target_os = "linux")]
    Elevated(ElevatedIo),
    Emulated(Emulator),
}

impl DeviceIo for Transport {
    async fn write(&mut self, data: &[u8]) -> Result<(), DeviceError> {
        match self {
            Self::Hid(io) => io.write(data),
            #[cfg(target_os = "linux")]
            Self::Elevated(io) => io.write(data),
            Self::Emulated(io) => io.write(data).await,
        }
    }

    async fn read(&mut self, timeout_ms: i32) -> Result<Vec<u8>, DeviceError> {
        match self {
            Self::Hid(io) => io.read(timeout_ms),
            #[cfg(target_os = "linux")]
            Self::Elevated(io) => io.read(timeout_ms),
            Self::Emulated(io) => io.read(timeout_ms).await,
        }
    }

    fn reads_include_report_id(&self) -> bool {
        true
    }

    async fn input_report(&mut self, length: usize) -> Result<Vec<u8>, DeviceError> {
        match self {
            Self::Hid(io) => io.input_report(length),
            #[cfg(target_os = "linux")]
            Self::Elevated(io) => io.input_report(length),
            Self::Emulated(io) => io.input_report(length).await,
        }
    }

    async fn sleep_ms(&mut self, ms: u64) {
        match self {
            Self::Emulated(_) => {}
            _ => std::thread::sleep(Duration::from_millis(ms)),
        }
    }
}

/// One open HID device. Reports carry their report ID in byte zero.
pub struct HidIo {
    device: hidapi::HidDevice,
    #[cfg_attr(not(target_os = "windows"), expect(dead_code))]
    protocol: &'static Protocol,
}

impl HidIo {
    pub fn write(&mut self, data: &[u8]) -> Result<(), DeviceError> {
        #[cfg(target_os = "windows")]
        if self.protocol.quirks().set_report_writes {
            trace("TX", data);
            return self
                .device
                .send_output_report(data)
                .map_err(DeviceError::from_transport);
        }
        trace("TX", data);
        let written = self
            .device
            .write(data)
            .map_err(DeviceError::from_transport)?;
        // Windows pads short payloads to the report length and reports that
        // length, so only a smaller count is a partial write.
        if written < data.len() {
            return Err(format!(
                "Short HID write: expected at least {} bytes, actual {written}",
                data.len()
            )
            .into());
        }
        Ok(())
    }

    /// Empty when nothing arrived in time.
    pub fn read(&mut self, timeout_ms: i32) -> Result<Vec<u8>, DeviceError> {
        let mut buffer = [0u8; HID_READ_BUFFER_BYTES];
        let length = self
            .device
            .read_timeout(&mut buffer, timeout_ms)
            .map_err(DeviceError::from_transport)?;
        if length > 0 {
            trace("RX", &buffer[..length]);
        }
        Ok(buffer[..length].to_vec())
    }

    fn input_report(&mut self, length: usize) -> Result<Vec<u8>, DeviceError> {
        let mut report = vec![0u8; length];
        let error = match self.device.get_input_report(&mut report) {
            Ok(received) => {
                report.truncate(received);
                return Ok(report);
            }
            Err(error) => error,
        };
        // Some hosts refuse GET_REPORT but deliver the same reply on the
        // interrupt pipe, without its zero report ID.
        let received = self
            .device
            .read_timeout(&mut report[1..], 500)
            .map_err(|read_error| {
                DeviceError::from_transport(format!(
                    "input report: {error}; interrupt read: {read_error}"
                ))
            })?;
        if received == 0 {
            return Err(DeviceError::from_transport(error));
        }
        report.truncate(received + 1);
        Ok(report)
    }
}

/// With `GLACIER_TRACE` set, prints every report and its time to stderr.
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

fn hid_api() -> Result<hidapi::HidApi, DeviceError> {
    hidapi::HidApi::new().map_err(DeviceError::from_transport)
}

fn supported_profile(info: &hidapi::DeviceInfo) -> Option<&'static DeviceProfile> {
    get_supported_device_with_name(info.vendor_id(), info.product_id(), info.product_string())
}

pub(super) fn scan_hardware() -> Result<Vec<Device>, DeviceError> {
    let api = hid_api()?;
    let mut devices: Vec<Device> = Vec::new();
    for info in api.device_list() {
        let Some(profile) = supported_profile(info) else {
            continue;
        };
        let path = info.path().to_string_lossy().into_owned();
        if devices.iter().any(|device| device.path == path) {
            continue;
        }
        devices.push(Device {
            path,
            vendor_id: info.vendor_id(),
            product_id: info.product_id(),
            manufacturer: info.manufacturer_string().unwrap_or_default().to_string(),
            product_string: info.product_string().unwrap_or_default().to_string(),
            profile,
        });
    }
    Ok(devices)
}

/// The profile at this path, unless another device has taken the path over.
fn matched_profile(
    api: &hidapi::HidApi,
    identity: &DeviceIdentity,
) -> Result<&'static DeviceProfile, DeviceError> {
    let info = api
        .device_list()
        .find(|info| info.path().to_string_lossy() == identity.path)
        .ok_or_else(|| DeviceError::disconnected(format!("Device not found: {}", identity.path)))?;
    supported_profile(info)
        .filter(|profile| {
            info.vendor_id() == identity.vendor_id
                && info.product_id() == identity.product_id
                && profile.name == identity.profile_name
        })
        .ok_or_else(|| {
            DeviceError::disconnected("Device at this path changed (previous DAC disconnected)")
        })
}

/// Opens the DAC directly, without the elevated helper.
pub fn open(identity: &DeviceIdentity) -> Result<(HidIo, &'static DeviceProfile), DeviceError> {
    const ATTEMPTS: usize = 6;
    let api = hid_api()?;
    let profile = matched_profile(&api, identity)?;
    let path = CString::new(identity.path.as_bytes()).map_err(|_| "Invalid device path")?;
    // After a udev rule is installed the node can take a few hundred
    // milliseconds to settle before it becomes writable.
    let mut attempt = 1;
    let error = loop {
        match api.open_path(&path) {
            Ok(device) => {
                let protocol = profile.protocol;
                return Ok((HidIo { device, protocol }, profile));
            }
            Err(error) => {
                let error = DeviceError::from_transport(error);
                if !error.is_permission_denied() || attempt == ATTEMPTS {
                    break error;
                }
            }
        }
        attempt += 1;
        std::thread::sleep(Duration::from_millis(100));
    };
    #[cfg(target_os = "linux")]
    if error.is_permission_denied() && !hid_elevated::enabled() {
        return Err(error.note(
            "set GLACIER_EQ_ELEVATED_HID=1 to use the opt-in elevated HID helper, or install the udev rule in Settings",
        ));
    }
    Err(error)
}

fn open_transport(
    identity: &DeviceIdentity,
) -> Result<(Transport, &'static DeviceProfile), DeviceError> {
    match open(identity) {
        Ok((io, profile)) => Ok((Transport::Hid(io), profile)),
        #[cfg(target_os = "linux")]
        Err(error) if hid_elevated::enabled() && error.is_permission_denied() => {
            let profile = matched_profile(&hid_api()?, identity)?;
            let io = ElevatedIo::open(identity).map_err(|cause| error.note(cause))?;
            Ok((Transport::Elevated(io), profile))
        }
        Err(error) => Err(error),
    }
}

fn close(io: Transport) -> Result<(), DeviceError> {
    match io {
        #[cfg(target_os = "linux")]
        Transport::Elevated(io) => io.close(),
        _ => Ok(()),
    }
}

pub(super) async fn probe_hardware(identity: &DeviceIdentity) -> Result<(), DeviceError> {
    let _guard = HID_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    close(open_transport(identity)?.0)
}

pub(super) async fn with_hardware_session<T>(
    identity: &DeviceIdentity,
    progress: &dyn Fn(Progress),
    operation: impl AsyncFnOnce(&mut Session<'_>) -> Result<T, DeviceError>,
) -> Result<T, DeviceError> {
    let _guard = HID_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (io, profile) = open_transport(identity)?;
    // Every native transport blocks, so nothing here ever suspends.
    let (io, result) = block_on(run_session(io, profile, progress, operation));
    let closed = close(io);
    let value = result?;
    closed.map(|()| value)
}

#[cfg(target_os = "linux")]
static HELPER: Mutex<Option<ElevatedTransport>> = Mutex::new(None);

/// The DAC as opened by the elevated helper. The helper process is kept for
/// the next operation; the device is not.
#[cfg(target_os = "linux")]
pub struct ElevatedIo {
    helper: MutexGuard<'static, Option<ElevatedTransport>>,
    path: String,
}

#[cfg(target_os = "linux")]
impl ElevatedIo {
    fn open(identity: &DeviceIdentity) -> Result<Self, String> {
        let mut helper = HELPER.lock().unwrap_or_else(|e| e.into_inner());
        if helper.as_ref().is_none_or(ElevatedTransport::is_dead) {
            *helper = None;
            *helper = Some(
                ElevatedTransport::spawn()
                    .map_err(|error| format!("elevated HID helper unavailable: {error}"))?,
            );
            log::info!(
                "Using the opt-in elevated HID helper because direct USB access was denied; installing the udev rule avoids elevation."
            );
        }
        let mut io = Self {
            helper,
            path: identity.path.clone(),
        };
        let path = io.path.clone();
        // A crashed operation may have left it open.
        let _ = io.helper().close(&path);
        io.helper()
            .open(&path)
            .map_err(|error| format!("elevated HID helper could not open the device: {error}"))?;
        Ok(io)
    }

    fn helper(&mut self) -> &mut ElevatedTransport {
        self.helper
            .as_mut()
            .expect("the helper is running while a device is open")
    }

    fn call<T>(
        &mut self,
        operation: impl FnOnce(&mut ElevatedTransport, &str) -> Result<T, String>,
    ) -> Result<T, DeviceError> {
        let path = self.path.clone();
        operation(self.helper(), &path).map_err(DeviceError::from_transport)
    }

    fn write(&mut self, data: &[u8]) -> Result<(), DeviceError> {
        self.call(|helper, path| helper.write(path, data))
    }

    fn read(&mut self, timeout_ms: i32) -> Result<Vec<u8>, DeviceError> {
        self.call(|helper, path| helper.read(path, timeout_ms))
    }

    fn input_report(&mut self, _length: usize) -> Result<Vec<u8>, DeviceError> {
        self.call(|helper, path| helper.dawn_pro_input_report(path))
    }

    fn close(mut self) -> Result<(), DeviceError> {
        let closed = self.call(|helper, path| helper.close(path));
        if self.helper().is_dead() {
            *self.helper = None;
        }
        closed.map_err(|error| format!("elevated HID helper close failed: {error}").into())
    }
}
