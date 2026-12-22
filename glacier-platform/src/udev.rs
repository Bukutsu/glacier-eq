// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! The udev rule that gives the logged-in user access to supported DACs.
//! Only Linux needs one; elsewhere the status is "unsupported".

#[cfg_attr(target_os = "linux", path = "udev/linux.rs")]
#[cfg_attr(not(target_os = "linux"), path = "udev/other.rs")]
mod imp;

pub use imp::{install, status, uninstall};

pub const RULES: &str = include_str!("../../udev/69-glacier-eq.rules");

pub const INSTALL_COMMAND: &str = "sudo install -m644 69-glacier-eq.rules /etc/udev/rules.d/ &&\nsudo udevadm control --reload-rules";

#[derive(Clone, Debug, Default)]
pub struct UdevStatus {
    pub supported: bool,
    pub installed: bool,
    pub up_to_date: bool,
    pub package_managed: bool,
    pub dest_path: String,
}

impl UdevStatus {
    /// Rules that came with a system package are removed by removing it.
    pub fn is_removable(&self) -> bool {
        self.installed && !(self.package_managed && self.dest_path.starts_with("/usr/"))
    }
}
