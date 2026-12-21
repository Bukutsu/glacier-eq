// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Browser storage: app data paths become localStorage keys.

use std::io;
use std::path::Path;

use web_sys::Storage;

fn storage() -> Result<Storage, String> {
    web_sys::window()
        .ok_or_else(|| "Browser window is unavailable".to_string())?
        .local_storage()
        .map_err(|error| format!("Local storage is unavailable: {error:?}"))?
        .ok_or_else(|| "Local storage is unavailable".to_string())
}

pub fn read_key(key: &str) -> Result<Option<String>, String> {
    storage()?
        .get_item(key)
        .map_err(|error| format!("Failed to read {key}: {error:?}"))
}

pub fn write_key(key: &str, value: &str) -> Result<(), String> {
    storage()?
        .set_item(key, value)
        .map_err(|error| format!("Failed to save {key}: {error:?}"))
}

pub fn remove_key(key: &str) -> Result<(), String> {
    storage()?
        .remove_item(key)
        .map_err(|error| format!("Failed to remove {key}: {error:?}"))
}

fn key(path: &Path) -> String {
    format!(
        "glacier-gpui-file:{}",
        path.file_name().unwrap_or_default().to_string_lossy()
    )
}

pub fn read_bounded(path: &Path, max: usize) -> io::Result<Vec<u8>> {
    let value = read_key(&key(path)).map_err(io::Error::other)?;
    let bytes = match value {
        Some(value) => value.into_bytes(),
        None => return Err(io::Error::new(io::ErrorKind::NotFound, "not found")),
    };
    if bytes.len() > max {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "file too large"));
    }
    Ok(bytes)
}

pub fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_key(&key(path), &String::from_utf8_lossy(bytes)).map_err(io::Error::other)
}

pub fn atomic_write(path: &Path, contents: &[u8]) -> Result<(), String> {
    write(path, contents).map_err(|error| format!("Failed to write {}: {error}", path.display()))
}

pub fn remove(path: &Path) -> io::Result<()> {
    remove_key(&key(path)).map_err(io::Error::other)
}

pub fn exists(path: &Path) -> bool {
    matches!(read_key(&key(path)), Ok(Some(_)))
}
