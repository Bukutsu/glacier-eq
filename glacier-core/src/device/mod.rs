// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Device abstraction: supported devices, their protocols, and discovery interfaces.
//!
//! UI-agnostic — usable from the GPUI desktop app, CLI tools, or headless services.

pub mod android_usb;
pub mod capabilities;
pub mod catalog;
pub mod emulator;
pub mod families;
pub mod identity;
pub mod normalization;
pub mod packet;
pub mod profile;
pub mod protocol;
pub mod session;
pub mod timing;
pub mod udev;

pub use capabilities::{DeviceCapabilities, EditorCapabilities};
pub use catalog::{get_supported_device, get_supported_device_with_name, SUPPORTED_DEVICES};
pub use families::dawn_pro;
pub use families::walkplay::WalkplayProtocol;
pub use families::walkplay::{DacFilterMode, DacUtilityState};
pub use identity::{Device, DeviceIdentity};
pub(crate) use normalization::validate_peq_for_capabilities;
pub use normalization::{
    is_default_peq_for_device, normalize_peq_for_capabilities, normalize_peq_for_device,
    normalize_peq_for_profile, validate_peq,
};
pub use packet::Packet;
pub use profile::{Controls, DacSpec, DeviceProfile, SupportedDeviceInfo};
pub use protocol::{EqProtocol, GainEncoding, Protocol, Quirks, UNKNOWN};
pub use session::{block_on, DeviceIo, DeviceSession, Progress, HID_READ_BUFFER_BYTES};

pub use timing::WriteTiming;
