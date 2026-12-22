// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Which curves the graphs draw: the legend, the traces, and the popover that
//! turns them on and off.

use glacier_app::traces::{TraceData, measurement_db_at};
use gpui_kit::assets::IconName as AssetIcon;
use gpui_kit::base::Selectable as _;
use gpui_kit::component::{
    Icon, Sizable as _, StyledExt as _,
    button::{Button, ButtonVariants},
    h_flex,
    input::{Input, InputEvent, InputState},
    scroll::ScrollableElement as _,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::add_curve::{AddCurve, Purpose};
use crate::design::{self, TYPE_CAPTION, TYPE_LABEL, TYPE_SMALL};
use crate::graph::GraphTrace;
use crate::i18n::{t, tr};
use crate::models::{CurveKind, Models};

/// Measurements keep the color of their place in the library, wherever they
/// are listed.
fn measurement_color(index: usize) -> Hsla {
    let palette = design::plot_colors();
    palette[index % palette.len()]
}

/// The shown measurements with their colors.
fn shown_measurements<'a>(
    models: &Models,
    cx: &'a App,
) -> impl Iterator<Item = (Hsla, &'a TraceData)> {
    let curves = models.curves.read(cx);
    curves
        .list(CurveKind::Measurement)
        .iter()
        .enumerate()
        .filter(|(_, curve)| curves.is_shown(&curve.id))
        .map(|(index, curve)| (measurement_color(index), curve))
}

/// Everything drawn behind the EQ: targets, and each measurement both raw and
/// with the EQ applied.
pub fn graph_traces(models: &Models, cx: &App) -> Vec<GraphTrace> {
    let targets = models.curves.read(cx).shown(CurveKind::Target);
    let mut traces: Vec<GraphTrace> = targets
        .map(|target| GraphTrace {
            points: target.points.clone(),
            color: design::muted(),
            width: 1.8,
            dashed: true,
        })
        .collect();
    let eq = models.editor.read(cx).curve();
    for (color, measurement) in shown_measurements(models, cx) {
        traces.push(GraphTrace {
            points: measurement.points.clone(),
            color: color.opacity(0.44),
            width: 1.2,
            dashed: false,
        });
        // Evaluated on the EQ's grid, so that a narrow band between two
        // measured points is not lost.
        let applied =
            |&(freq, db): &(f32, f32)| (freq, measurement_db_at(&measurement.points, freq) + db);
        traces.push(GraphTrace {
            points: eq.iter().map(applied).collect(),
            color,
            width: 3.0,
            dashed: false,
        });
    }
    traces
}

pub fn swatch(color: Hsla, dashed: bool) -> impl IntoElement {
    let dash = |width: f32| div().h(px(2.)).w(px(width)).bg(color);
    let line = h_flex().w(px(24.)).h(px(8.)).items_center();
    if dashed {
        line.gap(px(4.)).children((0..3).map(|_| dash(4.)))
    } else {
        line.child(dash(24.))
    }
}

/// Names the curves in the graph; empty when only the EQ is drawn.
pub fn legend(models: &Models, id: &'static str, cx: &App) -> AnyElement {
    let item = |color: Hsla, dashed: bool, label: SharedString, text: Hsla| {
        h_flex()
            .items_center()
            .gap(px(8.))
            .min_w(px(0.))
            .min_h(px(20.))
            .child(swatch(color, dashed))
            .child(
                div()
                    .min_w(px(0.))
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(TYPE_CAPTION))
                    .line_height(relative(1.3))
                    .text_color(text)
                    .child(label),
            )
    };
    let mut items: Vec<Div> = models
        .curves
        .read(cx)
        .shown(CurveKind::Target)
        .map(|target| {
            item(
                design::muted(),
                true,
                target.name.clone().into(),
                design::text(),
            )
        })
        .collect();
    let mut measured = false;
    for (color, measurement) in shown_measurements(models, cx) {
        measured = true;
        let name = [("name", measurement.name.as_str())];
        items.push(item(
            color,
            false,
            tr("editor:graph.eqApplied", &name),
            design::text(),
        ));
        items.push(item(
            color.opacity(0.6),
            false,
            tr("editor:graph.raw", &name),
            design::muted(),
        ));
    }
    if items.is_empty() {
        return div().into_any_element();
    }
    if !measured {
        items.push(item(
            design::plot_curve(),
            false,
            t("editor:graph.eqCurve"),
            design::text(),
        ));
    }
    h_flex()
        .id(id)
        .test_support()
        .flex_1()
        .min_w(px(0.))
        .flex_wrap()
        .items_center()
        .gap(px(6.))
        .gap_x(px(12.))
        .children(items)
        .into_any_element()
}

/// The Curves and Add buttons, and the popover they open.
pub struct CurvesPanel {
    models: Models,
    open: bool,
    search: Entity<InputState>,
    popup_scroll: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl CurvesPanel {
    pub fn new(models: Models, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t("editor:curves.searchPlaceholder"))
        });
        Self {
            _subscriptions: vec![
                cx.observe(&models.curves, |_, _, cx| cx.notify()),
                cx.observe_in(&models.settings, window, |this, _, window, cx| {
                    this.search.update(cx, |input, cx| {
                        input.set_placeholder(t("editor:curves.searchPlaceholder"), window, cx);
                    });
                    cx.notify();
                }),
                cx.subscribe(&search, |this, _, event, cx| match event {
                    InputEvent::Change => cx.notify(),
                    InputEvent::PressEnter { .. } => this.toggle_first_match(cx),
                    _ => {}
                }),
            ],
            models,
            open: false,
            search,
            popup_scroll: ScrollHandle::new(),
        }
    }

    #[cfg(test)]
    pub(crate) fn scroll_popup_to_bottom(&self) {
        self.popup_scroll.scroll_to_bottom();
    }

    #[cfg(test)]
    pub(crate) fn scroll_popup_to_top(&self) {
        self.popup_scroll.set_offset(point(px(0.), px(0.)));
    }

    fn set_open(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.open = open;
        self.search.update(cx, |input, cx| {
            if open {
                input.focus(window, cx);
            } else {
                input.set_value("", window, cx);
            }
        });
        cx.notify();
    }

    /// Curves of one kind that match the search, with their library index.
    fn matches<'a>(&self, kind: CurveKind, cx: &'a App) -> Vec<(usize, &'a TraceData)> {
        let query = self.search.read(cx).value().trim().to_lowercase();
        self.models
            .curves
            .read(cx)
            .list(kind)
            .iter()
            .enumerate()
            .filter(|(_, curve)| curve.name.to_lowercase().contains(&query))
            .collect()
    }

    fn toggle_first_match(&mut self, cx: &mut Context<Self>) {
        let first = [CurveKind::Measurement, CurveKind::Target]
            .into_iter()
            .flat_map(|kind| self.matches(kind, cx))
            .map(|(_, curve)| curve.id.clone())
            .next();
        if let Some(id) = first {
            self.models
                .curves
                .update(cx, |curves, cx| curves.toggle(&id, cx));
        }
    }

    fn render_row(
        &self,
        kind: CurveKind,
        index: usize,
        curve: &TraceData,
        cx: &Context<Self>,
    ) -> Div {
        let (ids, name_key, color, badge, badge_color, badge_text) = match kind {
            CurveKind::Measurement => (
                ("curve-row-meas", "curve-delete-meas"),
                "editor:curves.measurementName",
                measurement_color(index),
                "library:unifiedTraces.measurementBadge",
                design::green(),
                design::green(),
            ),
            CurveKind::Target => (
                ("curve-row-target", "curve-delete-target"),
                "editor:curves.targetName",
                design::muted(),
                "library:unifiedTraces.targetBadge",
                design::yellow(),
                design::warning_foreground(),
            ),
        };
        let curves = self.models.curves.read(cx);
        let checked = curves.is_shown(&curve.id);
        let removable = !curves.is_built_in(&curve.id);
        let name = [("name", curve.name.as_str())];
        let (border, fill) = if checked {
            (design::primary(), design::primary())
        } else {
            (design::input_border(), design::field())
        };
        let checkbox = h_flex()
            .size(px(16.))
            .flex_none()
            .justify_center()
            .rounded(px(4.))
            .border_1()
            .border_color(border)
            .bg(fill)
            .when(checked, |checkbox| {
                checkbox.child(
                    Icon::new(AssetIcon::Check)
                        .with_size(px(12.))
                        .text_color(design::primary_foreground()),
                )
            });
        let points = (kind == CurveKind::Measurement).then(|| {
            let count = curve.points.len().to_string();
            div()
                .flex_none()
                .text_size(px(TYPE_CAPTION))
                .text_color(design::muted())
                .child(tr("library:unifiedTraces.points", &[("count", &count)]))
        });
        let id = curve.id.clone();
        let toggle = Button::new((ids.0, index))
            .ghost()
            .flex_1()
            .min_w(px(0.))
            .h(px(36.))
            .px(px(8.))
            .py(px(6.))
            .rounded(px(6.))
            .selected(checked)
            .accessibility_label(tr(name_key, &name))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.models
                    .curves
                    .update(cx, |curves, cx| curves.toggle(&id, cx));
            }))
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap(px(8.))
                    .child(checkbox)
                    .child(div().size(px(6.)).rounded_full().bg(color))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .text_size(px(TYPE_SMALL))
                            .text_color(design::text())
                            .child(curve.name.clone()),
                    )
                    .children(points),
            );
        let badge = h_flex()
            .size(px(18.))
            .flex_none()
            .justify_center()
            .mr(px(2.))
            .rounded(px(2.))
            .border_1()
            .border_color(badge_color.opacity(0.28))
            .bg(badge_color.opacity(0.14))
            .text_size(px(10.))
            .font_semibold()
            .line_height(relative(1.0))
            .text_color(badge_text)
            .child(t(badge));
        let delete = removable.then(|| {
            let id = curve.id.clone();
            let label = tr("editor:curves.delete", &name);
            Button::new((ids.1, index))
                .ghost()
                .size(px(28.))
                .p(px(0.))
                .mr(px(2.))
                .rounded(px(6.))
                .accessibility_label(label.clone())
                .tooltip(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.models
                        .curves
                        .update(cx, |curves, cx| curves.remove(&id, cx));
                }))
                .child(
                    Icon::new(AssetIcon::Trash)
                        .with_size(px(13.))
                        .text_color(design::muted()),
                )
        });
        h_flex()
            .w_full()
            .items_center()
            .rounded(px(6.))
            .hover(|style| style.bg(design::accent()))
            .child(toggle)
            .child(badge)
            .children(delete)
    }

    fn render_popup(&self, cx: &Context<Self>) -> impl IntoElement {
        let muted = design::muted();
        let mut body = div()
            .id("curves-popup-body")
            .flex()
            .flex_col()
            .w_full()
            .max_h(px(320.))
            .gap(px(6.))
            .px(px(6.))
            .pb(px(6.))
            .overflow_y_scroll()
            .track_scroll(&self.popup_scroll);
        let mut empty = true;
        for (kind, title) in [
            (CurveKind::Measurement, "editor:curves.measurements"),
            (CurveKind::Target, "editor:curves.targets"),
        ] {
            let matches = self.matches(kind, cx);
            if matches.is_empty() {
                continue;
            }
            empty = false;
            let heading = div()
                .px(px(8.))
                .py(px(6.))
                .text_size(px(TYPE_CAPTION))
                .font_medium()
                .text_color(muted)
                .child(format!("{} {}", t(title), matches.len()));
            let rows = matches
                .into_iter()
                .map(|(index, curve)| self.render_row(kind, index, curve, cx));
            body = body.child(v_flex().w_full().child(heading).children(rows));
        }
        if empty {
            let searching = !self.search.read(cx).value().trim().is_empty();
            body = body.child(
                div()
                    .w_full()
                    .py(px(20.))
                    .px(px(8.))
                    .text_center()
                    .text_size(px(TYPE_SMALL))
                    .text_color(muted)
                    .child(t(if searching {
                        "editor:curves.noMatch"
                    } else {
                        "editor:curves.empty"
                    })),
            );
        }
        let heading = div()
            .px(px(14.))
            .pt(px(14.))
            .pb(px(10.))
            .child(
                div()
                    .text_size(px(TYPE_LABEL))
                    .font_semibold()
                    .text_color(design::popover_foreground())
                    .child(t("editor:curves.graphTitle")),
            )
            .child(
                div()
                    .mt(px(4.))
                    .text_size(px(TYPE_SMALL))
                    .text_color(muted)
                    .child(t("editor:curves.description")),
            );
        let search = div()
            .mx(px(10.))
            .mb(px(8.))
            .h(px(36.))
            .relative()
            .rounded(px(6.))
            .border_1()
            .border_color(design::input_border())
            .bg(design::field())
            .child(
                div().absolute().left(px(10.)).top(px(10.)).child(
                    Icon::new(AssetIcon::Search)
                        .with_size(px(15.))
                        .text_color(muted),
                ),
            )
            .child(
                Input::new(&self.search)
                    .aria_label(t("editor:curves.search"))
                    .appearance(false)
                    .bordered(false)
                    .focus_bordered(false)
                    .size_full()
                    .pl(px(32.))
                    .pr(px(8.))
                    .text_size(px(TYPE_LABEL))
                    .text_color(design::popover_foreground()),
            );
        let add = Button::new("curves-add-file")
            .ghost()
            .w_full()
            .h(px(32.))
            .px(px(8.))
            .rounded(px(6.))
            .accessibility_label(t("editor:curves.add"))
            .on_click(cx.listener(|this, _, window, cx| {
                this.set_open(false, window, cx);
                AddCurve::open(Purpose::Any, &this.models, window, cx);
            }))
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(TYPE_SMALL))
                    .text_color(design::text())
                    .child(Icon::new(AssetIcon::Plus).with_size(px(16.)))
                    .child(t("editor:curves.add")),
            );
        // Deferred: painted on top, so that the cards below the graph do not
        // cover the part that hangs over them.
        deferred(
            v_flex()
                .id("curves-popup")
                .test_support()
                .occlude()
                .absolute()
                .top(px(44.))
                .right(px(0.))
                .w(px(300.))
                .rounded(px(10.))
                .border_1()
                .border_color(design::border_medium())
                .bg(design::popover())
                .shadow_md()
                .child(heading)
                .child(search)
                .child(body.vertical_scrollbar(&self.popup_scroll))
                .child(
                    div()
                        .w_full()
                        .p(px(6.))
                        .border_t_1()
                        .border_color(design::border())
                        .child(add),
                ),
        )
    }
}

impl Render for CurvesPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cx = &*cx;
        let foreground = design::text();
        let curves = self.models.curves.read(cx);
        let count =
            curves.shown(CurveKind::Measurement).count() + curves.shown(CurveKind::Target).count();
        let open = self.open;
        h_flex()
            .relative()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if this.open && event.keystroke.key == "escape" {
                    this.set_open(false, window, cx);
                    cx.stop_propagation();
                }
            }))
            .child(
                Button::new("curves")
                    .ghost()
                    .h(px(36.))
                    .px(px(12.))
                    .rounded(px(6.))
                    .accessibility_label(t("editor:curves.title"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.set_open(!this.open, window, cx);
                    }))
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                Icon::new(AssetIcon::Layers)
                                    .with_size(px(18.))
                                    .text_color(foreground),
                            )
                            .child(
                                div()
                                    .text_size(px(TYPE_LABEL))
                                    .font_medium()
                                    .text_color(foreground)
                                    .child(t("editor:curves.title")),
                            )
                            .child(
                                h_flex()
                                    .h(px(20.))
                                    .min_w(px(20.))
                                    .px(px(5.))
                                    .justify_center()
                                    .rounded(px(5.))
                                    .bg(design::accent())
                                    .text_size(px(TYPE_CAPTION))
                                    .text_color(design::muted())
                                    .child(count.to_string()),
                            )
                            .child(
                                Icon::new(AssetIcon::ChevronDown)
                                    .with_size(px(12.))
                                    .text_color(design::muted()),
                            ),
                    ),
            )
            .child(
                Button::new("add-curve")
                    .ghost()
                    .size(px(36.))
                    .p(px(0.))
                    .rounded(px(6.))
                    .accessibility_label(t("editor:curves.add"))
                    .tooltip(t("editor:curves.add"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        AddCurve::open(Purpose::Any, &this.models, window, cx);
                    }))
                    .child(
                        Icon::new(AssetIcon::Plus)
                            .with_size(px(18.))
                            .text_color(foreground.opacity(0.78)),
                    ),
            )
            .when(open, |panel| panel.child(self.render_popup(cx)))
    }
}
