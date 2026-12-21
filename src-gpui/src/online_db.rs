// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Online database download and cache. Parsing, ranking and search live in
//! `glacier_app::online`.

pub use glacier_app::online::*;

use std::fs;
use std::io::{BufReader, Read};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

pub fn load_cached() -> Result<Option<OnlineDatabase>, String> {
    let path = cache_path()?;
    if !glacier_platform::storage::exists(&path) {
        return Ok(None);
    }
    #[cfg(target_family = "wasm")]
    {
        let bytes =
            match glacier_platform::storage::read_bounded(&path, MAX_DATABASE_BYTES as usize) {
                Ok(bytes) => bytes,
                Err(error) if error.kind() == std::io::ErrorKind::InvalidData => {
                    return Err("Online database cache is too large".to_string());
                }
                Err(error) => {
                    return Err(format!("Could not read database cache: {error}"));
                }
            };
        return OnlineDatabase::from_reader(std::io::Cursor::new(bytes)).map(Some);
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

#[cfg(target_family = "wasm")]
use wasm_bindgen::JsCast as _;

#[cfg(not(target_family = "wasm"))]
fn download_database_blocking(progress: &DownloadProgress) -> Result<OnlineDatabase, String> {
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

pub async fn download_database(progress: &DownloadProgress) -> Result<OnlineDatabase, String> {
    #[cfg(target_family = "wasm")]
    {
        download_database_web(progress).await
    }
    #[cfg(not(target_family = "wasm"))]
    {
        download_database_blocking(progress)
    }
}

#[cfg(target_family = "wasm")]
async fn download_database_web(progress: &DownloadProgress) -> Result<OnlineDatabase, String> {
    let object = crate::hardware::web_hid::object()?;
    let promise: js_sys::Promise = wasm_bindgen::JsCast::dyn_into(crate::hardware::web_hid::call(
        &object,
        "fetchText",
        &[DATABASE_URL.into()],
    )?)
    .map_err(|_| "Database fetch did not return a promise".to_string())?;
    let value = wasm_bindgen_futures::JsFuture::from(promise)
        .await
        .map_err(|error| format!("Failed to fetch database: {error:?}"))?;
    let text = value
        .as_string()
        .ok_or_else(|| "Database fetch returned non-text data".to_string())?;
    let bytes = text.into_bytes();
    if bytes.len() as u64 > MAX_DATABASE_BYTES {
        return Err("Online database response is too large".to_string());
    }
    progress.total.store(bytes.len() as u64, Ordering::Relaxed);
    let database = OnlineDatabase::from_reader(std::io::Cursor::new(bytes.clone()))?;
    let path = cache_path()?;
    // localStorage quota (~5 MB) is smaller than this database, so a failed
    // cache write must not fail the download; the parsed database still
    // serves this session.
    if let Err(error) = glacier_platform::storage::write(&path, &bytes) {
        crate::diagnostics::record(
            crate::diagnostics::Level::Warn,
            "traces",
            format!("Online database cache write failed: {error}"),
        );
    }
    progress
        .received
        .store(bytes.len() as u64, Ordering::Relaxed);
    Ok(database)
}
