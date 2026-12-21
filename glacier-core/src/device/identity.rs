// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Identity of one connected DAC.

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
