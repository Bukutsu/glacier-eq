// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Online database download and cache. Parsing, ranking and search live in
//! `glacier_app::online`.

pub use glacier_app::online::*;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

#[cfg_attr(target_family = "wasm", path = "online_db/web.rs")]
#[cfg_attr(not(target_family = "wasm"), path = "online_db/native.rs")]
mod imp;

pub use imp::{download_database, load_cached};

pub fn is_downloaded() -> bool {
    cache_path().is_ok_and(|path| glacier_platform::storage::exists(&path))
}

pub fn clear_cache() -> Result<(), String> {
    let path = cache_path()?;
    match glacier_platform::storage::remove(&path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("Could not delete database cache: {error}")),
    }
}

pub fn cache_path() -> Result<PathBuf, String> {
    Ok(glacier_platform::dirs::data_dir()?.join("online-curves.json"))
}

#[derive(Clone, Debug, Default)]
pub struct DownloadProgress {
    pub received: Arc<AtomicU64>,
    pub total: Arc<AtomicU64>,
}

impl DownloadProgress {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn percent(&self) -> Option<f32> {
        let total = self.total.load(Ordering::Relaxed);
        if total == 0 {
            return None;
        }
        let received = self.received.load(Ordering::Relaxed).min(total);
        Some(received as f32 / total as f32)
    }
}
