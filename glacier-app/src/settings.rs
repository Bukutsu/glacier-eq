// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! App settings schema shared by Glacier EQ frontends.

use serde::Serialize;
use serde_json::{Map as JsonMap, Value as JsonValue};

fn default_theme() -> String {
    "tokyo-night".to_string()
}

#[derive(Clone, Debug, Serialize)]
pub struct AppSettings {
    pub auto_pull_on_connect: bool,
    pub skip_push_verification: bool,
    pub live_apply: bool,
    pub theme: String,
    pub snap_to_iso_frequencies: bool,
    pub floating_graph_preview: bool,
    /// GPUI-migrated UI preferences live under keys the previous desktop
    /// settings struct preserves verbatim in its flattened `extra` map.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub graph_view_mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_preamp: Option<bool>,
    #[serde(flatten)]
    pub extra: JsonMap<String, JsonValue>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            auto_pull_on_connect: true,
            skip_push_verification: false,
            live_apply: true,
            theme: default_theme(),
            snap_to_iso_frequencies: true,
            floating_graph_preview: true,
            language: None,
            graph_view_mode: None,
            show_preamp: None,
            extra: JsonMap::new(),
        }
    }
}

impl AppSettings {
    pub fn language_preference(&self) -> &str {
        self.language.as_deref().unwrap_or("system")
    }

    pub fn graph_view_mode(&self) -> String {
        match self.graph_view_mode.as_deref() {
            Some("level") => "level".to_string(),
            _ => "shape".to_string(),
        }
    }
}
