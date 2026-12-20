// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Glacier EQ visual tokens shared by the GPUI views.
//!
//! The active palette is the static table in `src/themes.rs`, mirrored from
//! the previous web app's CSS custom properties and the embedded GPUI theme JSON.
//! All custom-painted surfaces read from this palette so switching the theme
//! updates both GPUI Kit controls and our own elements.

#![allow(dead_code)]

use std::sync::{LazyLock, RwLock};

use gpui_kit::component::scroll::{Scrollable, ScrollableElement as _};
use gpui_kit::*;

use crate::themes::{self, PaletteDef as Palette, THEMES};

// Typography scale (base.css).
pub const TYPE_TITLE: f32 = 22.0;
pub const TYPE_SUBTITLE: f32 = 18.0;
pub const TYPE_BODY: f32 = 16.0;
pub const TYPE_LABEL: f32 = 13.0;
pub const TYPE_SMALL: f32 = 12.0;
pub const TYPE_CAPTION: f32 = 11.0;
pub const TYPE_MICRO: f32 = 10.0;

static ACTIVE_PALETTE: LazyLock<RwLock<Palette>> = LazyLock::new(|| RwLock::new(THEMES[0].palette));

pub fn palette() -> Palette {
    *ACTIVE_PALETTE
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn set_palette(palette: Palette) {
    *ACTIVE_PALETTE
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = palette;
}

/// Bounded vertical scroll region with a visible scrollbar.
///
/// INVARIANT: the region must have a bounded height — flex_1 + min_h(0)
/// inside a bounded column, h_full inside a bounded parent, a fixed h,
/// or max_h. An auto-height region grows with its content and never
/// scrolls, silently clipping whatever overflows. Keep border/background
/// chrome on a parent wrapper so it stays fixed while the content scrolls.
///
/// Every scrolling area in this app must go through this helper; raw GPUI
/// overflow scroll calls are banned outside this function (enforced by
/// scripts/check-scrolling.sh).
pub fn v_scroll(id: &'static str) -> Scrollable<Stateful<Div>> {
    // .flex() is required: div() defaults to display Block, where flex
    // gap is ignored (children stack tight with no spacing).
    div().id(id).flex().flex_col().overflow_y_scrollbar().id(id)
}

pub fn current_theme_id() -> &'static str {
    THEMES
        .iter()
        .find(|theme| theme.palette.background == palette().background)
        .map_or(THEMES[0].id, |theme| theme.id)
}

pub fn color(hex: u32) -> Hsla {
    rgb(hex).into()
}

/// Convert a 0xRRGGBBAA palette entry to an HSLA color.
pub fn color_rgba(value: u32) -> Hsla {
    rgba(value).into()
}

pub fn background() -> Hsla {
    color_rgba(palette().background)
}

pub fn foreground() -> Hsla {
    color_rgba(palette().foreground)
}

pub fn text() -> Hsla {
    foreground()
}

pub fn card() -> Hsla {
    color_rgba(palette().card)
}

pub fn card_foreground() -> Hsla {
    color_rgba(palette().card_foreground)
}

pub fn popover() -> Hsla {
    color_rgba(palette().popover)
}

pub fn popover_foreground() -> Hsla {
    color_rgba(palette().popover_foreground)
}

pub fn muted() -> Hsla {
    color_rgba(palette().muted_foreground)
}

pub fn accent() -> Hsla {
    color_rgba(palette().accent)
}

pub fn accent_foreground() -> Hsla {
    color_rgba(palette().accent_foreground)
}

pub fn primary() -> Hsla {
    color_rgba(palette().primary)
}

pub fn primary_foreground() -> Hsla {
    color_rgba(palette().primary_foreground)
}

pub fn primary_hover() -> Hsla {
    color_rgba(palette().primary_hover)
}

pub fn ring() -> Hsla {
    color_rgba(palette().ring)
}

pub fn border() -> Hsla {
    color_rgba(palette().line_soft)
}

pub fn border_medium() -> Hsla {
    color_rgba(palette().line_medium)
}

pub fn border_subtle() -> Hsla {
    color_rgba(palette().line_subtle)
}

pub fn border_strong() -> Hsla {
    color_rgba(palette().line_strong)
}

pub fn input_border() -> Hsla {
    color_rgba(palette().input)
}

pub fn field() -> Hsla {
    color_rgba(palette().field_background)
}

pub fn sidebar() -> Hsla {
    color_rgba(palette().sidebar)
}

pub fn sidebar_foreground() -> Hsla {
    color_rgba(palette().sidebar_foreground)
}

pub fn sidebar_muted() -> Hsla {
    color_rgba(palette().sidebar_muted_foreground)
}

pub fn sidebar_border() -> Hsla {
    color_rgba(palette().sidebar_border)
}

pub fn sidebar_row_hover() -> Hsla {
    color_rgba(palette().sidebar_row_hover)
}

pub fn sidebar_row_selected() -> Hsla {
    color_rgba(palette().sidebar_row_selected)
}

pub fn destructive() -> Hsla {
    color_rgba(palette().destructive)
}

pub fn destructive_foreground() -> Hsla {
    color_rgba(palette().destructive_foreground)
}

pub fn warning_foreground() -> Hsla {
    color_rgba(palette().warning_foreground)
}

pub fn on_accent() -> Hsla {
    color_rgba(palette().on_accent)
}

pub fn blue() -> Hsla {
    color_rgba(palette().blue)
}

pub fn cyan() -> Hsla {
    color_rgba(palette().cyan)
}

pub fn red() -> Hsla {
    color_rgba(palette().red)
}

pub fn green() -> Hsla {
    color_rgba(palette().green)
}

pub fn orange() -> Hsla {
    color_rgba(palette().orange)
}

pub fn yellow() -> Hsla {
    color_rgba(palette().yellow)
}

pub fn purple() -> Hsla {
    color_rgba(palette().purple)
}

pub fn teal() -> Hsla {
    color_rgba(palette().teal)
}

pub fn bright_cyan() -> Hsla {
    color_rgba(palette().bright_cyan)
}

pub fn magenta2() -> Hsla {
    color_rgba(palette().magenta2)
}

pub fn bg_dark() -> Hsla {
    color_rgba(palette().bg_dark)
}

pub fn surface() -> Hsla {
    color_rgba(palette().surface)
}

pub fn surface_soft() -> Hsla {
    color_rgba(palette().surface_soft)
}

pub fn control() -> Hsla {
    color_rgba(palette().control)
}

pub fn control_hover() -> Hsla {
    color_rgba(palette().control_hover)
}

pub fn hover_bg() -> Hsla {
    color_rgba(palette().hover_bg)
}

pub fn plot_curve() -> Hsla {
    color_rgba(palette().plot_curve)
}

pub fn canvas_grid() -> Hsla {
    color_rgba(palette().canvas_grid)
}

pub fn canvas_grid_strong() -> Hsla {
    color_rgba(palette().canvas_grid_strong)
}

pub fn plot_colors_code() -> [u32; 10] {
    palette().plot_colors
}

pub fn plot_colors() -> [Hsla; 10] {
    palette().plot_colors.map(color_rgba)
}

pub fn error() -> Hsla {
    destructive_foreground()
}

/// Match the original CSS font stack's first installed option per platform.
pub fn ui_font_family() -> &'static str {
    #[cfg(target_os = "macos")]
    {
        ".SystemUIFont"
    }
    #[cfg(target_os = "windows")]
    {
        "Segoe UI"
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        "Noto Sans"
    }
}

pub fn mono_font_family() -> &'static str {
    #[cfg(target_os = "macos")]
    {
        "Menlo"
    }
    #[cfg(target_os = "windows")]
    {
        "Consolas"
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        "Noto Sans Mono"
    }
}

#[allow(dead_code)]
pub fn theme_ids() -> impl Iterator<Item = &'static str> {
    themes::THEMES.iter().map(|theme| theme.id)
}
