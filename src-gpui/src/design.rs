// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Glacier EQ visual tokens shared by the GPUI views.
//!
//! The active palette comes from `src/palette.rs`, which reads the same
//! embedded theme JSON as the GPUI Kit controls. All custom-painted surfaces
//! read from it so switching the theme updates both GPUI Kit controls and our
//! own elements.

use std::sync::{Arc, LazyLock, RwLock};

use gpui_kit::component::scroll::{Scrollable, ScrollableElement as _};
use gpui_kit::*;

use crate::palette::{self, Palette};

// Typography scale.
pub const TYPE_TITLE: f32 = 15.0;
pub const TYPE_BODY: f32 = 14.0;
pub const TYPE_LABEL: f32 = 13.0;
pub const TYPE_SMALL: f32 = 12.0;
pub const TYPE_CAPTION: f32 = 11.0;

/// Height of buttons, inputs and dropdowns.
pub const CONTROL: f32 = 32.0;
pub const RADIUS: f32 = 8.0;
pub const CARD_RADIUS: f32 = 12.0;

static ACTIVE_PALETTE: LazyLock<RwLock<Palette>> = LazyLock::new(|| {
    RwLock::new(
        palette::palette(palette::DEFAULT_ID).expect("embedded default theme has a palette"),
    )
});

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

/// A surface raised from the background just enough to need no border.
pub fn card() -> Hsla {
    background().blend(foreground().opacity(0.04))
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

pub fn primary() -> Hsla {
    color_rgba(palette().primary)
}

pub fn primary_foreground() -> Hsla {
    color_rgba(palette().primary_foreground)
}

pub fn ring() -> Hsla {
    color_rgba(palette().ring)
}

pub fn border() -> Hsla {
    color_rgba(palette().line_soft)
}

pub fn border_subtle() -> Hsla {
    color_rgba(palette().line_subtle)
}

pub fn input_border() -> Hsla {
    color_rgba(palette().input)
}

/// The fill of inputs and dropdowns. Translucent, so it suits any surface.
pub fn field() -> Hsla {
    foreground().opacity(0.07)
}

pub fn sidebar() -> Hsla {
    color_rgba(palette().sidebar)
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

pub fn cyan() -> Hsla {
    color_rgba(palette().cyan)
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

pub fn teal() -> Hsla {
    color_rgba(palette().teal)
}

pub fn bg_dark() -> Hsla {
    color_rgba(palette().bg_dark)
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

pub fn plot_colors() -> [Hsla; 10] {
    palette().plot_colors.map(color_rgba)
}

pub fn error() -> Hsla {
    destructive_foreground()
}

pub fn ui_font_family() -> &'static str {
    "Inter Variable"
}

/// The fill of the chosen option on a field-colored track.
pub fn chosen_segment() -> Hsla {
    if background().l > 0.5 {
        background()
    } else {
        foreground().opacity(0.14)
    }
}

/// Digits of equal width, so that changing numbers stay in place.
pub fn tabular() -> FontFeatures {
    FontFeatures(Arc::new(vec![("tnum".into(), 1)]))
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
