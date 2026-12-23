// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Theme preference resolution and GPUI Kit palette application.

use std::sync::{LazyLock, RwLock};

use gpui_kit::component::{Theme, ThemeRegistry};
use gpui_kit::*;

use crate::design;
use crate::palette;

pub const THEME_PREFERENCE_AUTO: &str = "auto";
pub const DEFAULT_THEME: &str = "glacier";

static ACTIVE_PREFERENCE: LazyLock<RwLock<String>> =
    LazyLock::new(|| RwLock::new(DEFAULT_THEME.to_string()));

/// Options offered by the desktop Settings Appearance page, in display order.
pub fn theme_options() -> Vec<&'static str> {
    std::iter::once(THEME_PREFERENCE_AUTO)
        .chain(palette::theme_ids())
        .collect()
}

pub fn normalize_theme(preference: &str) -> &'static str {
    if preference == THEME_PREFERENCE_AUTO {
        return THEME_PREFERENCE_AUTO;
    }
    palette::canonical_id(preference).unwrap_or(DEFAULT_THEME)
}

pub fn is_dark_appearance(appearance: WindowAppearance) -> bool {
    matches!(
        appearance,
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )
}

pub fn resolved_theme_id(preference: &str, appearance: WindowAppearance) -> &'static str {
    match normalize_theme(preference) {
        THEME_PREFERENCE_AUTO if is_dark_appearance(appearance) => "glacier",
        THEME_PREFERENCE_AUTO => "glacier-light",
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
        .load_themes_from_str(include_str!("../../data/glacier-themes.json"))
    {
        eprintln!("glacier-eq-gpui: failed to load embedded themes: {error}");
    }
}

pub fn apply(preference: &str, appearance: WindowAppearance, cx: &mut App) -> &'static str {
    let normalized = normalize_theme(preference);
    let resolved = resolved_theme_id(normalized, appearance);
    let palette = palette::palette(resolved)
        .unwrap_or_else(|| panic!("resolved theme {resolved:?} is missing from the embedded set"));
    let gpui_name = palette::gpui_name(resolved)
        .unwrap_or_else(|| panic!("resolved theme {resolved:?} has no GPUI theme name"));

    *ACTIVE_PREFERENCE
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = normalized.to_string();
    design::set_palette(palette);

    if let Some(config) = ThemeRegistry::global(cx).themes().get(gpui_name).cloned() {
        Theme::update(cx, |theme| {
            theme.apply_config(&config);
            // One font, scale and corner size for the kit and our own views.
            theme.font_family = design::ui_font_family().into();
            theme.mono_font_family = design::mono_font_family().into();
            theme.font_size = px(16.);
            theme.mono_font_size = px(13.);
            theme.radius = px(design::RADIUS);
            theme.radius_lg = px(design::CARD_RADIUS);
            theme.shadow = false;
        });
    } else {
        eprintln!("glacier-eq-gpui: missing embedded theme {resolved}");
    }
    resolved
}

pub fn reapply(appearance: WindowAppearance, cx: &mut App) {
    let preference = active_preference();
    apply(&preference, appearance, cx);
}
