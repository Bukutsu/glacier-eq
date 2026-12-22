// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Finding DACs and running sessions on them.
//!
//! Callers get the same session whatever is underneath: native HID, the
//! elevated helper, WebHID, or an emulated DAC in memory.

pub mod emulated;
#[cfg_attr(target_family = "wasm", path = "dac/web.rs")]
#[cfg_attr(not(target_family = "wasm"), path = "dac/native.rs")]
mod imp;

use std::sync::atomic::{AtomicU8, Ordering};

use glacier_core::DeviceError;
use glacier_core::device::{Device, DeviceIdentity, DeviceProfile, DeviceSession, Progress};

pub use imp::*;

pub type Session<'a> = DeviceSession<'a, Transport>;

static NONCE: AtomicU8 = AtomicU8::new(0);

/// Supported DACs that are plugged in and, on the web, authorized.
pub fn scan() -> Result<Vec<Device>, DeviceError> {
    let mut devices = imp::scan_hardware()?;
    devices.sort_by_key(|device| device.profile.name);
    Ok(devices)
}

async fn run_session<T>(
    io: Transport,
    profile: &'static DeviceProfile,
    progress: &dyn Fn(Progress),
    operation: impl AsyncFnOnce(&mut Session<'_>) -> Result<T, DeviceError>,
) -> (Transport, Result<T, DeviceError>) {
    let mut report = |step| progress(step);
    let seed = NONCE.load(Ordering::Relaxed);
    let mut session = DeviceSession::from_io(io, profile, Some(&mut report), seed);
    let result = operation(&mut session).await;
    NONCE.store(session.filter_nonce(), Ordering::Relaxed);
    (session.into_io(), result)
}

/// Checks that the DAC can be opened.
pub async fn probe(device: &DeviceIdentity) -> Result<(), DeviceError> {
    if emulated::is_emulated(&device.path) {
        return emulated::power_cycle(device);
    }
    imp::probe_hardware(device).await
}

/// Opens the DAC, runs one operation and closes it again. Operations never
/// overlap. On native targets this blocks until the operation is done, so run
/// it on a background thread.
pub async fn with_session<T>(
    device: &DeviceIdentity,
    progress: &dyn Fn(Progress),
    operation: impl AsyncFnOnce(&mut Session<'_>) -> Result<T, DeviceError>,
) -> Result<T, DeviceError> {
    if emulated::is_emulated(&device.path) {
        return emulated::with_session(device, progress, operation).await;
    }
    imp::with_hardware_session(device, progress, operation).await
}
