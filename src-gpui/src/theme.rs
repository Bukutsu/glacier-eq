// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Theme preference resolution and GPUI Kit palette application.

use std::sync::{LazyLock, RwLock};

use gpui_kit::component::{Theme, ThemeRegistry};
use gpui_kit::*;

use crate::design;
use crate::themes;

pub const THEME_PREFERENCE_AUTO: &str = "auto";
pub const DEFAULT_THEME: &str = "tokyo-night";

pub const THEME_PREFERENCES: [&str; 9] = [
    "auto",
    "tokyo-night",
    "tokyo-night-storm",
    "tokyo-night-day",
    "nord",
    "dracula",
    "gruvbox",
    "catppuccin-mocha",
    "catppuccin-latte",
];

static ACTIVE_PREFERENCE: LazyLock<RwLock<String>> =
    LazyLock::new(|| RwLock::new(DEFAULT_THEME.to_string()));

/// Options offered by the desktop Settings Appearance page, in display order.
pub fn theme_options() -> [&'static str; 9] {
    THEME_PREFERENCES
}

pub fn normalize_theme(preference: &str) -> &'static str {
    match preference {
        "glacier" => "tokyo-night",
        "glacier-light" => "tokyo-night-day",
        other => THEME_PREFERENCES
            .iter()
            .copied()
            .find(|known| *known == other)
            .unwrap_or(DEFAULT_THEME),
    }
}

pub fn is_dark_appearance(appearance: WindowAppearance) -> bool {
    matches!(
        appearance,
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )
}

pub fn resolved_theme_id(preference: &str, appearance: WindowAppearance) -> &'static str {
    match normalize_theme(preference) {
        THEME_PREFERENCE_AUTO if is_dark_appearance(appearance) => "tokyo-night",
        THEME_PREFERENCE_AUTO => "tokyo-night-day",
        resolved => resolved,
    }
}

pub fn active_preference() -> String {
    ACTIVE_PREFERENCE
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

pub fn load_theme_registry(cx: &mut App) {
    if let Err(error) = ThemeRegistry::global_mut(cx)
        .load_themes_from_str(include_str!("../assets/glacier-themes.json"))
    {
        eprintln!("glacier-eq-gpui: failed to load embedded themes: {error}");
    }
}

pub fn apply(preference: &str, appearance: WindowAppearance, cx: &mut App) -> &'static str {
    let normalized = normalize_theme(preference);
    let resolved = resolved_theme_id(normalized, appearance);
    let definition = themes::theme_def(resolved).unwrap_or(&themes::THEMES[0]);

    *ACTIVE_PREFERENCE
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = normalized.to_string();
    design::set_palette(definition.palette);

    if let Some(config) = ThemeRegistry::global(cx)
        .themes()
        .get(definition.gpui_name)
        .cloned()
    {
        Theme::update(cx, |theme| {
            theme.apply_config(&config);
            // Match the original CSS font stack and type scale.
            theme.font_family = design::ui_font_family().into();
            theme.mono_font_family = design::mono_font_family().into();
            theme.font_size = px(16.);
            theme.mono_font_size = px(13.);
            theme.radius = px(6.);
            theme.radius_lg = px(10.);
            theme.shadow = false;
        });
    } else {
        eprintln!("glacier-eq-gpui: missing embedded theme {resolved}");
    }
    definition.id
}

pub fn reapply(appearance: WindowAppearance, cx: &mut App) {
    let preference = active_preference();
    apply(&preference, appearance, cx);
}
