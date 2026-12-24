// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! The app's own font and icons.
//!
//! Icons are Phosphor drawings stored under the names the kit asks for, so
//! that the kit's widgets and our views use one set. Any other icon comes from
//! the kit.

use std::borrow::Cow;

use gpui_kit::assets::AllAssets;
use gpui_kit::{App, AssetSource, Result, SharedString};

macro_rules! icons {
    ($($name:literal,)*) => {
        fn icon(path: &str) -> Option<&'static [u8]> {
            match path {
                $(concat!("icons/", $name, ".svg") => Some(
                    include_bytes!(concat!("../assets/icons/", $name, ".svg")).as_slice(),
                ),)*
                _ => None,
            }
        }
    };
}

icons! {
    "arrow-down-to-line",
    "arrow-left-right",
    "bug",
    "check",
    "chevron-down",
    "chevron-right",
    "chevron-up",
    "chevrons-up-down",
    "circle-alert",
    "circle-check",
    "circle-x",
    "clipboard-paste",
    "close",
    "code",
    "copy",
    "cpu",
    "download",
    "external-link",
    "folder",
    "info",
    "layers",
    "link",
    "loader",
    "loader-circle",
    "lock",
    "minus",
    "palette",
    "pencil",
    "play",
    "plus",
    "redo-2",
    "rotate-cw",
    "save",
    "search",
    "settings",
    "share",
    "shield-plus",
    "sliders-horizontal",
    "sliders-vertical",
    "square",
    "target",
    "terminal",
    "trash",
    "triangle-alert",
    "undo-2",
    "unlink",
    "upload",
    "usb",
    "wrench",
    "x",
}

pub struct Assets(pub AllAssets);

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match icon(path) {
            Some(bytes) => Ok(Some(Cow::Borrowed(bytes))),
            None => self.0.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        self.0.list(path)
    }
}

pub fn register_fonts(cx: &App) {
    let mut fonts: Vec<Cow<'static, [u8]>> = vec![Cow::Borrowed(include_bytes!(
        "../assets/fonts/InterVariable.ttf"
    ))];
    // Browsers expose no system fonts to fall back on.
    if cfg!(target_family = "wasm") {
        fonts.push(Cow::Borrowed(include_bytes!(
            "../assets/fonts/DejaVuSans.ttf"
        )));
    }
    cx.text_system()
        .add_fonts(fonts)
        .expect("font registration");
}
