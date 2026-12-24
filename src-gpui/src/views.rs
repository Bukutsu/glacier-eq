// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Everything on screen. Views own their widgets and read the models; models
//! never know which views exist.

mod actions;
mod add_curve;
mod banks;
mod choose_device;
mod controls;
mod curves_panel;
mod custom_theme;
mod device;
mod diagnostics;
mod eq;
mod filter_response;
mod header;
mod profiles;
mod rename;
mod settings;
mod shell;
mod tuning;
mod window_frame;

pub use actions::bind_keys;
pub use shell::Shell;

use std::borrow::BorrowMut as _;
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::design;
use crate::graph::{GraphColors, GraphScene, GraphTrace};
use crate::models::Models;

pub(super) fn is_compact(width: Pixels) -> bool {
    width < px(850.)
}

/// Below this the inspector goes under the page instead of beside it.
pub(super) fn is_stacked(width: Pixels) -> bool {
    width < px(1000.)
}

/// The panel beside a page, for what is selected or being set up. When
/// stacked it is a card below the page and grows with its content.
pub(super) fn inspector(id: &'static str, stacked: bool) -> impl ParentElement + IntoElement {
    let panel = v_flex().id(id).test_support().bg(design::sidebar());
    if stacked {
        panel
            .w_full()
            .flex_none()
            .overflow_hidden()
            .rounded(px(design::CARD_RADIUS))
    } else {
        panel.w(px(348.)).h_full().min_h(px(0.)).flex_none()
    }
}

/// The column of a page that is read rather than worked on.
pub(super) fn reading_column() -> Div {
    v_flex()
        .w_full()
        .max_w(px(720.))
        .mx_auto()
        .px(px(20.))
        .pt(px(8.))
        .pb(px(32.))
        .gap(px(20.))
}

/// A list row; its actions belong to the group "row".
pub(super) fn selectable_row(current: bool) -> Div {
    h_flex()
        .group("row")
        .w_full()
        .min_w(px(0.))
        .items_center()
        .gap(px(8.))
        .pr(px(6.))
        .rounded(px(design::RADIUS))
        .map(|row| {
            if current {
                row.bg(design::accent())
            } else {
                row.hover(|row| row.bg(design::card()))
            }
        })
}

/// The part of a list row that opens it. The row itself shows the highlight.
pub(super) fn row_button(id: impl Into<ElementId>, cx: &App) -> Button {
    Button::new(id)
        .custom(ButtonCustomVariant::new(cx))
        .flex_1()
        .min_w(px(0.))
        .h(px(40.))
        .px(px(12.))
        .rounded(px(design::RADIUS))
}

/// The buttons of a list row, shown for the current row and the one pointed at.
pub(super) fn row_actions(current: bool) -> Div {
    h_flex()
        .flex_none()
        .items_center()
        .when(!current, |actions| {
            actions
                .opacity(0.)
                .group_hover("row", |style| style.opacity(1.))
        })
}

/// A smaller, passive version of the EQ graph.
pub(super) fn static_graph(
    models: &Models,
    traces: Vec<GraphTrace>,
    label: SharedString,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    cx: &App,
) -> impl IntoElement {
    let editor = models.editor.read(cx);
    let peq = editor.document().peq().clone();
    let curve = editor.curve().to_vec();
    let band_curves = editor.band_curves().to_vec();
    let colors = GraphColors::from_app(cx);
    let canvas = canvas(
        move |paint_bounds, _, _| bounds.set(crate::graph::plot_bounds(paint_bounds)),
        move |paint_bounds, _, window, cx| {
            let scene = GraphScene {
                peq: &peq,
                curve: &curve,
                band_curves: &band_curves,
                traces: &traces,
                active_band: usize::MAX,
                show_handles: false,
                colors,
            };
            crate::graph::paint_graph(paint_bounds, scene, window, cx);
        },
    )
    .size_full();
    div()
        .id("static-graph")
        .role(Role::Group)
        .aria_label(label)
        .w_full()
        .h_full()
        .relative()
        .overflow_hidden()
        .child(canvas)
}

/// Asks for one file. Returns None when the user cancels.
pub(super) fn pick_file<T: 'static>(
    prompt: SharedString,
    cx: &mut Context<T>,
) -> Task<Option<PathBuf>> {
    let options = PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some(prompt),
    };
    let receiver = {
        let app: &mut App = cx.borrow_mut();
        app.prompt_for_paths(options)
    };
    cx.spawn(async move |_, _| match receiver.await {
        Ok(Ok(Some(mut paths))) => paths.drain(..).next(),
        _ => None,
    })
}
