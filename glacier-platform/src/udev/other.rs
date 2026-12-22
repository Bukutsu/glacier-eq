// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

use super::UdevStatus;

const LINUX_ONLY: &str = "USB permissions are only managed on Linux.";

pub fn status() -> UdevStatus {
    UdevStatus::default()
}

pub fn install() -> Result<(), String> {
    Err(LINUX_ONLY.into())
}

pub fn uninstall() -> Result<(), String> {
    Err(LINUX_ONLY.into())
}
