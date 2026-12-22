// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Settings as one localStorage entry.

use serde_json::Value as JsonValue;

use super::{AppSettings, migrate_settings, parse_settings_values};
use crate::diagnostics::{Level, record};

const KEY: &str = "glacier-gpui-settings";

pub fn load() -> AppSettings {
    let raw = match glacier_platform::storage::read_key(KEY) {
        Ok(Some(raw)) => raw,
        Ok(None) => return AppSettings::default(),
        Err(error) => {
            record(
                Level::Error,
                "storage",
                format!("Settings load failed; using defaults: {error}"),
            );
            return AppSettings::default();
        }
    };
    let Ok(JsonValue::Object(values)) = serde_json::from_str(&raw) else {
        record(
            Level::Warn,
            "storage",
            "Settings were unreadable; using defaults.",
        );
        return AppSettings::default();
    };
    let (mut settings, malformed) = parse_settings_values(values);
    if malformed {
        record(
            Level::Warn,
            "storage",
            "Settings contained invalid fields; using a valid copy.",
        );
    }
    if migrate_settings(&mut settings) {
        let _ = save(&settings);
    }
    settings
}

pub fn save(settings: &AppSettings) -> Result<(), String> {
    let content = serde_json::to_string_pretty(settings)
        .map_err(|error| format!("Failed to serialize settings: {error}"))?;
    glacier_platform::storage::write_key(KEY, &content)
}
