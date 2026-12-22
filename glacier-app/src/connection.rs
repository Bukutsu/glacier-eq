// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Finding a DAC again after it restarts.

use glacier_core::device::{Device, DeviceIdentity};

#[derive(Clone)]
pub enum Reconnect {
    Found(Device),
    /// Nothing that matches is plugged in yet.
    Missing,
    /// Several identical DACs are plugged in and none is at the old path, so
    /// the user has to choose.
    Ambiguous,
}

/// The same path wins; otherwise the only DAC of the same model does.
pub fn find_again(scanned: &[Device], target: &DeviceIdentity) -> Reconnect {
    let mut same_model = scanned
        .iter()
        .filter(|device| device.identity().is_same_model(target));
    if let Some(device) = same_model.clone().find(|device| device.path == target.path) {
        return Reconnect::Found(device.clone());
    }
    match (same_model.next(), same_model.next()) {
        (None, _) => Reconnect::Missing,
        (Some(device), None) => Reconnect::Found(device.clone()),
        (Some(_), Some(_)) => Reconnect::Ambiguous,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glacier_core::SUPPORTED_DEVICES;

    fn at(path: &str) -> Device {
        let profile = &SUPPORTED_DEVICES[0];
        Device {
            path: path.to_string(),
            vendor_id: profile.vendor_id,
            product_id: profile.product_id.unwrap_or(0),
            manufacturer: String::new(),
            product_string: String::new(),
            profile,
        }
    }

    #[test]
    fn prefers_the_old_path_and_refuses_to_guess() {
        let target = at("hidraw1").identity();
        let path = |scanned: &[Device]| match find_again(scanned, &target) {
            Reconnect::Found(device) => device.path,
            Reconnect::Missing => "missing".into(),
            Reconnect::Ambiguous => "ambiguous".into(),
        };
        assert_eq!(path(&[at("hidraw2"), at("hidraw1")]), "hidraw1");
        assert_eq!(path(&[at("hidraw2")]), "hidraw2");
        assert_eq!(path(&[at("hidraw2"), at("hidraw3")]), "ambiguous");
        assert_eq!(path(&[]), "missing");
    }
}
