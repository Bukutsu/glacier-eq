// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Pure device ownership and reconnect-selection rules shared by the UI.

use crate::sim::SimDevice;
use glacier_core::device::DeviceIdentity;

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

/// The selected device resolved against both catalogs: a simulated
/// preview or a real connected DAC. Real devices win a path collision,
/// matching the selection lookup the UI has always used.
#[derive(Clone, Copy, Debug)]
pub enum Link<'a> {
    Sim(&'a SimDevice),
    Real(&'a SimDevice),
}

impl<'a> Link<'a> {
    pub fn device(self) -> &'a SimDevice {
        match self {
            Link::Sim(device) | Link::Real(device) => device,
        }
    }

    pub fn is_real(self) -> bool {
        matches!(self, Link::Real(_))
    }

    pub fn identity(self) -> Option<DeviceIdentity> {
        match self {
            Link::Real(device) => Some(DeviceIdentity::from(device)),
            Link::Sim(_) => None,
        }
    }
}

pub fn resolve_link<'a>(
    selected_path: Option<&str>,
    sim: &'a [SimDevice],
    real: &'a [SimDevice],
) -> Option<Link<'a>> {
    let path = selected_path?;
    real.iter()
        .find(|device| device.path == path)
        .map(Link::Real)
        .or_else(|| sim.iter().find(|device| device.path == path).map(Link::Sim))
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
        let target = DeviceIdentity::from(&first);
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

    #[test]
    fn resolve_link_prefers_real_then_sim_then_none() {
        let previews = SimDevice::catalog_previews();
        let first = previews.first().cloned().expect("preview");
        let mut shadow = first.clone();
        shadow.path = "shared/path".to_string();
        let mut real_shadow = shadow.clone();
        real_shadow.is_dummy = false;
        let sim = vec![shadow];
        let real = vec![real_shadow];
        let link = resolve_link(Some("shared/path"), &sim, &real).expect("resolved");
        assert!(link.is_real());
        assert_eq!(link.identity(), Some(DeviceIdentity::from(&real[0])));
        let sim_only = resolve_link(Some("shared/path"), &sim, &[]).expect("resolved");
        assert!(!sim_only.is_real());
        assert_eq!(sim_only.identity(), None);
        assert!(resolve_link(Some("missing"), &sim, &real).is_none());
        assert!(resolve_link(None, &sim, &real).is_none());
    }
}
