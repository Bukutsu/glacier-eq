// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop GPUI spike for Glacier EQ.
//!
//! Scope: desktop-only GPUI port (Linux/Windows); web and Android stay on Tauri.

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
mod legacy_import;
mod online_db;
mod settings;
mod sim_device;
mod textfile;
mod theme;
mod themes;
mod traces_persist;
mod updater;

use gpui_kit::component::TitleBar;
use gpui_kit::*;

const APP_ID: &str = "com.bukutsu.glaciereq";

fn main() {
    diagnostics::install_panic_hook();
    diagnostics::install_core_logger();
    diagnostics::enable_file_log();
    // Avoid loading every Vulkan ICD (incl. the software stack) when an
    // AMD GPU is present; the loader otherwise maps several driver libs.
    #[cfg(target_os = "linux")]
    if std::env::var_os("VK_ICD_FILENAMES").is_none()
        && std::path::Path::new("/usr/share/vulkan/icd.d/radeon_icd.x86_64.json").exists()
        && std::fs::read_dir("/sys/class/drm")
            .map(|entries| {
                entries.flatten().any(|entry| {
                    std::fs::read_to_string(entry.path().join("device/vendor"))
                        .is_ok_and(|vendor| vendor.trim() == "0x1002")
                })
            })
            .unwrap_or(false)
    {
        // SAFETY: process start, before any threads exist.
        unsafe {
            std::env::set_var(
                "VK_ICD_FILENAMES",
                "/usr/share/vulkan/icd.d/radeon_icd.x86_64.json",
            );
        }
    }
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
