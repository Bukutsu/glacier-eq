// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop GPUI spike for Glacier EQ.
//!
//! Scope: one real editor slice on the native GPUI stack. See
//! `src-gpui/PLAN.md` for the phased migration plan and guardrails.

mod app;
mod dac_filter;
mod design;
mod device_flow;
mod diagnostics;
mod draft;
mod eq;
mod fsutil;
mod graph;
mod hardware;
#[cfg(test)]
mod headless_tests;
mod i18n;
mod online_db;
mod settings;
mod sim_device;
mod textfile;
mod theme;
mod themes;
mod updater;

use gpui_kit::component::TitleBar;
use gpui_kit::*;

const APP_ID: &str = "com.bukutsu.glaciereq";

fn main() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(|cx| {
            gpui_kit::init(cx);
            theme::load_theme_registry(cx);
            let settings = settings::AppSettings::load();

            let options = WindowOptions {
                window_bounds: Some(WindowBounds::centered(None, size(px(1340.), px(800.)), cx)),
                window_min_size: Some(size(px(720.), px(500.))),
                app_id: Some(APP_ID.into()),
                #[cfg(target_os = "linux")]
                window_decorations: Some(WindowDecorations::Client),
                ..TitleBar::window_options()
            };

            gpui_kit::open_window(options, cx, move |window, cx| {
                window.set_window_title("Glacier EQ");
                theme::apply(&settings.theme, window.appearance(), cx);
                cx.new(|cx| app::GlacierApp::new(window, settings, cx))
            })
            .detach_and_log_err(cx);

            cx.activate(true);
        });
}
