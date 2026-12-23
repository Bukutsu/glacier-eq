// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! What replaces the system title bar: areas that drag the window, and its
//! minimize, maximize and close buttons.

use gpui_kit::assets::IconName as AssetIcon;
use gpui_kit::component::{
    Icon, Sizable as _,
    button::{Button, ButtonVariants},
    h_flex,
};
use gpui_kit::*;

use crate::design;
use crate::i18n::{self, t};

/// An area that moves the window like a title bar.
pub fn drag_area(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .window_control_area(WindowControlArea::Drag)
        .on_mouse_down(MouseButton::Left, |event, window, _| {
            if event.click_count == 2 {
                window.zoom_window();
            } else {
                window.start_window_move();
            }
        })
        .on_mouse_down(MouseButton::Right, |event, window, _| {
            window.show_window_menu(event.position);
        })
}

fn label(action: &str) -> SharedString {
    let key = match action {
        "minimize" => "window:minimize",
        "maximize" => "window:maximize",
        _ => "window:close",
    };
    let localized = t(key);
    if localized.as_ref() != key {
        return localized;
    }
    // The window controls have no catalog entries elsewhere.
    let text = match (i18n::language().as_str(), action) {
        ("de", "minimize") => "Minimieren",
        ("de", "maximize") => "Maximieren",
        ("de", "close") => "Schließen",
        ("es", "minimize") => "Minimizar",
        ("es", "maximize") => "Maximizar",
        ("es", "close") => "Cerrar",
        ("fr", "minimize") => "Réduire",
        ("fr", "maximize") => "Agrandir",
        ("fr", "close") => "Fermer",
        ("pt-BR", "minimize") => "Minimizar",
        ("pt-BR", "maximize") => "Maximizar",
        ("pt-BR", "close") => "Fechar",
        ("ja", "minimize") => "最小化",
        ("ja", "maximize") => "最大化",
        ("ja", "close") => "閉じる",
        ("th", "minimize") => "ย่อ",
        ("th", "maximize") => "ขยาย",
        ("th", "close") => "ปิด",
        ("zh-CN", "minimize") => "最小化",
        ("zh-CN", "maximize") => "最大化",
        ("zh-CN", "close") => "关闭",
        (_, "minimize") => "Minimize",
        (_, "maximize") => "Maximize",
        _ => "Close",
    };
    text.into()
}

/// The window buttons, or nothing in a browser, which has its own.
pub fn controls() -> Option<Div> {
    if cfg!(target_family = "wasm") {
        return None;
    }
    let control = |id: &'static str, action: &str, icon: AssetIcon, click: fn(&mut Window)| {
        Button::new(id)
            .ghost()
            .size(px(28.))
            .p(px(0.))
            .rounded(px(design::RADIUS))
            .accessibility_label(label(action))
            .on_click(move |_, window, _| click(window))
            .child(
                Icon::new(icon)
                    .with_size(px(14.))
                    .text_color(design::muted()),
            )
    };
    Some(
        h_flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .child(control(
                "window-minimize",
                "minimize",
                AssetIcon::Minus,
                |window| window.minimize_window(),
            ))
            .child(control(
                "window-maximize",
                "maximize",
                AssetIcon::Square,
                |window| window.zoom_window(),
            ))
            .child(control("window-close", "close", AssetIcon::X, |window| {
                window.remove_window()
            })),
    )
}
