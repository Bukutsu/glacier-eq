// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Single source of theme data.
//!
//! The palette values live in `data/glacier-themes.json` (shared with
//! Android), which also drives
//! the GPUI Kit controls. App-only colors use `glacier.*` keys; gpui-component
//! ignores unknown keys. Missing or malformed entries are build errors, not
//! fallback defaults.

use std::collections::HashMap;
use std::sync::LazyLock;

use serde::Deserialize;
use serde_json::Value;

pub const DEFAULT_ID: &str = "tokyo-night";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub accent: u32,
    pub accent_foreground: u32,
    pub background: u32,
    pub bg_dark: u32,
    pub blue: u32,
    pub canvas_grid: u32,
    pub canvas_grid_strong: u32,
    pub card: u32,
    pub cyan: u32,
    pub destructive: u32,
    pub destructive_foreground: u32,
    pub field_background: u32,
    pub foreground: u32,
    pub green: u32,
    pub input: u32,
    pub line_medium: u32,
    pub line_soft: u32,
    pub line_subtle: u32,
    pub muted_foreground: u32,
    pub on_accent: u32,
    pub orange: u32,
    pub plot_colors: [u32; 10],
    pub plot_curve: u32,
    pub popover: u32,
    pub popover_foreground: u32,
    pub primary: u32,
    pub primary_foreground: u32,
    pub ring: u32,
    pub sidebar: u32,
    pub teal: u32,
    pub warning_foreground: u32,
    pub yellow: u32,
}

struct Theme {
    id: String,
    gpui_name: String,
    palette: Palette,
}

#[derive(Deserialize)]
struct ThemeFile {
    themes: Vec<ThemeEntry>,
}

#[derive(Deserialize)]
struct ThemeEntry {
    id: String,
    name: String,
    colors: HashMap<String, Value>,
}

static THEMES: LazyLock<Vec<Theme>> = LazyLock::new(|| {
    let file: ThemeFile = serde_json::from_str(include_str!("../../data/glacier-themes.json"))
        .expect("embedded theme JSON is malformed");
    file.themes
        .into_iter()
        .map(|entry| Theme {
            palette: Palette::from_colors(&entry.id, &entry.colors),
            id: entry.id,
            gpui_name: entry.name,
        })
        .collect()
});

fn parse_hex(text: &str) -> Option<u32> {
    u32::from_str_radix(text.strip_prefix('#')?, 16).ok()
}

fn color(theme: &str, colors: &HashMap<String, Value>, key: &str) -> u32 {
    let value = colors
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("theme {theme:?} is missing color {key:?}"));
    parse_hex(value)
        .unwrap_or_else(|| panic!("theme {theme:?} has an invalid color at {key:?}: {value:?}"))
}

impl Palette {
    fn from_colors(theme: &str, colors: &HashMap<String, Value>) -> Self {
        let entries = colors
            .get("glacier.plot_colors")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("theme {theme:?} is missing glacier.plot_colors"));
        let mut plot_colors = [0; 10];
        for (slot, entry) in plot_colors.iter_mut().zip(entries) {
            *slot = entry.as_str().and_then(parse_hex).unwrap_or_else(|| {
                panic!("theme {theme:?} has an invalid glacier.plot_colors entry")
            });
        }
        Self {
            accent: color(theme, colors, "accent.background"),
            accent_foreground: color(theme, colors, "accent.foreground"),
            background: color(theme, colors, "background"),
            bg_dark: color(theme, colors, "glacier.bg_dark"),
            blue: color(theme, colors, "base.blue"),
            canvas_grid: color(theme, colors, "chart.grid"),
            canvas_grid_strong: color(theme, colors, "glacier.canvas_grid_strong"),
            card: color(theme, colors, "list.background"),
            cyan: color(theme, colors, "base.cyan"),
            destructive: color(theme, colors, "base.red"),
            destructive_foreground: color(theme, colors, "danger.background"),
            field_background: color(theme, colors, "glacier.field_background"),
            foreground: color(theme, colors, "foreground"),
            green: color(theme, colors, "base.green"),
            input: color(theme, colors, "input.border"),
            line_medium: color(theme, colors, "glacier.line_medium"),
            line_soft: color(theme, colors, "glacier.line_soft"),
            line_subtle: color(theme, colors, "glacier.line_subtle"),
            muted_foreground: color(theme, colors, "muted.foreground"),
            on_accent: color(theme, colors, "glacier.on_accent"),
            orange: color(theme, colors, "glacier.orange"),
            plot_colors,
            plot_curve: color(theme, colors, "chart.1"),
            popover: color(theme, colors, "popover.background"),
            popover_foreground: color(theme, colors, "popover.foreground"),
            primary: color(theme, colors, "primary.background"),
            primary_foreground: color(theme, colors, "primary.foreground"),
            ring: color(theme, colors, "ring"),
            sidebar: color(theme, colors, "sidebar.background"),
            teal: color(theme, colors, "glacier.teal"),
            warning_foreground: color(theme, colors, "warning.background"),
            yellow: color(theme, colors, "base.yellow"),
        }
    }
}

pub fn theme_ids() -> impl Iterator<Item = &'static str> {
    THEMES.iter().map(|theme| theme.id.as_str())
}

pub fn palette(id: &str) -> Option<Palette> {
    THEMES
        .iter()
        .find(|theme| theme.id == id)
        .map(|theme| theme.palette)
}

pub fn gpui_name(id: &str) -> Option<&'static str> {
    THEMES
        .iter()
        .find(|theme| theme.id == id)
        .map(|theme| theme.gpui_name.as_str())
}

pub fn is_known(id: &str) -> bool {
    THEMES.iter().any(|theme| theme.id == id)
}

/// Resolve legacy aliases and known ids to the current theme id.
pub fn canonical_id(id: &str) -> Option<&'static str> {
    match id {
        "glacier" => Some("tokyo-night"),
        "glacier-light" => Some("tokyo-night-day"),
        other => THEMES
            .iter()
            .find(|theme| theme.id == other)
            .map(|theme| theme.id.as_str()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_embedded_theme_parses_with_a_gpui_name() {
        for id in theme_ids() {
            assert!(palette(id).is_some(), "{id} has a palette");
            assert!(gpui_name(id).is_some(), "{id} has a GPUI theme name");
        }
    }

    #[test]
    fn aliases_resolve_and_unknown_ids_do_not() {
        assert_eq!(canonical_id("glacier"), Some("tokyo-night"));
        assert_eq!(canonical_id("glacier-light"), Some("tokyo-night-day"));
        assert_eq!(canonical_id("nord"), Some("nord"));
        assert_eq!(canonical_id("nope"), None);
        assert!(is_known(DEFAULT_ID));
    }
}
