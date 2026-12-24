// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Headless UI regression tests: run the real Shell in GPUI's test
//! platform (no display, no real window, no focus theft) and assert scroll
//! reachability and overlay placement that previously needed the GUI driver.
//! Enabled by the test-support dev-dependency feature on gpui-kit.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
// Explicit imports only: a gpui_kit::* glob would shadow std's #[test].
use gpui_kit::{
    AppContext as _, Bounds, ElementId, Entity, Pixels, Point, ScrollDelta, Size, TestAppContext,
    TestDispatcher, VisualTestContext, point, px, size,
};

use glacier_core::device::Progress;

use crate::draft::EditorDraft;
use crate::settings;
use crate::theme;
use crate::views::Shell;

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

fn open_app(cx: &mut TestAppContext, size: Size<Pixels>) -> (VisualTestContext, Entity<Shell>) {
    let settings = settings::load();
    let theme_pref = settings.theme.clone();
    let captured: Rc<Cell<Option<Entity<Shell>>>> = Rc::new(Cell::new(None));
    let captured2 = captured.clone();
    let handle = cx.open_window(size, move |window, cx| {
        theme::apply(&theme_pref, window.appearance(), cx);
        let view = cx.new(|cx| Shell::new(window, settings, cx));
        captured2.set(Some(view.clone()));
        gpui_kit::base::Root::new(view, window, cx)
    });
    let entity = captured.take().expect("window build ran");
    (VisualTestContext::from_window(handle.into(), cx), entity)
}

fn assert_plot_painted(vcx: &mut VisualTestContext, entity: &Entity<Shell>, context: &str) {
    let plot = vcx.update(|_, app| {
        app.read_entity(entity, |shell, cx| {
            if context.contains("tuning") {
                shell.tuning_graph_bounds(cx)
            } else if context.contains("profile") {
                shell.profiles_graph_bounds(cx)
            } else {
                shell.eq_graph_bounds(cx)
            }
        })
    });
    assert!(
        plot.size.width > px(2.) && plot.size.height > px(2.),
        "{context}: graph canvas should paint with positive bounds, got {plot:?}"
    );
}

fn draw(vcx: &mut VisualTestContext) {
    vcx.run_until_parked();
    vcx.update(|window, app| {
        window.render_frame(app);
    });
}

/// The persisted preamp mode from the temp-home settings file
/// (show_preamp: false/absent = Auto, true = Manual).
fn persisted_show_preamp() -> bool {
    let Ok(path) = settings::settings_path() else {
        return false;
    };
    let Ok(raw) = std::fs::read_to_string(path) else {
        return false;
    };
    serde_json::from_str::<serde_json::Value>(&raw)
        .ok()
        .and_then(|value| value.get("show_preamp").and_then(|v| v.as_bool()))
        .unwrap_or(false)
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

fn label_bounds(vcx: &mut VisualTestContext, label: &str) -> Bounds<Pixels> {
    vcx.update(|window, app| {
        window.render_frame(app);
        window.find_by_label(label).bounds()
    })
}

fn id_bounds(vcx: &mut VisualTestContext, id: impl Into<ElementId>) -> Bounds<Pixels> {
    vcx.update(|window, app| {
        window.render_frame(app);
        window.find(id).bounds()
    })
}

fn scroll_at_id(vcx: &mut VisualTestContext, id: impl Into<ElementId>, delta: Point<Pixels>) {
    vcx.update(|window, app| {
        window.render_frame(app);
        window.scroll(id.into(), ScrollDelta::Pixels(delta), app);
    });
}

fn scroll_at_label(vcx: &mut VisualTestContext, label: &str, delta: Point<Pixels>) {
    vcx.update(|window, app| {
        window.render_frame(app);
        let snapshot = window.find_by_label(label);
        let id = snapshot.path().last().expect("element path").clone();
        window.scroll(id, ScrollDelta::Pixels(delta), app);
    });
}

fn overflow_violations(vcx: &mut VisualTestContext, width: f32) -> Vec<String> {
    vcx.update(|window, app| {
        window.render_frame(app);
        let snaps = gpui_kit::base::test_support::snapshots(window);
        // Band-picker scroll content legitimately extends past the
        // scrollport: skip the chips and their scroll ancestors.
        let chip_path: Vec<_> = snaps
            .iter()
            .find(|e| format!("{:?}", e.path()).contains("band-chip"))
            .map(|e| e.path().to_vec())
            .unwrap_or_default();
        snaps
            .into_iter()
            .filter(|e| {
                let b = e.bounds();
                b.size.width > px(0.)
                    && (b.right() > px(width) + px(2.) || b.origin.x < px(-2.))
                    && !format!("{:?}", e.path()).contains("band-chip")
                    && !chip_path.starts_with(e.path())
            })
            .map(|e| format!("{:?} label={:?}", e.bounds(), e.label()))
            .collect::<Vec<_>>()
    })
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
    {
        // Seed a profile with all bands enabled for the band-picker phase.
        let store = glacier_platform::profiles::store().expect("profile store");
        let mut peq = glacier_core::eq::graph::default_peq();
        for filter in &mut peq.filters {
            filter.enabled = true;
        }
        store.save("Scroll Test", &peq).expect("seed profile");
        // Seed persisted trace library (measurement + custom target +
        // active selection with one bogus id that must be filtered out).
        std::fs::write(
            home.join("traces.json"),
            "{\"measurements\":[{\"id\":\"seeded-m1\",\"name\":\"Seed Mic\",\"visible\":true,\"points\":[{\"freq\":20,\"db\":0},{\"freq\":1000,\"db\":1},{\"freq\":20000,\"db\":0}]}],\"userTargets\":[{\"id\":\"custom-target:seed\",\"name\":\"Seed Target\",\"points\":[{\"freq\":20,\"db\":0},{\"freq\":1000,\"db\":2},{\"freq\":20000,\"db\":0}]}],\"activeTargetIds\":[\"custom-target:seed\",\"builtin-target:∆-harman-moa-2025\",\"bogus-id\"]}",
        )
        .expect("seed traces");
    }

    // Wide layout: Tuning panel must scroll internally at short heights.
    let (mut vcx, entity) = open_app(cx, size(px(1200.), px(560.)));
    draw(&mut vcx);
    click_label(&mut vcx, "Tuning");
    draw(&mut vcx);
    click_label(&mut vcx, "Advanced settings");
    draw(&mut vcx);
    assert!(
        label_visible(&mut vcx, "Generate EQ"),
        "Generate EQ should stay in view while the options scroll (wide)"
    );
    assert!(
        !label_visible(&mut vcx, "Sample rate"),
        "the last option should start below the fold with Advanced open"
    );
    scroll_at_label(&mut vcx, "Advanced settings", point(px(0.), px(-900.)));
    draw(&mut vcx);
    assert!(
        label_visible(&mut vcx, "Sample rate"),
        "the last option should scroll into view (wide)"
    );
    assert_plot_painted(&mut vcx, &entity, "wide tuning graph");

    // Graph legend lives in the header strip, never inside the plot.
    // (A builtin target is active by default; only toggle if legend is absent.)
    click_label(&mut vcx, "EQ");
    draw(&mut vcx);
    let legend_present = vcx.update(|window, app| {
        window.render_frame(app);
        window.try_find("graph-legend").is_some()
    });
    click_label(&mut vcx, "Curves");
    draw(&mut vcx);
    // Popover overlaps the graph region (it is painted after the graph
    // area in the card's child order, so it renders on top of the canvas).
    let popover_overlaps_graph = vcx.update(|window, app| {
        window.render_frame(app);
        let graph = window.find("eq-graph").bounds();
        let popup = window.find("curves-popup").bounds();
        popup.origin.y < graph.bottom()
            && popup.bottom() > graph.top()
            && popup.origin.x < graph.right()
            && popup.right() > graph.origin.x
    });
    assert!(
        popover_overlaps_graph,
        "curves popover should overlap the graph area"
    );
    if !legend_present {
        click_label(&mut vcx, "Target: ∆ Harman MoA 2025");
        draw(&mut vcx);
    }
    click_label(&mut vcx, "Curves");
    draw(&mut vcx);
    legend_above_plot(&mut vcx);
    assert_plot_painted(&mut vcx, &entity, "eq graph");

    // Header toolbar stays pinned to the window buttons at the far right.
    let connect_right = vcx.update(|window, app| {
        window.render_frame(app);
        window
            .try_find("connect-dac")
            .map(|snapshot| snapshot.bounds())
    });
    if let Some(bounds) = connect_right {
        assert!(
            bounds.right() > px(1070.) && id_bounds(&mut vcx, "window-close").right() > px(1180.),
            "toolbar should sit at the far right, got {bounds:?}"
        );
    }

    // With an operation in progress the 2px progress bar overlays the
    // header bottom without displacing the toolbar.
    vcx.update(|window, app| {
        app.update_entity(&entity, |shell, cx| {
            shell.models().dac.update(cx, |dac, _| {
                dac.set_progress_for_test(Some(Progress::WritingBand {
                    index: 0,
                    total: 10,
                }));
            });
        });
        window.refresh();
    });
    draw(&mut vcx);
    let (progress_bounds, busy_connect_right) = vcx.update(|window, app| {
        window.render_frame(app);
        let progress = window.try_find("header-progress").map(|s| s.bounds());
        let connect = window.try_find("connect-dac").map(|s| s.bounds());
        app.update_entity(&entity, |shell, cx| {
            shell
                .models()
                .dac
                .update(cx, |dac, _| dac.clear_progress_for_test());
        });
        (progress, connect)
    });
    let progress_bounds = progress_bounds.expect("progress bar should render while busy");
    assert!(
        progress_bounds.size.width > px(900.) && progress_bounds.size.height <= px(2.),
        "progress bar should span the header bottom, got {progress_bounds:?}"
    );
    if let Some(bounds) = busy_connect_right {
        assert!(
            bounds.right() > px(1070.),
            "progress bar must not displace the toolbar, got {bounds:?}"
        );
    }

    // Preamp starts in Auto with the segment joined to the stepper;
    // pressing Auto again switches to Manual at the current value, and
    // pressing it once more returns to Auto (show_preamp semantics kept).
    let auto_state = vcx.update(|window, app| {
        window.render_frame(app);
        (
            window.try_find("preamp-auto").is_some(),
            persisted_show_preamp(),
        )
    });
    assert!(auto_state.0, "preamp Auto segment should render");
    assert!(
        !auto_state.1,
        "preamp should start in Auto (show_preamp=false)"
    );
    click_label(&mut vcx, "Auto preamp");
    draw(&mut vcx);
    let manual = vcx.update(|window, app| {
        window.render_frame(app);
        persisted_show_preamp()
    });
    assert!(manual, "pressing Auto in Auto mode should switch to Manual");
    click_label(&mut vcx, "Auto preamp");
    draw(&mut vcx);
    let back_to_auto = vcx.update(|window, app| {
        window.render_frame(app);
        persisted_show_preamp()
    });
    assert!(
        !back_to_auto,
        "pressing Auto in Manual should return to Auto"
    );

    // Persisted traces load at startup; toggling visibility writes back.
    click_label(&mut vcx, "Curves");
    draw(&mut vcx);
    let seeded_present = vcx.update(|window, app| {
        window.render_frame(app);
        window.try_find_by_label("Target: Seed Target").is_some()
            && window.try_find_by_label("Measurement: Seed Mic").is_some()
    });
    assert!(
        seeded_present,
        "seeded measurement/target should load from traces.json"
    );
    // Deleting the selected custom target adopts the surviving active
    // builtin and persists the reconciled state. The popover is taller
    // than the 560px test window, so give it room first.
    vcx.simulate_resize(size(px(1200.), px(800.)));
    draw(&mut vcx);
    vcx.update(|_, app| {
        app.update_entity(&entity, |shell, cx| shell.scroll_curves_popup(true, cx));
    });
    draw(&mut vcx);
    click_label(&mut vcx, "Delete Seed Target");
    draw(&mut vcx);
    let raw_after_delete =
        std::fs::read_to_string(home.join("traces.json")).expect("read traces after delete");
    assert!(
        !raw_after_delete.contains("Seed Target")
            && raw_after_delete.contains("builtin-target:∆-harman-moa-2025"),
        "custom target removal should persist adopted fallback: {raw_after_delete}"
    );
    vcx.update(|_, app| {
        app.update_entity(&entity, |shell, cx| shell.scroll_curves_popup(false, cx));
    });
    draw(&mut vcx);
    click_label(&mut vcx, "Measurement: Seed Mic");
    draw(&mut vcx);
    let raw = std::fs::read_to_string(home.join("traces.json")).expect("read traces");
    assert!(
        raw.contains("\"visible\":false"),
        "toggling measurement visibility should persist: {raw}"
    );
    click_label(&mut vcx, "Curves");
    draw(&mut vcx);
    vcx.simulate_resize(size(px(1200.), px(560.)));
    draw(&mut vcx);

    // Profile preview canvas also needs a definite parent height.
    click_label(&mut vcx, "Profiles");
    draw(&mut vcx);
    assert_plot_painted(&mut vcx, &entity, "profile preview graph");
    // Load the seeded all-enabled profile so band chips exist.
    vcx.update(|window, app| {
        window.render_frame(app);
        window.click(("profile-load", 1usize), app);
    });
    draw(&mut vcx);
    // At 860px the inspector must go below the library, not squeeze it.
    vcx.simulate_resize(size(px(860.), px(800.)));
    draw(&mut vcx);
    let last_row = id_bounds(&mut vcx, ("profile-load", 1usize));
    let inspector = id_bounds(&mut vcx, "profiles-inspector");
    assert!(
        inspector.top() >= last_row.bottom(),
        "profiles should stack at 860px: row {last_row:?}, inspector {inspector:?}"
    );
    vcx.simulate_resize(size(px(1400.), px(800.)));
    draw(&mut vcx);
    click_label(&mut vcx, "EQ");
    draw(&mut vcx);

    // Band picker scrolls horizontally when chips overflow the card
    // (only in the browser: desktop windows are wide enough for ten).
    vcx.simulate_resize(size(px(420.), px(800.)));
    draw(&mut vcx);
    let chip9_before = id_bounds(&mut vcx, ("band-chip", 9usize));
    scroll_at_id(&mut vcx, ("band-chip", 0usize), point(px(-300.), px(0.)));
    draw(&mut vcx);
    let chip9_after = id_bounds(&mut vcx, ("band-chip", 9usize));
    assert!(
        chip9_after.origin.x < chip9_before.origin.x - px(100.),
        "band chips should scroll left: before {chip9_before:?} after {chip9_after:?}"
    );
    assert!(
        chip9_after.right() <= px(420.),
        "last band chip should scroll into the window: chip {chip9_after:?}"
    );
    vcx.simulate_resize(size(px(1400.), px(800.)));
    draw(&mut vcx);

    // Compact layout: whole Tuning page scrolls instead.
    vcx.simulate_resize(size(px(800.), px(560.)));
    draw(&mut vcx);
    click_label(&mut vcx, "Tuning");
    draw(&mut vcx);
    // Tuning legend must not overlap the Curves toolbar button.
    let legend_right = id_bounds(&mut vcx, "tuning-legend").right();
    let curves_left = label_bounds(&mut vcx, "Curves").origin.x;
    assert!(
        legend_right <= curves_left + px(2.),
        "tuning legend (right {legend_right:?}) should not overlap Curves button (left {curves_left:?})"
    );
    // Tuning graph toolbar Curves button opens the shared curves popover.
    click_label(&mut vcx, "Curves");
    draw(&mut vcx);
    let tuning_popover_open = vcx.update(|window, app| {
        window.render_frame(app);
        window
            .try_find_by_label("Target: ∆ Harman MoA 2025")
            .is_some()
    });
    assert!(
        tuning_popover_open,
        "tuning Curves button should open the popover"
    );
    click_label(&mut vcx, "Curves");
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
    assert_plot_painted(&mut vcx, &entity, "compact tuning graph");

    // Draft popover anchors under its chip at any window size.
    let draft = EditorDraft {
        version: 1,
        name: "Default EQ".to_string(),
        peq: glacier_core::eq::graph::default_peq(),
    };
    std::fs::write(
        home.join("editor-draft.json"),
        serde_json::to_string(&draft).expect("serialize draft"),
    )
    .expect("write draft");
    // Seed the online cache before creating the second window: the app
    // checks for a downloaded database at startup.
    let seed = "{\"meta\":{\"frequencies\":[20,100,1000,10000,20000]},\"curves\":{\"Test Owner::Test Brand Test Model\":{\"d\":[0,0,0,0,0]}}}";
    crate::online_db::OnlineDatabase::from_reader(std::io::Cursor::new(seed.as_bytes()))
        .expect("seed cache parses");
    std::fs::write(home.join("online-curves.json"), seed).expect("seed online cache");
    let (mut vcx2, _entity2) = open_app(&mut vcx, size(px(1400.), px(800.)));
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

    // Owner dropdown in the trace modal: enabled once a database is cached,
    // and clicking it lists owners (regression: it was disabled until a
    // search had produced result owners).
    let opener_focus = vcx2.update(|window, app| window.focused(app));
    click_label(&mut vcx2, "Add measurement or target");
    for _ in 0..6 {
        draw(&mut vcx2);
    }
    // The select only renders with a loaded database; clicking it must
    // open the owner list (a disabled select would swallow the click).
    click_label(&mut vcx2, "Measurement owner");
    draw(&mut vcx2);
    let owner_listed = vcx2.update(|window, app| {
        window.render_frame(app);
        window.try_find_by_label("Test Owner").is_some()
    });
    assert!(owner_listed, "owner dropdown should list cached owners");

    // Clear-cache flow: confirm dialog removes the cache file and hides
    // the database-backed UI (owner select gone afterwards). Close the
    // owner dropdown first: its outside-click backdrop would swallow
    // the next click.
    click_label(&mut vcx2, "Measurement owner");
    draw(&mut vcx2);
    scroll_at_label(&mut vcx2, "Measurement owner", point(px(0.), px(-900.)));
    draw(&mut vcx2);
    vcx2.update(|window, app| {
        window.render_frame(app);
        window.click("trace-cache-toggle", app);
    });
    draw(&mut vcx2);
    scroll_at_label(&mut vcx2, "Measurement owner", point(px(0.), px(-900.)));
    draw(&mut vcx2);
    click_label(&mut vcx2, "Clear cache");
    draw(&mut vcx2);
    vcx2.update(|window, app| {
        window.render_frame(app);
        window.click("confirm-action", app);
    });
    draw(&mut vcx2);
    draw(&mut vcx2);
    assert!(
        !home.join("online-curves.json").exists(),
        "clear cache should remove the cache file"
    );
    let owner_gone = vcx2.update(|window, app| {
        window.render_frame(app);
        window.try_find_by_label("Measurement owner").is_none()
    });
    assert!(
        owner_gone,
        "owner select should disappear after clearing the cache"
    );

    // Device chooser intro wraps inside the modal (needs 2+ devices to
    // open the chooser; skipped silently when it auto-connects instead).
    vcx2.update(|window, app| {
        window.render_frame(app);
        window.within("dialog").click("close", app);
    });
    draw(&mut vcx2);
    // Focus must return outside the closed modal after close: the
    // opener when it had focus (keyboard path), else the root fallback.
    // (Test clicks do not focus buttons, so the root fallback applies
    // here; opener capture itself is covered by code inspection.)
    let restored = vcx2.update(|window, app| {
        window.render_frame(app);
        let focused = window.focused(app);
        match &opener_focus {
            Some(opener) => focused.as_ref() == Some(opener),
            None => app.read_entity(&_entity2, |app, cx| {
                window.focused(cx).as_ref() == Some(app.root_focus())
            }),
        }
    });
    assert!(
        restored,
        "closing a modal should restore focus to its opener"
    );
    click_label(&mut vcx2, "Device");
    draw(&mut vcx2);
    click_label(&mut vcx2, "Connect DAC");
    draw(&mut vcx2);
    draw(&mut vcx2);
    let intro_height = vcx2.update(|window, app| {
        window.render_frame(app);
        window
            .try_find("device-chooser-intro")
            .map(|snapshot| snapshot.bounds().size.height)
    });
    if let Some(height) = intro_height {
        assert!(
            height >= px(36.),
            "chooser intro should wrap to at least two lines, height {height:?}"
        );
    }

    // Whole-app horizontal overflow sweep: no observed element may extend
    // past the window's left/right edges at any supported width.
    // (Band-picker chips intentionally overflow their scrollport.)
    for step in 0..=12 {
        let width = 720. + step as f32 * 60.;
        vcx.simulate_resize(size(px(width), px(800.)));
        for tab in ["EQ", "Tuning", "Profiles", "Device", "Settings"] {
            click_label(&mut vcx, tab);
            draw(&mut vcx);
            draw(&mut vcx);
            let violations = overflow_violations(&mut vcx, width);
            assert!(
                violations.is_empty(),
                "horizontal overflow at {width}px on {tab} tab:\n{}",
                violations.join("\n")
            );
        }
    }

    // Modal overflow at the narrowest width.
    vcx.simulate_resize(size(px(720.), px(800.)));
    draw(&mut vcx);
    click_label(&mut vcx, "Settings");
    draw(&mut vcx);
    for section in ["Appearance", "About"] {
        click_label(&mut vcx, section);
        draw(&mut vcx);
        let violations = overflow_violations(&mut vcx, 720.);
        assert!(
            violations.is_empty(),
            "horizontal overflow in settings {section} section at 720px:\n{}",
            violations.join("\n")
        );
    }
    click_label(&mut vcx, "Diagnostics");
    draw(&mut vcx);
    let violations = overflow_violations(&mut vcx, 720.);
    assert!(
        violations.is_empty(),
        "horizontal overflow in settings diagnostics at 720px:\n{}",
        violations.join("\n")
    );
    vcx.update(|window, app| {
        window.render_frame(app);
        window.click("view-diagnostics-logs", app);
    });
    draw(&mut vcx);
    draw(&mut vcx);
    let violations = overflow_violations(&mut vcx, 720.);
    assert!(
        violations.is_empty(),
        "horizontal overflow in diagnostics modal at 720px:\n{}",
        violations.join("\n")
    );
    vcx.update(|window, app| {
        window.render_frame(app);
        window.within("dialog").click("close", app);
    });
    draw(&mut vcx);
    click_label(&mut vcx, "EQ");
    draw(&mut vcx);
    click_label(&mut vcx, "Add measurement or target");
    draw(&mut vcx);
    draw(&mut vcx);
    let violations = overflow_violations(&mut vcx, 720.);
    assert!(
        violations.is_empty(),
        "horizontal overflow in trace modal at 720px:\n{}",
        violations.join("\n")
    );
    vcx.update(|window, app| {
        window.render_frame(app);
        window.within("dialog").click("close", app);
    });
    draw(&mut vcx);
    click_label(&mut vcx, "Device");
    draw(&mut vcx);
    click_label(&mut vcx, "Connect DAC");
    draw(&mut vcx);
    draw(&mut vcx);
    let chooser_open = vcx.update(|window, app| {
        window.render_frame(app);
        window.try_find("device-chooser-intro").is_some()
    });
    if chooser_open {
        let violations = overflow_violations(&mut vcx, 720.);
        assert!(
            violations.is_empty(),
            "horizontal overflow in device chooser at 720px:\n{}",
            violations.join("\n")
        );
    }
}
