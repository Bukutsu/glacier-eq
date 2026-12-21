// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop GPUI spike for Glacier EQ.
//!
//! Scope: desktop GPUI app (Linux/Windows); web and Android are separate apps.

mod app;
mod design;

mod diagnostics;
mod draft;
mod graph;
mod hardware;
#[cfg(test)]
mod headless_tests;
#[cfg(target_os = "linux")]
mod hid_helper;
mod i18n;
// Reads the previous desktop build's webview SQLite localStorage: desktop only.
#[cfg(not(target_family = "wasm"))]
mod legacy_import;
mod online_db;
mod palette;
mod settings;
mod theme;
mod traces_persist;
mod updater;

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

fn main() {
    // Privileged helper mode: same binary, no UI, no diagnostics file log.
    // Intercepted before anything else can write into the user data dir
    // as root.
    #[cfg(target_os = "linux")]
    if std::env::args().nth(1).as_deref() == Some("--hid-helper") {
        crate::hid_helper::run_helper();
    }
    #[cfg(target_family = "wasm")]
    gpui_kit::platform::web_init();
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
            // Browsers expose no system fonts; register one for the web build.
            #[cfg(target_family = "wasm")]
            cx.text_system()
                .add_fonts(vec![std::borrow::Cow::Borrowed(include_bytes!(
                    "../assets/fonts/DejaVuSans.ttf"
                ))])
                .expect("font registration");
            theme::load_theme_registry(cx);
            let settings = settings::load();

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
                theme::apply(&settings.theme, window.appearance(), cx);
                cx.new(|cx| app::GlacierApp::new(window, settings, cx))
            })
            .detach_and_log_err(cx);

            if agent_window == AgentWindow::Normal {
                cx.activate(true);
            }
        });
}
