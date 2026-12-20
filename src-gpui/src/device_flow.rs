// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Pure device ownership and reconnect-selection rules shared by the UI.

use crate::hardware::DeviceIdentity;
use crate::sim_device::SimDevice;

pub fn same_physical_identity(left: &DeviceIdentity, right: &DeviceIdentity) -> bool {
    left.vendor_id == right.vendor_id
        && left.product_id == right.product_id
        && left.profile_name == right.profile_name
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReconnectCandidate {
    Exact,
    Unique,
    Ambiguous,
    Missing,
}

pub fn reconnect_candidate(scanned: &[SimDevice], target: &DeviceIdentity) -> ReconnectCandidate {
    let compatible: Vec<&SimDevice> = scanned
        .iter()
        .filter(|device| {
            device.vendor_id == target.vendor_id
                && device.product_id == target.product_id
                && device.profile_name == target.profile_name
        })
        .collect();
    if compatible.iter().any(|device| device.path == target.path) {
        ReconnectCandidate::Exact
    } else if compatible.len() == 1 {
        ReconnectCandidate::Unique
    } else if compatible.len() > 1 {
        ReconnectCandidate::Ambiguous
    } else {
        ReconnectCandidate::Missing
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconnect_prefers_exact_path_and_rejects_ambiguous_changes() {
        let previews = SimDevice::catalog_previews();
        let first = previews.first().cloned().expect("preview");
        let mut second = first.clone();
        second.path = format!("{}-other", first.path);
        let target = DeviceIdentity::from_device(&first);
        assert_eq!(
            reconnect_candidate(&[second.clone(), first.clone()], &target),
            ReconnectCandidate::Exact
        );
        let mut moved = first.clone();
        moved.path = "/dev/hidraw-new".to_string();
        assert_eq!(
            reconnect_candidate(&[moved.clone()], &target),
            ReconnectCandidate::Unique
        );
        let mut other = second;
        other.path = "/dev/hidraw-third".to_string();
        assert_eq!(
            reconnect_candidate(&[moved, other], &target),
            ReconnectCandidate::Ambiguous
        );
        assert_eq!(
            reconnect_candidate(&[], &target),
            ReconnectCandidate::Missing
        );
    }
}
