// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Which DAC is which.

use super::DeviceProfile;

/// A DAC found by a scan.
#[derive(Clone)]
pub struct Device {
    pub path: String,
    pub vendor_id: u16,
    pub product_id: u16,
    pub manufacturer: String,
    pub product_string: String,
    pub profile: &'static DeviceProfile,
}

impl Device {
    pub fn identity(&self) -> DeviceIdentity {
        DeviceIdentity {
            path: self.path.clone(),
            vendor_id: self.vendor_id,
            product_id: self.product_id,
            profile_name: self.profile.name.to_string(),
        }
    }
}

/// Enough to recognize the same DAC again and to refuse a different one that
/// took over its path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceIdentity {
    pub path: String,
    pub vendor_id: u16,
    pub product_id: u16,
    pub profile_name: String,
}

impl DeviceIdentity {
    /// The same model, wherever it is plugged in now.
    pub fn is_same_model(&self, other: &Self) -> bool {
        self.vendor_id == other.vendor_id
            && self.product_id == other.product_id
            && self.profile_name == other.profile_name
    }
}
