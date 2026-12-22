// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::atomic::Ordering;

use super::{DATABASE_URL, DownloadProgress, MAX_DATABASE_BYTES, OnlineDatabase, cache_path};

pub fn load_cached() -> Result<Option<OnlineDatabase>, String> {
    let path = cache_path()?;
    if !glacier_platform::storage::exists(&path) {
        return Ok(None);
    }
    let bytes = match glacier_platform::storage::read_bounded(&path, MAX_DATABASE_BYTES as usize) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::InvalidData => {
            return Err("Online database cache is too large".to_string());
        }
        Err(error) => {
            return Err(format!("Could not read database cache: {error}"));
        }
    };
    OnlineDatabase::from_reader(std::io::Cursor::new(bytes)).map(Some)
}

pub async fn download_database(progress: &DownloadProgress) -> Result<OnlineDatabase, String> {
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
