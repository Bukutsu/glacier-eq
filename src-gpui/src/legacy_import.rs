// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! One-time import of the previous desktop build's stored data into the GPUI
//! file formats, so switching from the previous app keeps the user's trace
//! library, draft, language and graph mode.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use rusqlite::OpenFlags;

use crate::settings::AppSettings;
use crate::traces_persist::PersistedTraces;
use glacier_app::traces::TraceData;

const MARKER: &str = "legacy-import.complete";

/// Migrate once per data directory: only when nothing was imported before
/// and the GPUI trace library does not already exist.
pub fn migrate(settings: &mut AppSettings) {
    let Ok(data_dir) = glacier_platform::dirs::data_dir() else {
        return;
    };
    if migrate_in(&data_dir, settings) {
        crate::diagnostics::record(
            crate::diagnostics::Level::Info,
            "storage",
            "Imported saved data from the previous desktop app".to_string(),
        );
    }
}

fn migrate_in(data_dir: &Path, settings: &mut AppSettings) -> bool {
    if data_dir.join(MARKER).exists() || data_dir.join("traces.json").exists() {
        return false;
    }
    let Some(storage) = find_local_storage(data_dir) else {
        return false;
    };
    let Some(items) = read_items(&storage) else {
        return false;
    };
    let mut imported_any = false;

    let measurements = items
        .get("glacier-measurements")
        .and_then(|raw| parse_traces(raw))
        .unwrap_or_default();
    let targets = items
        .get("glacier-user-targets")
        .and_then(|raw| parse_traces(raw))
        .unwrap_or_default();
    let mut active_ids: Vec<String> = items
        .get("glacier-active-targets")
        .and_then(|raw| parse_string_list(raw))
        .unwrap_or_default();
    let known: std::collections::BTreeSet<String> = targets.iter().map(|t| t.id.clone()).collect();
    active_ids.retain(|id| known.contains(id));
    let visible: Vec<String> = measurements
        .iter()
        .map(|measurement| measurement.id.clone())
        .collect();
    if !measurements.is_empty() || !targets.is_empty() {
        let traces = PersistedTraces {
            measurements,
            visible_measurement_ids: visible,
            user_targets: targets,
            active_target_ids: active_ids,
        };
        if crate::traces_persist::save_to(&data_dir.join("traces.json"), &traces).is_ok() {
            imported_any = true;
        }
    }

    if let Some(mode) = items
        .get("glacier-graph-view-mode")
        .and_then(|raw| parse_scalar(raw))
        && matches!(mode.as_str(), "shape" | "level")
    {
        settings.graph_view_mode = Some(mode);
        imported_any = true;
    }
    if let Some(language) = items
        .get("glacier.language")
        .and_then(|raw| parse_scalar(raw))
        && !language.is_empty()
        && language != "system"
    {
        settings.language = Some(language);
        imported_any = true;
    }
    if let Some(draft) = items
        .get("glacier-editor-draft")
        .and_then(|raw| parse_draft(raw))
        && crate::draft::write_value(&draft).is_ok()
    {
        imported_any = true;
    }

    let _ = std::fs::write(data_dir.join(MARKER), b"1");
    imported_any
}

fn find_local_storage(data_dir: &Path) -> Option<PathBuf> {
    let entries = std::fs::read_dir(data_dir.join("localstorage")).ok()?;
    entries.flatten().map(|entry| entry.path()).find(|path| {
        path.file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.ends_with(".localstorage"))
    })
}

/// WebKitGTK stores localStorage in an SQLite ItemTable whose values are
/// UTF-16LE blobs.
fn read_items(path: &Path) -> Option<BTreeMap<String, String>> {
    let connection =
        rusqlite::Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    let mut statement = connection
        .prepare("SELECT key, value FROM ItemTable")
        .ok()?;
    let rows = statement
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, Vec<u8>>(1)?))
        })
        .ok()?;
    let mut items = BTreeMap::new();
    for row in rows.flatten() {
        items.insert(row.0, decode_utf16_le(&row.1));
    }
    Some(items)
}

fn decode_utf16_le(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .collect();
    String::from_utf16_lossy(&units)
}

fn parse_json(raw: &str) -> Option<serde_json::Value> {
    serde_json::from_str(raw).ok()
}

/// A plain scalar may be stored raw or JSON-encoded (previous storage formats differ).
fn parse_scalar(raw: &str) -> Option<String> {
    match parse_json(raw) {
        Some(serde_json::Value::String(value)) => Some(value),
        Some(_) => None,
        None if !raw.is_empty() => Some(raw.to_string()),
        None => None,
    }
}

fn parse_string_list(raw: &str) -> Option<Vec<String>> {
    let value = parse_json(raw)?;
    let array = value.as_array()?;
    Some(
        array
            .iter()
            .filter_map(|item| item.as_str().map(str::to_string))
            .collect(),
    )
}

fn parse_traces(raw: &str) -> Option<Vec<TraceData>> {
    let value = parse_json(raw)?;
    let array = value.as_array()?;
    let traces: Vec<TraceData> = array
        .iter()
        .filter_map(|item| {
            let id = item.get("id")?.as_str()?.to_string();
            let name = item.get("name")?.as_str()?.to_string();
            let points: Vec<(f32, f32)> = item
                .get("points")?
                .as_array()?
                .iter()
                .filter_map(|point| {
                    Some((
                        point.get("freq")?.as_f64()? as f32,
                        point.get("db")?.as_f64()? as f32,
                    ))
                })
                .collect();
            (!id.is_empty() && points.len() >= 2).then_some(TraceData { id, name, points })
        })
        .collect();
    Some(traces)
}

fn parse_draft(raw: &str) -> Option<String> {
    let value = parse_json(raw)?;
    let peq: glacier_core::eq::PEQData = serde_json::from_value(value.get("peq")?.clone()).ok()?;
    let name = value
        .get("name")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_string();
    let draft = crate::draft::EditorDraft {
        version: 1,
        name,
        peq,
    };
    serde_json::to_string(&draft).ok()
}
#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("glacier-eq-legacy-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("localstorage")).expect("create");
        dir
    }

    fn seed(dir: &Path, entries: &[(&str, &str)]) {
        let path = dir
            .join("localstorage")
            .join("legacy_localhost_0.localstorage");
        let connection = rusqlite::Connection::open(&path).expect("open db");
        connection
            .execute(
                "CREATE TABLE ItemTable (key TEXT UNIQUE ON CONFLICT REPLACE, value BLOB NOT NULL ON CONFLICT FAIL)",
                [],
            )
            .expect("schema");
        for (key, value) in entries {
            let utf16: Vec<u8> = value.encode_utf16().flat_map(u16::to_le_bytes).collect();
            connection
                .execute(
                    "INSERT INTO ItemTable (key, value) VALUES (?1, ?2)",
                    rusqlite::params![key, utf16],
                )
                .expect("insert");
        }
    }

    #[test]
    fn imports_legacy_local_storage_once() {
        let dir = temp_dir("basic");
        seed(
            &dir,
            &[
                (
                    "glacier-measurements",
                    r##"[{"id":"m1","name":"Mic","color":"#fff","visible":true,"points":[{"freq":20,"db":0},{"freq":1000,"db":2},{"freq":20000,"db":0}]}]"##,
                ),
                (
                    "glacier-user-targets",
                    r##"[{"id":"user-target:abc","name":"My Target","color":"#fff","builtIn":false,"points":[{"freq":20,"db":0},{"freq":1000,"db":1}]}]"##,
                ),
                (
                    "glacier-active-targets",
                    r##"["user-target:abc","missing"]"##,
                ),
                ("glacier-graph-view-mode", r##""level""##),
                ("glacier.language", r##""de""##),
            ],
        );
        let mut settings = AppSettings::default();
        assert!(migrate_in(&dir, &mut settings));
        let traces = std::fs::read_to_string(dir.join("traces.json")).expect("traces");
        assert!(traces.contains("m1"));
        assert!(traces.contains("user-target:abc"));
        assert!(!traces.contains("missing"));
        assert_eq!(settings.graph_view_mode.as_deref(), Some("level"));
        assert_eq!(settings.language.as_deref(), Some("de"));
        assert!(dir.join(MARKER).exists());
        let mut again = AppSettings::default();
        assert!(!migrate_in(&dir, &mut again));
        assert!(again.graph_view_mode.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_storage_means_no_marker() {
        let dir = temp_dir("empty");
        let mut settings = AppSettings::default();
        assert!(!migrate_in(&dir, &mut settings));
        assert!(!dir.join(MARKER).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
