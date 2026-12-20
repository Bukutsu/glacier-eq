// Copyright (c) 2026 Bukutsu

//! Transitional one-time export of WebView localStorage values, so the native
//! Android app can import drafts, traces and curves after an in-place
//! upgrade. The frontend owns localStorage; this command owns the allowlist,
//! the file and the one-time guarantee. Delete with the rest of Tauri.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::profiles;

const EXPORT_FILE: &str = "legacy-webview.json";
const MAX_ENTRY_BYTES: usize = 16 * 1024 * 1024;
const MAX_TOTAL_BYTES: usize = 64 * 1024 * 1024;

/// Mirrors the frontend keys in src/lib/legacyWebviewExport.ts.
const ALLOWED_KEYS: &[&str] = &[
    "glacier-editor-draft",
    "glacier-measurements",
    "glacier-user-targets",
    "glacier-active-targets",
    "glacier.language",
    "glacier-graph-view-mode",
    "glacier-boot-theme",
];

#[derive(Debug, Deserialize)]
pub struct LegacyWebviewEntry {
    key: String,
    value: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct LegacyExportOutcome {
    status: &'static str,
    entries: usize,
    bytes: u64,
}

fn build_export(entries: Vec<LegacyWebviewEntry>) -> Result<(String, usize), String> {
    let mut keys = BTreeMap::new();
    let mut total = 0usize;
    for entry in entries {
        if !ALLOWED_KEYS.contains(&entry.key.as_str()) {
            return Err(format!("Refused unknown legacy key: {}", entry.key));
        }
        let value = entry.value.unwrap_or_default();
        if value.len() > MAX_ENTRY_BYTES {
            return Err(format!("Legacy entry {} exceeds the size limit", entry.key));
        }
        total += value.len();
        if total > MAX_TOTAL_BYTES {
            return Err("Legacy export exceeds the total size limit".into());
        }
        keys.insert(entry.key, value);
    }
    let count = keys.len();
    let payload = serde_json::json!({ "version": 1, "keys": keys });
    let text = serde_json::to_string(&payload).map_err(|error| error.to_string())?;
    Ok((text, count))
}

#[tauri::command]
pub fn export_legacy_webview_data(
    app: tauri::AppHandle,
    entries: Vec<LegacyWebviewEntry>,
) -> Result<LegacyExportOutcome, String> {
    let path = profiles::app_data_base_dir(&app)?.join(EXPORT_FILE);
    if let Ok(metadata) = std::fs::metadata(&path) {
        return Ok(LegacyExportOutcome {
            status: "already_exported",
            entries: 0,
            bytes: metadata.len(),
        });
    }
    let (text, count) = build_export(entries)?;
    crate::fsutil::atomic_write(&path, text.as_bytes())?;
    Ok(LegacyExportOutcome {
        status: "exported",
        entries: count,
        bytes: text.len() as u64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(key: &str, value: &str) -> LegacyWebviewEntry {
        LegacyWebviewEntry {
            key: key.into(),
            value: Some(value.into()),
        }
    }

    #[test]
    fn builds_a_versioned_payload_from_allowed_keys() {
        let (text, count) = build_export(vec![
            entry("glacier-editor-draft", "{"version":1}"),
            entry("glacier-measurements", "[]"),
        ])
        .expect("allowed keys");
        let payload: serde_json::Value = serde_json::from_str(&text).expect("valid json");
        assert_eq!(payload["version"], 1);
        assert_eq!(count, 2);
        assert_eq!(
            payload["keys"]["glacier-editor-draft"].as_str(),
            Some("{"version":1}")
        );
    }

    #[test]
    fn refuses_unknown_keys() {
        assert!(build_export(vec![entry("glacier-secret", "nope")]).is_err());
    }
}
