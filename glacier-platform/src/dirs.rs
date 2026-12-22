// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! App data directory resolution shared by every frontend.

use std::path::PathBuf;

#[cfg(not(target_family = "wasm"))]
const APP_IDENTIFIER: &str = "com.bukutsu.glaciereq";

/// App data directory compatible with the previous desktop app.
/// `GLACIER_EQ_HOME` overrides it for tests and portable runs.
pub fn data_dir() -> Result<PathBuf, String> {
    #[cfg(target_family = "wasm")]
    return Ok(PathBuf::from("/glacier-eq-web"));
    #[cfg(not(target_family = "wasm"))]
    {
        let dir = if let Some(home) = std::env::var_os("GLACIER_EQ_HOME").filter(|v| !v.is_empty())
        {
            PathBuf::from(home)
        } else {
            default_data_dir()?
        };
        std::fs::create_dir_all(&dir)
            .map_err(|error| format!("Failed to create {}: {error}", dir.display()))?;
        Ok(dir)
    }
}

#[cfg(not(target_family = "wasm"))]
fn default_data_dir() -> Result<PathBuf, String> {
    #[cfg(target_os = "windows")]
    {
        let base = std::env::var_os("APPDATA")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .ok_or_else(|| {
                "APPDATA is not set or is not absolute; cannot resolve Glacier EQ data directory"
                    .to_string()
            })?;
        Ok(base.join(APP_IDENTIFIER))
    }
    #[cfg(not(target_os = "windows"))]
    {
        resolve_unix_data_dir(APP_IDENTIFIER)
    }
}

#[cfg(all(not(target_os = "windows"), not(target_family = "wasm")))]
fn resolve_unix_data_dir(identifier: &str) -> Result<PathBuf, String> {
    let xdg = std::env::var_os("XDG_DATA_HOME");
    let home = std::env::var_os("HOME");
    resolve_unix_data_dir_from(identifier, xdg.as_deref(), home.as_deref())
}

#[cfg(any(test, all(not(target_os = "windows"), not(target_family = "wasm"))))]
fn resolve_unix_data_dir_from(
    identifier: &str,
    xdg: Option<&std::ffi::OsStr>,
    home: Option<&std::ffi::OsStr>,
) -> Result<PathBuf, String> {
    let xdg = xdg
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .filter(|path| path.is_absolute());
    let home = home
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .filter(|path| path.is_absolute());
    let base = xdg
        .or_else(|| home.map(|home| home.join(".local/share")))
        .ok_or_else(|| {
            "Neither XDG_DATA_HOME nor absolute HOME is set; cannot resolve Glacier EQ data directory"
                .to_string()
        })?;
    Ok(base.join(identifier))
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use super::*;

    #[test]
    fn unix_data_dir_ignores_empty_and_relative_xdg() {
        let empty = std::ffi::OsStr::new("");
        let relative = std::ffi::OsStr::new("relative-data");
        let home = std::ffi::OsStr::new("/home/tester");
        assert_eq!(
            resolve_unix_data_dir_from("com.bukutsu.glaciereq", Some(empty), Some(home)).unwrap(),
            PathBuf::from("/home/tester/.local/share/com.bukutsu.glaciereq")
        );
        assert_eq!(
            resolve_unix_data_dir_from("com.bukutsu.glaciereq", Some(relative), Some(home))
                .unwrap(),
            PathBuf::from("/home/tester/.local/share/com.bukutsu.glaciereq")
        );
        assert_eq!(
            resolve_unix_data_dir_from(
                "com.bukutsu.glaciereq",
                Some(std::ffi::OsStr::new("/tmp/xdg")),
                Some(home),
            )
            .unwrap(),
            PathBuf::from("/tmp/xdg/com.bukutsu.glaciereq")
        );
    }
}
