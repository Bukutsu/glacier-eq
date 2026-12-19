// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Headless UI regression tests: run the real GlacierApp in GPUI's test
//! platform (no display, no real window, no focus theft) and assert scroll
//! reachability and overlay placement that previously needed the GUI driver.
//! Enabled by the test-support dev-dependency feature on gpui-kit.

use std::path::PathBuf;

use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
// Explicit imports only: a gpui_kit::* glob would shadow std's #[test].
use gpui_kit::{
    AppContext as _, Bounds, ElementId, Pixels, Point, ScrollDelta, Size, TestAppContext,
    TestDispatcher, VisualTestContext, point, px, size,
};

use crate::app::GlacierApp;
use crate::draft::EditorDraft;
use crate::settings;
use crate::theme;

fn temp_home() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("glacier-eq-headless-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp home");
    // Pin English so accessible labels are locale-independent.
    std::fs::write(
        dir.join("settings.json"),
        "{\"language\":\"en\"}
",
    )
    .expect("write settings");
    dir
}

fn open_app(cx: &mut TestAppContext, size: Size<Pixels>) -> VisualTestContext {
    let settings = settings::AppSettings::load();
    let theme_pref = settings.theme.clone();
    let handle = cx.open_window(size, move |window, cx| {
        theme::apply(&theme_pref, window.appearance(), cx);
        let view = cx.new(|cx| GlacierApp::new(window, settings, cx));
        gpui_kit::base::Root::new(view, window, cx)
    });
    VisualTestContext::from_window(handle.into(), cx)
}

fn draw(vcx: &mut VisualTestContext) {
    vcx.run_until_parked();
    vcx.update(|window, app| {
        window.render_frame(app);
    });
}

fn click_label(vcx: &mut VisualTestContext, label: &str) {
    vcx.update(|window, app| {
        window.render_frame(app);
        let snapshot = window.find_by_label(label);
        let id = snapshot.path().last().expect("element path").clone();
        window.click(id, app);
    });
}

fn label_visible(vcx: &mut VisualTestContext, label: &str) -> bool {
    vcx.update(|window, app| {
        window.render_frame(app);
        window
            .try_find_by_label(label)
            .map(|snapshot| snapshot.visible())
            .unwrap_or(false)
    })
}

fn id_bounds(vcx: &mut VisualTestContext, id: impl Into<ElementId>) -> Bounds<Pixels> {
    vcx.update(|window, app| {
        window.render_frame(app);
        window.find(id).bounds()
    })
}

fn scroll_at_label(vcx: &mut VisualTestContext, label: &str, delta: Point<Pixels>) {
    vcx.update(|window, app| {
        window.render_frame(app);
        let snapshot = window.find_by_label(label);
        let id = snapshot.path().last().expect("element path").clone();
        window.scroll(id, ScrollDelta::Pixels(delta), app);
    });
}

fn legend_above_plot(vcx: &mut VisualTestContext) {
    vcx.update(|window, app| {
        window.render_frame(app);
        let graph = window.find("eq-graph");
        let legend = window.find("graph-legend");
        assert!(
            legend.visible() && legend.bounds().size.height > px(0.),
            "legend should be visible with content, bounds {:?}",
            legend.bounds()
        );
        assert!(
            legend.bounds().bottom() <= graph.bounds().top(),
            "legend (bottom {:?}) should sit above the plot (top {:?}), not inside it",
            legend.bounds().bottom(),
            graph.bounds().top()
        );
    });
}

// Manual equivalent of the gpui test macro (the kit's snapshot macro
// recurses unboundedly in this crate): build a deterministic test context,
// run the scenario, then park/quit like the macro teardown does.
#[test]
fn headless_scroll_and_overlay_layout() {
    let dispatcher = TestDispatcher::new(0);
    let mut cx = TestAppContext::build(
        dispatcher.clone(),
        Some("headless_scroll_and_overlay_layout"),
    );
    headless_inner(&mut cx);
    cx.run_until_parked();
    cx.update(|app| {
        app.background_executor().forbid_parking();
        app.quit();
    });
    cx.run_until_parked();
    drop(cx);
    dispatcher.run_until_parked();
}

fn headless_inner(cx: &mut TestAppContext) {
    let home = temp_home();
    // SAFETY: single harness test; no other test reads GLACIER_EQ_HOME.
    unsafe { std::env::set_var("GLACIER_EQ_HOME", &home) };
    cx.update(gpui_kit::init);
    cx.update(theme::load_theme_registry);

    // Wide layout: Tuning panel must scroll internally at short heights.
    let mut vcx = open_app(cx, size(px(1200.), px(560.)));
    draw(&mut vcx);
    click_label(&mut vcx, "Tuning");
    draw(&mut vcx);
    click_label(&mut vcx, "Advanced settings");
    draw(&mut vcx);
    assert!(
        !label_visible(&mut vcx, "Generate EQ"),
        "Generate EQ should start below the fold with Advanced open"
    );
    scroll_at_label(&mut vcx, "Advanced settings", point(px(0.), px(-900.)));
    draw(&mut vcx);
    assert!(
        label_visible(&mut vcx, "Generate EQ"),
        "Generate EQ should scroll into view (wide)"
    );

    // Graph legend lives in the header strip, never inside the plot.
    // (A builtin target is active by default; only toggle if legend is absent.)
    click_label(&mut vcx, "EQ");
    draw(&mut vcx);
    let legend_present = vcx.update(|window, app| {
        window.render_frame(app);
        window.try_find("graph-legend").is_some()
    });
    if !legend_present {
        click_label(&mut vcx, "Curves");
        draw(&mut vcx);
        click_label(&mut vcx, "Target: ∆ Harman MoA 2025");
        draw(&mut vcx);
        click_label(&mut vcx, "Curves");
        draw(&mut vcx);
    }
    legend_above_plot(&mut vcx);

    // Compact layout: whole Tuning page scrolls instead.
    vcx.simulate_resize(size(px(800.), px(560.)));
    draw(&mut vcx);
    click_label(&mut vcx, "Tuning");
    draw(&mut vcx);
    assert!(
        !label_visible(&mut vcx, "Generate EQ"),
        "Generate EQ should start below the fold (compact)"
    );
    scroll_at_label(&mut vcx, "Curves", point(px(0.), px(-900.)));
    draw(&mut vcx);
    assert!(
        label_visible(&mut vcx, "Generate EQ"),
        "Generate EQ should scroll into view (compact)"
    );

    // Draft popover anchors under its chip at any window size.
    let draft = EditorDraft {
        version: 1,
        name: "Default EQ".to_string(),
        peq: crate::eq::default_peq(),
    };
    std::fs::write(
        home.join("editor-draft.json"),
        serde_json::to_string(&draft).expect("serialize draft"),
    )
    .expect("write draft");
    let mut vcx2 = open_app(&mut vcx, size(px(1400.), px(800.)));
    draw(&mut vcx2);
    let chip = id_bounds(&mut vcx2, "draft-recovery-chip");
    vcx2.update(|window, app| {
        window.render_frame(app);
        window.click("draft-recovery-chip", app);
    });
    draw(&mut vcx2);
    let restore = id_bounds(&mut vcx2, "draft-restore");
    assert!(
        restore.origin.x >= chip.origin.x,
        "draft popover should align with the chip: chip {:?}, restore {:?}",
        chip,
        restore
    );
    assert!(
        restore.origin.y >= chip.bottom(),
        "draft popover should open below the chip: chip {:?}, restore {:?}",
        chip,
        restore
    );
    vcx2.update(|window, app| {
        window.render_frame(app);
        window.click("draft-restore", app);
    });
    draw(&mut vcx2);
    let chip_gone = vcx2.update(|window, app| {
        window.render_frame(app);
        window.try_find("draft-recovery-chip").is_none()
    });
    assert!(chip_gone, "chip should clear after Restore");
}
