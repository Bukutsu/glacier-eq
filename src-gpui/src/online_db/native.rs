// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

use std::fs;
use std::io::{BufReader, Read};
use std::sync::atomic::Ordering;
use std::time::Duration;

use super::{DATABASE_URL, DownloadProgress, MAX_DATABASE_BYTES, OnlineDatabase, cache_path};

pub fn load_cached() -> Result<Option<OnlineDatabase>, String> {
    let path = cache_path()?;
    if !glacier_platform::storage::exists(&path) {
        return Ok(None);
    }
    let metadata =
        fs::metadata(&path).map_err(|error| format!("Could not read database cache: {error}"))?;
    if metadata.len() > MAX_DATABASE_BYTES {
        return Err("Online database cache is too large".to_string());
    }
    let file =
        fs::File::open(&path).map_err(|error| format!("Could not read database cache: {error}"))?;
    OnlineDatabase::from_reader(BufReader::new(file)).map(Some)
}

/// Blocks on the network; async only to share a signature with the web build.
pub async fn download_database(progress: &DownloadProgress) -> Result<OnlineDatabase, String> {
    let agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_global(Some(Duration::from_secs(180)))
        .user_agent(concat!("Glacier-EQ/", env!("CARGO_PKG_VERSION")))
        .build()
        .new_agent();
    let mut response = agent
        .get(DATABASE_URL)
        .call()
        .map_err(|error| format!("Failed to fetch database: {error}"))?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("Failed to fetch database: {status}"));
    }
    let total: u64 = response
        .headers()
        .get("content-length")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    if total > MAX_DATABASE_BYTES {
        return Err("Online database response is too large".to_string());
    }
    progress.total.store(total, Ordering::Relaxed);
    let path = cache_path()?;
    let mut temporary =
        glacier_platform::storage::AtomicFile::create(&path, ".glacier-eq-online-")?;
    let mut chunk = [0u8; 64 * 1024];
    let mut received = 0u64;
    let mut reader = response.body_mut().as_reader();
    loop {
        let read = reader
            .read(&mut chunk)
            .map_err(|error| format!("Failed to fetch database: {error}"))?;
        if read == 0 {
            break;
        }
        received += read as u64;
        if received > MAX_DATABASE_BYTES {
            return Err("Online database response is too large".to_string());
        }
        temporary.write_all(&chunk[..read])?;
        progress.received.store(received, Ordering::Relaxed);
    }
    temporary.rewind()?;
    let database = OnlineDatabase::from_reader(BufReader::new(temporary.file_mut()))?;
    temporary.commit(false)?;
    progress.received.store(received, Ordering::Relaxed);
    progress.total.store(received, Ordering::Relaxed);
    Ok(database)
}
