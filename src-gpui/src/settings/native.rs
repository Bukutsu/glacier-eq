// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! settings.json with a lock file, atomic writes, and a backup of anything
//! unreadable. Paths, locking and JSON shape match the previous desktop app.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use fs2::FileExt;
use serde_json::Value as JsonValue;

use super::{AppSettings, migrate_settings, parse_settings_values};

const MAX_SETTINGS_BYTES: u64 = 1 << 20;

pub fn load() -> AppSettings {
    let Ok(path) = settings_path() else {
        return AppSettings::default();
    };
    load_settings_from_path(&path)
}

pub fn save(settings: &AppSettings) -> Result<(), String> {
    save_to_path(settings, &settings_path()?)
}

/// Save to an explicit path (fixtures, portable runs). Never re-resolves
/// global storage, so loading one path can never write another.
pub fn save_to_path(settings: &AppSettings, path: &Path) -> Result<(), String> {
    let path = path.to_path_buf();
    let directory = path
        .parent()
        .ok_or_else(|| "Settings path has no parent directory".to_string())?;
    fs::create_dir_all(directory)
        .map_err(|error| format!("Failed to create {}: {error}", directory.display()))?;
    let lock_path = path.with_file_name(".settings-operation.lock");
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&lock_path)
        .map_err(|error| format!("Failed to open settings lock: {error}"))?;
    lock.lock_exclusive()
        .map_err(|error| format!("Failed to lock settings: {error}"))?;
    let result = (|| {
        let content = serde_json::to_string_pretty(settings)
            .map_err(|error| format!("Failed to serialize settings: {error}"))?;
        glacier_platform::storage::atomic_write(&path, content.as_bytes())
    })();
    let _ = lock.unlock();
    result
}

pub fn settings_path() -> Result<PathBuf, String> {
    Ok(glacier_platform::dirs::data_dir()?.join("settings.json"))
}

fn load_settings_from_path(path: &Path) -> AppSettings {
    match read_settings_recovering(path) {
        Ok((mut loaded, recovery)) => {
            if let Some(notice) = recovery {
                eprintln!("glacier-eq-gpui: {notice}");
                crate::diagnostics::record(crate::diagnostics::Level::Warn, "storage", notice);
            }
            if migrate_settings(&mut loaded) {
                let _ = save_to_path(&loaded, path);
            }
            loaded
        }
        Err(error) => {
            eprintln!("glacier-eq-gpui: using default settings: {error}");
            crate::diagnostics::record(
                crate::diagnostics::Level::Error,
                "storage",
                format!("Settings load failed; using defaults: {error}"),
            );
            AppSettings::default()
        }
    }
}

fn read_settings_recovering(path: &Path) -> Result<(AppSettings, Option<String>), String> {
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok((AppSettings::default(), None));
        }
        Err(error) => return Err(format!("Failed to open settings file: {error}")),
    };
    if file
        .metadata()
        .map_err(|error| format!("Failed to inspect settings file: {error}"))?
        .len()
        > MAX_SETTINGS_BYTES
    {
        drop(file);
        recover_oversized_settings(path)?;
        return Ok((
            AppSettings::default(),
            Some(
                "Settings file exceeded 1 MiB and was replaced with defaults; the original was preserved as a backup."
                    .into(),
            ),
        ));
    }
    let mut bytes = Vec::new();
    file.take(MAX_SETTINGS_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("Failed to read settings file: {error}"))?;
    if bytes.len() as u64 > MAX_SETTINGS_BYTES {
        recover_oversized_settings(path)?;
        return Ok((
            AppSettings::default(),
            Some(
                "Settings file exceeded 1 MiB and was replaced with defaults; the original was preserved as a backup."
                    .into(),
            ),
        ));
    }
    let content = match String::from_utf8(bytes) {
        Ok(content) => content,
        Err(error) => {
            let bytes = error.into_bytes();
            preserve_settings_backup(path, &bytes)?;
            let defaults = AppSettings::default();
            write_recovered_settings(path, &defaults)?;
            return Ok((
                defaults,
                Some(
                    "Settings contained invalid UTF-8 and were replaced with defaults; the original was preserved as a backup."
                        .into(),
                ),
            ));
        }
    };
    let value: JsonValue = match serde_json::from_str(&content) {
        Ok(value) => value,
        Err(error) => {
            preserve_settings_backup(path, content.as_bytes())?;
            let defaults = AppSettings::default();
            write_recovered_settings(path, &defaults)?;
            return Ok((
                defaults,
                Some(format!(
                    "Settings JSON was unreadable and was replaced with defaults; the original was preserved as a backup. ({error})"
                )),
            ));
        }
    };
    let JsonValue::Object(values) = value else {
        preserve_settings_backup(path, content.as_bytes())?;
        let defaults = AppSettings::default();
        write_recovered_settings(path, &defaults)?;
        return Ok((
            defaults,
            Some(
                "Settings JSON was not an object and was replaced with defaults; the original was preserved as a backup."
                    .into(),
            ),
        ));
    };
    let (settings, malformed) = parse_settings_values(values);
    if malformed {
        preserve_settings_backup(path, content.as_bytes())?;
        write_recovered_settings(path, &settings)?;
        return Ok((
            settings,
            Some(
                "Settings contained invalid fields and were replaced with a valid copy; the original was preserved as a backup."
                    .into(),
            ),
        ));
    }
    Ok((settings, None))
}

fn write_recovered_settings(path: &Path, settings: &AppSettings) -> Result<(), String> {
    let sanitized = serde_json::to_vec_pretty(settings)
        .map_err(|error| format!("Failed to serialize recovered settings: {error}"))?;
    glacier_platform::storage::atomic_write(path, &sanitized)
}

fn recover_oversized_settings(path: &Path) -> Result<(), String> {
    let backup = next_settings_backup(path);
    fs::rename(path, &backup)
        .map_err(|error| format!("Failed to preserve oversized settings: {error}"))?;
    let defaults = AppSettings::default();
    write_recovered_settings(path, &defaults)
}

fn next_settings_backup(path: &Path) -> PathBuf {
    let mut suffix = glacier_platform::clock::SystemTime::now()
        .duration_since(glacier_platform::clock::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    loop {
        let candidate = path.with_file_name(format!("settings.json.bak.{suffix}"));
        if !candidate.exists() {
            return candidate;
        }
        suffix += 1;
    }
}

fn preserve_settings_backup(path: &Path, bytes: &[u8]) -> Result<PathBuf, String> {
    let backup = next_settings_backup(path);
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&backup)
        .map_err(|error| format!("Failed to create settings backup: {error}"))?;
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|error| format!("Failed to write settings backup: {error}"))?;
    Ok(backup)
}

#[cfg(test)]
mod tests {
    use super::super::parse_settings_str;
    use super::*;

    #[test]
    fn defaults_match_the_previous_desktop_settings() {
        let settings = AppSettings::default();
        assert!(settings.auto_pull_on_connect);
        assert!(!settings.skip_push_verification);
        assert!(settings.live_apply); // GPUI default-on (migrated); the previous default was off
        assert_eq!(settings.theme, "tokyo-night");
        assert!(settings.snap_to_iso_frequencies);
        assert!(settings.floating_graph_preview);
        assert_eq!(settings.language_preference(), "system");
        assert_eq!(settings.graph_view_mode(), "shape");
    }

    #[test]
    fn unknown_fields_round_trip_through_extra() {
        let parsed = parse_settings_str(
            r#"{"theme":"nord","futureSetting":{"a":1},"language":"de","graph_view_mode":"level"}"#,
        )
        .unwrap();
        assert_eq!(parsed.theme, "nord");
        assert_eq!(parsed.language_preference(), "de");
        assert_eq!(parsed.graph_view_mode(), "level");
        assert!(parsed.extra.contains_key("futureSetting"));
        let encoded = serde_json::to_string(&parsed).unwrap();
        let reparsed = parse_settings_str(&encoded).unwrap();
        assert!(reparsed.extra.contains_key("futureSetting"));
        assert_eq!(reparsed.language_preference(), "de");
    }

    #[test]
    fn corrupt_settings_are_preserved_before_defaults_replace_them() {
        let directory =
            std::env::temp_dir().join(format!("glacier-eq-settings-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&directory);
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("settings.json");
        fs::write(&path, b"{not valid json").unwrap();
        let loaded = load_settings_from_path(&path);
        assert!(loaded.auto_pull_on_connect);
        let backups: Vec<_> = fs::read_dir(&directory)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("settings.json.bak.")
            })
            .collect();
        assert_eq!(backups.len(), 1);
        assert_eq!(fs::read(backups[0].path()).unwrap(), b"{not valid json");
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn malformed_field_recovers_per_field_and_keeps_extra_keys() {
        let directory = std::env::temp_dir().join(format!(
            "glacier-eq-settings-malformed-{}-{}",
            std::process::id(),
            glacier_platform::clock::SystemTime::now()
                .duration_since(glacier_platform::clock::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("settings.json");
        fs::write(
            &path,
            r#"{"live_apply":"yes","theme":"nord","language":"de","legacyOnlyFutureKey":{"a":1}}"#,
        )
        .unwrap();
        let loaded = load_settings_from_path(&path);
        assert!(loaded.live_apply); // malformed recovers to the new default-on
        assert_eq!(loaded.theme, "nord");
        assert_eq!(loaded.language_preference(), "de");
        assert!(loaded.extra.contains_key("legacyOnlyFutureKey"));
        let saved: JsonValue = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(saved["theme"], "nord");
        assert_eq!(saved["language"], "de");
        assert_eq!(saved["live_apply"], true);
        assert_eq!(saved["legacyOnlyFutureKey"]["a"], 1);
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn oversized_settings_are_renamed_not_read_into_memory() {
        let directory = std::env::temp_dir().join(format!(
            "glacier-eq-settings-large-{}-{}",
            std::process::id(),
            glacier_platform::clock::SystemTime::now()
                .duration_since(glacier_platform::clock::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("settings.json");
        let file = fs::File::create(&path).unwrap();
        file.set_len(MAX_SETTINGS_BYTES + 1).unwrap();
        drop(file);
        let loaded = load_settings_from_path(&path);
        assert!(loaded.auto_pull_on_connect);
        let backups: Vec<_> = fs::read_dir(&directory)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("settings.json.bak.")
            })
            .collect();
        assert_eq!(backups.len(), 1);
        assert_eq!(
            fs::metadata(backups[0].path()).unwrap().len(),
            MAX_SETTINGS_BYTES + 1
        );
        assert!(path.is_file());
        let _ = fs::remove_dir_all(&directory);
    }
}
