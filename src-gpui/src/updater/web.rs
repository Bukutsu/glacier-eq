// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! The browser always serves the current build, so there is nothing to update.

use std::path::{Path, PathBuf};

use super::{AvailableUpdate, UnsupportedReason, UpdateKind, UpdateProgress, UpdateSupport};

const UNAVAILABLE: &str = "Updates are not available in the browser";

pub fn detect_support() -> UpdateSupport {
    UpdateSupport {
        supported: false,
        reason: Some(UnsupportedReason::Unpackaged),
        kind: None,
    }
}

pub fn check_for_update(_: UpdateKind, _: &str) -> Result<Option<AvailableUpdate>, String> {
    Err(UNAVAILABLE.to_string())
}

pub fn download_update(_: &AvailableUpdate, _: &UpdateProgress) -> Result<PathBuf, String> {
    Err(UNAVAILABLE.to_string())
}

pub fn install_update(_: &Path, _: &AvailableUpdate) -> Result<(), String> {
    Err(UNAVAILABLE.to_string())
}
