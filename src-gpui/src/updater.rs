// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! In-app update support, check, verified download and install.
//!
//! Packaged desktop builds (Linux AppImage, Windows NSIS) can replace
//! themselves; the web build and development builds stay unsupported.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

#[cfg_attr(target_family = "wasm", path = "updater/web.rs")]
#[cfg_attr(not(target_family = "wasm"), path = "updater/native.rs")]
mod imp;

pub use imp::{check_for_update, detect_support, download_update, install_update};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(
    target_family = "wasm",
    expect(dead_code, reason = "no updates on the web")
)]
pub enum UnsupportedReason {
    SystemPackage,
    Unpackaged,
}

impl UnsupportedReason {
    pub fn key(self) -> &'static str {
        match self {
            Self::SystemPackage => "settings:updates.unsupported.systemPackage",
            Self::Unpackaged => "settings:updates.unsupported.unpackaged",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(
    target_family = "wasm",
    expect(dead_code, reason = "no updates on the web")
)]
pub enum UpdateKind {
    AppImage,
    Nsis,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UpdateSupport {
    pub supported: bool,
    pub reason: Option<UnsupportedReason>,
    pub kind: Option<UpdateKind>,
}

#[derive(Clone, Debug)]
#[cfg_attr(
    target_family = "wasm",
    expect(dead_code, reason = "no updates on the web")
)]
pub struct AvailableUpdate {
    pub version: String,
    pub notes: Option<String>,
    pub url: String,
    pub signature: String,
    pub kind: UpdateKind,
}

#[derive(Clone, Debug)]
pub enum UpdateState {
    Unsupported(UnsupportedReason),
    Idle,
    Checking,
    UpToDate,
    Available,
    Downloading {
        version: String,
        progress: f32,
        total_known: bool,
    },
    Ready {
        version: String,
    },
    Restarting {
        version: String,
    },
    Error {
        message: String,
    },
}

#[derive(Clone, Debug, Default)]
pub struct UpdateProgress {
    pub received: Arc<AtomicU64>,
    pub total: Arc<AtomicU64>,
}

impl UpdateProgress {
    pub fn percent(&self) -> (f32, bool) {
        let total = self.total.load(Ordering::Relaxed);
        let received = self.received.load(Ordering::Relaxed);
        if total == 0 {
            return (0.0, false);
        }
        (received.min(total) as f32 / total as f32, true)
    }
}
