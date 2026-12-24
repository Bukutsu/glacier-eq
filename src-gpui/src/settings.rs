// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! App settings: schema parsing here, storage per target in `imp`.
//! Unknown fields survive a round trip, so older and newer builds can share
//! one file.

use serde_json::{Map as JsonMap, Value as JsonValue};

#[cfg_attr(target_family = "wasm", path = "settings/web.rs")]
#[cfg_attr(not(target_family = "wasm"), path = "settings/native.rs")]
mod imp;

#[cfg(all(test, not(target_family = "wasm")))]
pub use imp::settings_path;
pub use imp::{load, save};

pub use glacier_app::settings::AppSettings;

fn migrate_theme(theme: &str) -> &str {
    crate::palette::canonical_id(theme).unwrap_or(theme)
}

fn is_known_theme(theme: &str) -> bool {
    theme == crate::theme::THEME_PREFERENCE_AUTO
        || theme == crate::theme::THEME_PREFERENCE_CUSTOM
        || crate::palette::is_known(theme)
}

/// Live apply became the default. Installs whose file carries the old explicit
/// false from never touching the toggle are flipped once; later choices are
/// respected. Returns whether the settings changed and need saving.
fn migrate_settings(settings: &mut AppSettings) -> bool {
    const KEY: &str = "live_apply_default_v2";
    if settings.extra.contains_key(KEY) {
        return false;
    }
    settings.live_apply = true;
    settings
        .extra
        .insert(KEY.to_string(), JsonValue::Bool(true));
    true
}

fn parse_settings_values(mut values: JsonMap<String, JsonValue>) -> (AppSettings, bool) {
    let mut settings = AppSettings::default();
    let mut malformed = false;
    for (field, target) in [
        ("auto_pull_on_connect", &mut settings.auto_pull_on_connect),
        (
            "skip_push_verification",
            &mut settings.skip_push_verification,
        ),
        ("live_apply", &mut settings.live_apply),
        (
            "snap_to_iso_frequencies",
            &mut settings.snap_to_iso_frequencies,
        ),
        (
            "floating_graph_preview",
            &mut settings.floating_graph_preview,
        ),
    ] {
        if let Some(value) = values.remove(field) {
            if let Some(valid) = value.as_bool() {
                *target = valid;
            } else {
                malformed = true;
            }
        }
    }
    if let Some(value) = values.remove("theme") {
        if let Some(theme) = value.as_str() {
            let migrated = migrate_theme(theme);
            if is_known_theme(migrated) {
                settings.theme = migrated.to_string();
            } else {
                // Unknown names stay intact for newer/forked builds, matching
                // Extra-map preservation from the previous desktop app.
                settings.theme = theme.to_string();
            }
        } else {
            malformed = true;
        }
    }
    if let Some(value) = values.remove("language") {
        match value {
            JsonValue::String(language) => settings.language = Some(language),
            _ => malformed = true,
        }
    }
    if let Some(value) = values.remove("graph_view_mode") {
        match value {
            JsonValue::String(mode) => settings.graph_view_mode = Some(mode),
            _ => malformed = true,
        }
    }
    if let Some(value) = values.remove("show_preamp") {
        match value {
            JsonValue::Bool(enabled) => settings.show_preamp = Some(enabled),
            _ => malformed = true,
        }
    }
    settings.extra = values;
    (settings, malformed)
}

#[cfg(test)]
fn parse_settings_str(content: &str) -> Result<AppSettings, String> {
    let value: JsonValue = serde_json::from_str(content).map_err(|error| error.to_string())?;
    let JsonValue::Object(values) = value else {
        return Err("settings JSON was not an object".to_string());
    };
    let (settings, _) = parse_settings_values(values);
    Ok(settings)
}
