// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! WebHID. web/web-hid.js owns device authorization, the input-report queue
//! and timeouts; this side adapts its promises.

use glacier_core::DeviceError;
use glacier_core::device::emulator::Emulator;
use glacier_core::device::{
    Device, DeviceIdentity, DeviceIo, DeviceProfile, Progress, SUPPORTED_DEVICES,
    get_supported_device_with_name,
};
use js_sys::{Array, Object, Reflect, Uint8Array};
use wasm_bindgen::{JsCast as _, JsValue};

use super::{Session, run_session};
use crate::web::{self, bridge, call, call_async};

pub enum Transport {
    WebHid(WebHidIo),
    Emulated(Emulator),
}

pub struct WebHidIo(Object);

impl DeviceIo for Transport {
    async fn write(&mut self, data: &[u8]) -> Result<(), DeviceError> {
        match self {
            Self::WebHid(io) => io
                .call("write", &[Uint8Array::from(data).into()])
                .await
                .map(drop),
            Self::Emulated(io) => io.write(data).await,
        }
    }

    async fn read(&mut self, timeout_ms: i32) -> Result<Vec<u8>, DeviceError> {
        match self {
            Self::WebHid(io) => io
                .call("read", &[timeout_ms.into()])
                .await?
                .dyn_into::<Uint8Array>()
                .map(|bytes| bytes.to_vec())
                .map_err(|_| "WebHID read must return a Uint8Array".into()),
            Self::Emulated(io) => io.read(timeout_ms).await,
        }
    }

    fn reads_include_report_id(&self) -> bool {
        true
    }

    async fn input_report(&mut self, length: usize) -> Result<Vec<u8>, DeviceError> {
        match self {
            Self::WebHid(_) => Err("Original Dawn Pro controls require the desktop app; WebHID cannot request its input GET_REPORT.".into()),
            Self::Emulated(io) => io.input_report(length).await,
        }
    }

    async fn sleep_ms(&mut self, ms: u64) {
        match self {
            Self::WebHid(io) => {
                io.call("sleep", &[(ms as f64).into()])
                    .await
                    .expect("browser timers never fail");
            }
            Self::Emulated(_) => {}
        }
    }
}

impl WebHidIo {
    fn open(device: &DeviceIdentity) -> Result<Self, DeviceError> {
        call(&bridge()?, "transport", &[index_of(device).into()])
            .map_err(DeviceError::from_transport)?
            .dyn_into::<Object>()
            .map(Self)
            .map_err(|_| {
                DeviceError::disconnected("WebHID transport is unavailable for this device")
            })
    }

    async fn call(&self, name: &str, args: &[JsValue]) -> Result<JsValue, DeviceError> {
        call_async(&self.0, name, args)
            .await
            .map_err(DeviceError::from_transport)
    }
}

fn index_of(device: &DeviceIdentity) -> usize {
    device
        .path
        .rsplit(':')
        .next()
        .and_then(|index| index.parse().ok())
        .unwrap_or(0)
}

/// Devices the browser already authorized.
pub(super) fn scan_hardware() -> Result<Vec<Device>, DeviceError> {
    let bridge = bridge()?;
    let get = |name: &str, index: usize| call(&bridge, name, &[index.into()]);
    let id = |name: &str, index: usize| -> Result<u16, String> {
        Ok(get(name, index)?.as_f64().unwrap_or(0.0) as u16)
    };
    let count = call(&bridge, "deviceCount", &[])?.as_f64().unwrap_or(0.0) as usize;
    let mut devices = Vec::new();
    for index in 0..count {
        let vendor_id = id("vendorId", index)?;
        let product_id = id("productId", index)?;
        let product_string = get("productName", index)?.as_string().unwrap_or_default();
        let Some(profile) =
            get_supported_device_with_name(vendor_id, product_id, Some(&product_string))
        else {
            continue;
        };
        devices.push(Device {
            path: format!("webhid:{vendor_id:04x}:{product_id:04x}:{index}"),
            vendor_id,
            product_id,
            manufacturer: String::new(),
            product_string,
            profile,
        });
    }
    Ok(devices)
}

fn profile_of(device: &DeviceIdentity) -> Result<&'static DeviceProfile, DeviceError> {
    scan_hardware()?
        .into_iter()
        .find(|found| found.identity() == *device)
        .map(|found| found.profile)
        .ok_or_else(|| DeviceError::disconnected(format!("Device not found: {}", device.path)))
}

pub(super) async fn probe_hardware(device: &DeviceIdentity) -> Result<(), DeviceError> {
    WebHidIo::open(device)?.call("open", &[]).await.map(drop)
}

pub(super) async fn with_hardware_session<T>(
    device: &DeviceIdentity,
    progress: &dyn Fn(Progress),
    operation: impl AsyncFnOnce(&mut Session<'_>) -> Result<T, DeviceError>,
) -> Result<T, DeviceError> {
    let profile = profile_of(device)?;
    let io = Transport::WebHid(WebHidIo::open(device)?);
    run_session(io, profile, progress, operation).await.1
}

/// Shows the browser's device chooser. Browsers only allow that during a
/// click, so call this straight from the handler. Granted devices appear in
/// the next scan.
pub fn request_access() {
    let request = || -> Result<js_sys::Promise, String> {
        let filters = Array::new();
        for profile in SUPPORTED_DEVICES {
            let filter = Object::new();
            let set = |name: &str, value: u16| {
                Reflect::set(&filter, &name.into(), &value.into()).map_err(|error| {
                    format!("Failed to build WebHID filter: {}", web::message(error))
                })
            };
            set("vendorId", profile.vendor_id)?;
            if let Some(product_id) = profile.product_id {
                set("productId", product_id)?;
            }
            filters.push(&filter);
        }
        web::promise(&bridge()?, "request", &[filters.into()])
    };
    match request() {
        Ok(promise) => wasm_bindgen_futures::spawn_local(async move {
            if let Err(error) = wasm_bindgen_futures::JsFuture::from(promise).await {
                log::warn!("WebHID authorization failed: {}", web::message(error));
            }
        }),
        Err(error) => log::warn!("{error}"),
    }
}
