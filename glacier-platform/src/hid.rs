// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Native HID transport: device discovery, opening and the io adapters the
//! core device session runs on.

use std::ffi::CString;
use std::time::Duration;

use glacier_core::device::DeviceIdentity;
use glacier_core::device::dawn_pro::{DawnProIo, INPUT_LEN, OUTPUT_LEN};
use glacier_core::device::profile::SupportedDeviceInfo;
use glacier_core::device::session::{
    BlockingDeviceIo as BlockingDeviceIoTrait, HID_READ_BUFFER_BYTES,
};
use glacier_core::device::{DeviceProfile, get_supported_device_with_name};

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
