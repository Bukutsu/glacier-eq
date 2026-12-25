// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Shared theme tokens parsed from glacier-themes.json (the single theme
//! source under repo-root data/, also used by the desktop GPUI palette).
//! Frontends map these tokens onto their own design systems; values that
//! only one platform needs live under glacier.android.* override keys.

use std::collections::HashMap;

use serde::Deserialize;
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThemeTokens {
    pub primary_fill: u32,
    pub on_primary_fill: u32,
    pub background: u32,
    pub foreground: u32,
    pub card: u32,
    pub popover: u32,
    pub muted: u32,
    pub border: u32,
    pub accent: u32,
    pub sidebar: u32,
    pub error_red: u32,
    pub warning: u32,
    pub tertiary: u32,
    pub curve: u32,
    pub grid: u32,
    pub grid_strong: u32,
    pub on_plot: u32,
    pub plot_colors: [u32; 10],
    pub dark: bool,
}

#[derive(Deserialize)]
struct ThemeFile {
    themes: Vec<ThemeEntry>,
}

#[derive(Deserialize)]
struct ThemeEntry {
    id: String,
    mode: String,
    colors: HashMap<String, Value>,
}

fn parse_hex(text: &str) -> Option<u32> {
    let hex = text.strip_prefix('#')?;
    let value = u32::from_str_radix(hex, 16).ok()?;
    match hex.len() {
        6 => Some(0xFF00_0000 | value),
        8 => Some(value.rotate_right(8)),
        _ => None,
    }
}

fn color(theme: &str, colors: &HashMap<String, Value>, key: &str) -> Result<u32, String> {
    let text = colors
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("theme {theme:?} is missing color {key:?}"))?;
    parse_hex(text)
        .ok_or_else(|| format!("theme {theme:?} has an invalid color at {key:?}: {text:?}"))
}

fn plot_colors(theme: &str, colors: &HashMap<String, Value>) -> Result<[u32; 10], String> {
    colors
        .get("glacier.plot_colors")
        .and_then(Value::as_array)
        .and_then(|entries| {
            let parsed: Option<Vec<u32>> = entries
                .iter()
                .map(|entry| entry.as_str().and_then(parse_hex))
                .collect();
            parsed?.try_into().ok()
        })
        .ok_or_else(|| format!("theme {theme:?} needs ten colors in glacier.plot_colors"))
}

fn color_or(
    theme: &str,
    colors: &HashMap<String, Value>,
    override_key: &str,
    key: &str,
) -> Result<u32, String> {
    if colors.contains_key(override_key) {
        color(theme, colors, override_key)
    } else {
        color(theme, colors, key)
    }
}

pub fn parse_themes(json: &str) -> Result<Vec<(String, ThemeTokens)>, String> {
    let file: ThemeFile = serde_json::from_str(json).map_err(|error| error.to_string())?;
    file.themes
        .into_iter()
        .map(|entry| {
            let colors = &entry.colors;
            let theme = entry.id.as_str();
            Ok((
                entry.id.clone(),
                ThemeTokens {
                    primary_fill: color(theme, colors, "primary.background")?,
                    on_primary_fill: color(theme, colors, "primary.foreground")?,
                    background: color(theme, colors, "background")?,
                    foreground: color(theme, colors, "foreground")?,
                    card: color(theme, colors, "list.background")?,
                    popover: color_or(
                        theme,
                        colors,
                        "glacier.android.popover",
                        "popover.background",
                    )?,
                    muted: color_or(theme, colors, "glacier.android.muted", "muted.foreground")?,
                    border: color(theme, colors, "border")?,
                    accent: color(theme, colors, "accent.background")?,
                    sidebar: color_or(
                        theme,
                        colors,
                        "glacier.android.sidebar",
                        "sidebar.background",
                    )?,
                    error_red: color(theme, colors, "danger.background")?,
                    warning: color(theme, colors, "warning.background")?,
                    tertiary: color_or(theme, colors, "glacier.android.tertiary", "base.cyan")?,
                    curve: color(theme, colors, "chart.1")?,
                    grid: color(theme, colors, "chart.grid")?,
                    grid_strong: color(theme, colors, "glacier.canvas_grid_strong")?,
                    on_plot: color(theme, colors, "glacier.on_accent")?,
                    plot_colors: plot_colors(theme, colors)?,
                    dark: entry.mode == "dark",
                },
            ))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_theme_file_parses_every_theme() {
        let json = include_str!("../../data/glacier-themes.json");
        let themes = parse_themes(json).expect("shared themes parse");
        assert_eq!(themes.len(), 10);
        let tokyo = themes
            .iter()
            .find(|(id, _)| id == "tokyo-night")
            .expect("tokyo");
        assert_eq!(tokyo.1.background, 0xFF20_212B);
        assert!(tokyo.1.dark);
        let nord = themes.iter().find(|(id, _)| id == "nord").expect("nord");
        assert_eq!(nord.1.popover, 0xFF43_4C5E);
        assert_eq!(nord.1.sidebar, 0xFF24_2933);
        let day = themes
            .iter()
            .find(|(id, _)| id == "tokyo-night-day")
            .expect("day");
        assert!(!day.1.dark);
        assert_eq!(day.1.tertiary, 0xFF08_7E9C);
        let glacier = themes
            .iter()
            .find(|(id, _)| id == "glacier")
            .expect("glacier");
        assert_eq!(glacier.1.curve, 0xFF7D_B3FB);
        assert_eq!(glacier.1.plot_colors[0], 0xFFEE_8794);
    }

    #[test]
    fn missing_color_is_an_error_not_a_default() {
        let json = r#"{"themes":[{"id":"x","mode":"dark","colors":{}}]}"#;
        assert!(parse_themes(json).is_err());
    }
}
