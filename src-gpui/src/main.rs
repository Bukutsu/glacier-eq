// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop GPUI spike for Glacier EQ.
//!
//! Scope: desktop GPUI app (Linux/Windows); web and Android are separate apps.

mod custom_theme;
mod design;

mod diagnostics;
mod draft;
mod graph;
mod i18n;
// Reads the previous desktop build's webview SQLite localStorage: desktop only.
#[cfg(test)]
mod headless_tests;
#[cfg(not(target_family = "wasm"))]
mod legacy_import;
mod models;
mod online_db;
mod palette;
mod settings;
mod theme;
mod traces_persist;
mod ui;
mod updater;
mod views;

use gpui_kit::component::TitleBar;
use gpui_kit::*;

const APP_ID: &str = "com.bukutsu.glaciereq";

/// How the app window behaves in agent-driven runs.
///
/// Set `GLACIER_AGENT_WINDOW` to `hidden` (never shown), `inactive` (shown
/// without taking focus) or `normal`. Driver runs default to `inactive` so an
/// agent never steals the user's focus. See `src-gpui/scripts/agent-drive.sh --help`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum AgentWindow {
    Normal,
    Inactive,
    Hidden,
}

fn agent_window() -> AgentWindow {
    match std::env::var("GLACIER_AGENT_WINDOW").as_deref() {
        Ok("hidden") => AgentWindow::Hidden,
        Ok("inactive") => AgentWindow::Inactive,
        Ok("normal") => AgentWindow::Normal,
        _ if std::env::var_os("GPUI_KIT_DRIVER").is_some() => AgentWindow::Inactive,
        _ => AgentWindow::Normal,
    }
}

/// On AMD-only machines, stop the Vulkan loader from mapping every installed
/// driver. Any other GPU (or an explicit user choice) leaves it alone.
#[cfg(target_os = "linux")]
fn prefer_only_vulkan_driver() {
    const RADEON: &str = "/usr/share/vulkan/icd.d/radeon_icd.x86_64.json";
    const AMD: &str = "0x1002";
    let user_choice = ["VK_ICD_FILENAMES", "VK_DRIVER_FILES"]
        .iter()
        .any(|name| std::env::var_os(name).is_some());
    if user_choice || !std::path::Path::new(RADEON).exists() {
        return;
    }
    let vendors: Vec<String> = std::fs::read_dir("/sys/class/drm")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| std::fs::read_to_string(entry.path().join("device/vendor")).ok())
        .collect();
    if !vendors.is_empty() && vendors.iter().all(|vendor| vendor.trim() == AMD) {
        // SAFETY: called at process start, before any threads exist.
        unsafe { std::env::set_var("VK_ICD_FILENAMES", RADEON) };
    }
}

fn main() {
    // Privileged helper mode: same binary, no UI, no diagnostics file log.
    // Intercepted before anything else can write into the user data dir
    // as root.
    #[cfg(target_os = "linux")]
    if std::env::args().nth(1).as_deref() == Some("--hid-helper") {
        glacier_platform::hid_elevated::run_helper();
    }
    #[cfg(target_family = "wasm")]
    gpui_kit::platform::web_init();
    diagnostics::install_panic_hook();
    diagnostics::install_core_logger();
    diagnostics::enable_file_log();
    #[cfg(target_os = "linux")]
    prefer_only_vulkan_driver();
    let application = {
        #[cfg(target_family = "wasm")]
        {
            gpui_kit::platform::application_with_web_backend(
                gpui_kit::platform::WebBackendPreference::WebGl,
            )
        }
        #[cfg(not(target_family = "wasm"))]
        {
            gpui_kit::application()
        }
    };
    application
        .with_assets({
            #[cfg(target_family = "wasm")]
            {
                // Icons are fetched from {origin}{base}/assets/icons/...; the
                // base is the directory the page is served from, so the
                // Pages subpath (/glacier-eq/) resolves correctly too.
                let endpoint = web_sys::window().map_or_else(String::new, |window| {
                    let origin = window.location().origin().unwrap_or_default();
                    let pathname = window.location().pathname().unwrap_or_default();
                    let base = match pathname.rfind('/') {
                        Some(idx) => &pathname[..idx],
                        None => "",
                    };
                    format!("{origin}{base}")
                });
                gpui_kit::assets::AllAssets::new(endpoint)
            }
            #[cfg(not(target_family = "wasm"))]
            {
                gpui_kit::assets::AllAssets
            }
        })
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(|cx| {
            gpui_kit::init(cx);
            views::bind_keys(cx);
            // Browsers expose no system fonts; register one for the web build.
            #[cfg(target_family = "wasm")]
            cx.text_system()
                .add_fonts(vec![std::borrow::Cow::Borrowed(include_bytes!(
                    "../assets/fonts/DejaVuSans.ttf"
                ))])
                .expect("font registration");
            theme::load_theme_registry(cx);
            #[allow(unused_mut)]
            let mut settings = settings::load();
            #[cfg(not(target_family = "wasm"))]
            legacy_import::migrate(&mut settings);

            let agent_window = agent_window();
            let mut options = WindowOptions {
                window_bounds: Some(WindowBounds::centered(None, size(px(1340.), px(800.)), cx)),
                window_min_size: Some(size(px(720.), px(500.))),
                app_id: Some(APP_ID.into()),
                #[cfg(target_os = "linux")]
                window_decorations: Some(WindowDecorations::Client),
                ..TitleBar::window_options()
            };
            if agent_window != AgentWindow::Normal {
                options.focus = false;
            }
            if agent_window == AgentWindow::Hidden {
                options.show = false;
            }

            gpui_kit::open_window(options, cx, move |window, cx| {
                window.set_window_title("Glacier EQ");
                let custom = custom_theme::read_from_settings(&settings);
                theme::apply_with_custom(
                    &settings.theme,
                    custom.as_ref(),
                    window.appearance(),
                    cx,
                );
                cx.new(|cx| views::Shell::new(window, settings, cx))
            })
            .detach_and_log_err(cx);

            if agent_window == AgentWindow::Normal {
                cx.activate(true);
            }
        });
}
