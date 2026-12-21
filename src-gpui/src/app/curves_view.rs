// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Graph curves popover and editor trace visibility state (EqCurves.tsx).

use super::*;

impl GlacierShell {
    pub(super) fn curves_visible_count(&self) -> usize {
        let measurements = self
            .traces
            .measurements
            .iter()
            .filter(|trace| self.traces.visible_measurement_ids.contains(&trace.id))
            .count();
        let targets = self
            .traces
            .builtin_targets
            .iter()
            .filter(|target| self.traces.active_target_ids.contains(&target.id))
            .count();
        measurements + targets
    }

    pub(super) fn editor_graph_traces(&self) -> Vec<graph::GraphTrace> {
        let mut traces = Vec::new();
        let palette = design::plot_colors();
        for target in &self.traces.builtin_targets {
            if self.traces.active_target_ids.contains(&target.id) {
                traces.push(graph::GraphTrace {
                    points: target.points.clone(),
                    color: design::muted(),
                    width: 1.8,
                    dashed: true,
                });
            }
        }
        for (index, measurement) in self.traces.measurements.iter().enumerate() {
            if self
                .traces
                .visible_measurement_ids
                .contains(&measurement.id)
            {
                let color = palette[index % palette.len()];
                traces.push(graph::GraphTrace {
                    points: measurement.points.clone(),
                    color: color.opacity(0.44),
                    width: 1.2,
                    dashed: false,
                });
                // Evaluate on the EQ response grid so narrow peaks
                // between sparse measurement samples are not lost.
                let applied = self
                    .document
                    .curve
                    .iter()
                    .map(|&(frequency, eq_db)| {
                        (
                            frequency,
                            crate::traces_persist::measurement_db_at(
                                &measurement.points,
                                frequency,
                            ) + eq_db,
                        )
                    })
                    .collect();
                traces.push(graph::GraphTrace {
                    points: applied,
                    color,
                    width: 3.0,
                    dashed: false,
                });
            }
        }
        traces
    }

    pub(super) fn render_graph_legend(&self) -> AnyElement {
        let has_targets = !self.traces.active_target_ids.is_empty();
        let has_measurements = self
            .traces
            .measurements
            .iter()
            .any(|trace| self.traces.visible_measurement_ids.contains(&trace.id));
        if !has_targets && !has_measurements {
            return div().into_any_element();
        }
        let palette = design::plot_colors();
        let mut legend = h_flex()
            .id("graph-legend")
            .test_support()
            .flex_1()
            .min_w(px(0.))
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .gap_x(px(12.));
        let item = |color: Hsla, dashed: bool, label: SharedString, muted_text: bool| {
            h_flex()
                .items_center()
                .gap(px(8.))
                .min_w(px(0.))
                .min_h(px(20.))
                .child(tuning_view::legend_swatch(color, dashed))
                .child(
                    div()
                        .min_w(px(0.))
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(11.))
                        .line_height(relative(1.3))
                        .text_color(if muted_text {
                            design::muted()
                        } else {
                            design::text()
                        })
                        .child(label),
                )
        };
        for target in &self.traces.builtin_targets {
            if self.traces.active_target_ids.contains(&target.id) {
                legend = legend.child(item(
                    design::muted(),
                    true,
                    SharedString::from(target.name.clone()),
                    false,
                ));
            }
        }
        for (index, measurement) in self.traces.measurements.iter().enumerate() {
            if !self
                .traces
                .visible_measurement_ids
                .contains(&measurement.id)
            {
                continue;
            }
            let color = palette[index % palette.len()];
            let applied = self.tr_args("editor:graph.eqApplied", &[("name", &measurement.name)]);
            let raw = self.tr_args("editor:graph.raw", &[("name", &measurement.name)]);
            legend = legend.child(item(color, false, applied, false)).child(item(
                color.opacity(0.6),
                false,
                raw,
                true,
            ));
        }
        if !has_measurements {
            legend = legend.child(item(
                design::plot_curve(),
                false,
                self.t("editor:graph.eqCurve"),
                false,
            ));
        }
        legend.into_any_element()
    }

    pub(super) fn toggle_curves_popover(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.curves_popover.open = !self.curves_popover.open;
        if self.curves_popover.open {
            self.curves_popover
                .search_input
                .update(cx, |input, cx| input.focus(window, cx));
        } else {
            self.curves_popover.search_input.update(cx, |input, cx| {
                input.set_value("", window, cx);
            });
        }
        cx.notify();
    }

    fn close_curves_popover(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.curves_popover.open = false;
        self.curves_popover.search_input.update(cx, |input, cx| {
            input.set_value("", window, cx);
        });
        cx.notify();
    }

    /// Enter in the curves search toggles the first row matching the filter
    /// (measurements first, then targets — the popover's display order).
    pub(super) fn toggle_first_visible_curve(&mut self, cx: &mut Context<Self>) {
        let query = self
            .curves_popover
            .search_input
            .read(cx)
            .value()
            .trim()
            .to_lowercase();
        let matches = |name: &str| query.is_empty() || name.to_lowercase().contains(&query);
        if let Some(trace) = self
            .traces
            .measurements
            .iter()
            .find(|trace| matches(&trace.name))
        {
            let id = trace.id.clone();
            self.toggle_measurement_visible(&id, cx);
            return;
        }
        if let Some(target) = self
            .traces
            .builtin_targets
            .iter()
            .find(|target| matches(&target.name))
        {
            let id = target.id.clone();
            self.toggle_active_target(&id, cx);
        }
    }

    fn toggle_active_target(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(index) = self
            .traces
            .active_target_ids
            .iter()
            .position(|item| item == id)
        {
            self.traces.active_target_ids.remove(index);
        } else {
            self.traces.active_target_ids.push(id.to_string());
        }
        self.invalidate_tuning_request();
        self.persist_traces_or_toast(cx);
        cx.notify();
    }

    fn toggle_measurement_visible(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(index) = self
            .traces
            .visible_measurement_ids
            .iter()
            .position(|item| item == id)
        {
            self.traces.visible_measurement_ids.remove(index);
        } else {
            self.traces.visible_measurement_ids.push(id.to_string());
        }
        self.invalidate_tuning_request();
        self.persist_traces_or_toast(cx);
        cx.notify();
    }

    fn remove_measurement_trace(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let was_selected = self.tuning.measurement_id.as_deref() == Some(id);
        let reference_id = self
            .tuning_reference_measurement()
            .map(|reference| reference.id.clone());
        self.traces.measurements.retain(|trace| trace.id != id);
        self.traces
            .visible_measurement_ids
            .retain(|item| item != id);
        if self.tuning.reference_measurement_id.as_deref() == Some(id) {
            self.tuning.reference_measurement_id = None;
            if !self.tuning.target_id.is_empty() {
                self.traces.active_target_ids = vec![self.tuning.target_id.clone()];
            }
        }
        if was_selected {
            let adoptable =
                |measurement: &&TraceData| Some(measurement.id.as_str()) != reference_id.as_deref();
            self.tuning.measurement_id = self
                .traces
                .measurements
                .iter()
                .filter(|measurement| adoptable(measurement))
                .find(|measurement| {
                    self.traces
                        .visible_measurement_ids
                        .contains(&measurement.id)
                })
                .or_else(|| {
                    self.traces
                        .measurements
                        .iter()
                        .find(|measurement| adoptable(measurement))
                })
                .map(|measurement| measurement.id.clone());
        }
        let items = tuning_view::measurement_select_items(&self.traces.measurements);
        let selected = self
            .tuning
            .measurement_id
            .as_ref()
            .and_then(|selected_id| {
                self.traces
                    .measurements
                    .iter()
                    .position(|measurement| &measurement.id == selected_id)
            })
            .map(|position| items[position].clone())
            .unwrap_or_default();
        self.tuning.measurement_select.update(cx, |select, cx| {
            select.set_items(items, window, cx);
            if !selected.is_empty() {
                select.set_selected_value(&selected, window, cx);
            }
        });
        self.sync_tuning_target_select(window, cx);
        self.persist_traces_or_toast(cx);
        cx.notify();
    }

    fn remove_custom_target(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.traces.builtin_targets.retain(|target| target.id != id);
        self.traces.active_target_ids.retain(|item| item != id);
        if self.tuning.target_id == id {
            // Adopt the first surviving active target, else the first
            // remaining target, so plotted and generated curves agree.
            self.tuning.target_id = self
                .traces
                .builtin_targets
                .iter()
                .find(|target| self.traces.active_target_ids.contains(&target.id))
                .or_else(|| self.traces.builtin_targets.first())
                .map(|target| target.id.clone())
                .unwrap_or_default();
        }
        if self.traces.active_target_ids.is_empty()
            && self.tuning_reference_measurement().is_none()
            && !self.tuning.target_id.is_empty()
        {
            self.traces.active_target_ids = vec![self.tuning.target_id.clone()];
        }
        self.sync_tuning_target_select(window, cx);
        self.persist_traces_or_toast(cx);
        cx.notify();
    }

    pub(super) fn open_trace_modal(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        kind: TraceImportKind,
    ) {
        self.curves_popover.open = false;
        self.curves_popover.search_input.update(cx, |input, cx| {
            input.set_value("", window, cx);
        });
        self.trace_modal.kind = Some(kind);
        self.prepare_trace_modal(window, cx);
        let title = match kind {
            TraceImportKind::General => self.t("library:addTraceModal.addACurve"),
            TraceImportKind::Measurement => self.t("library:tuningPanel.addMeasurement"),
        };
        let weak = cx.entity().downgrade();
        let weak_for_close = weak.clone();
        {
            let app = cx.borrow_mut();
            window.open_dialog(app, move |dialog, _, cx| {
                let body = weak
                    .update(cx, |this, cx| this.render_trace_body(cx))
                    .unwrap_or_else(|_| div().into_any_element());
                let weak_close = weak_for_close.clone();
                dialog
                    .title(title.clone())
                    .centered()
                    .w(px(640.))
                    .child(body)
                    .on_close(move |_, _, cx| {
                        let _ = weak_close.update(cx, |this, cx| {
                            this.close_trace_modal_for_key(cx);
                        });
                    })
            });
        }
        cx.notify();
    }

    pub(super) fn render_curves_popup(
        &self,
        cx: &mut Context<Self>,
        top: Pixels,
        right: Pixels,
    ) -> impl IntoElement {
        let muted = design::muted();
        let foreground = design::text();
        let query = self
            .curves_popover
            .search_input
            .read(cx)
            .value()
            .trim()
            .to_lowercase();
        let measurements: Vec<(usize, &TraceData)> = self
            .traces
            .measurements
            .iter()
            .enumerate()
            .filter(|(_, trace)| query.is_empty() || trace.name.to_lowercase().contains(&query))
            .collect();
        let targets: Vec<(usize, &TraceData)> = self
            .traces
            .builtin_targets
            .iter()
            .enumerate()
            .filter(|(_, target)| query.is_empty() || target.name.to_lowercase().contains(&query))
            .collect();
        let palette = design::plot_colors();
        let mut body = design::v_scroll("curves-popup-body")
            .w_full()
            .max_h(px(320.))
            .gap(px(6.))
            .px(px(6.))
            .pb(px(6.));
        if measurements.is_empty() && targets.is_empty() {
            let empty_text = if query.is_empty() {
                self.t("editor:curves.empty")
            } else {
                self.t("editor:curves.noMatch")
            };
            body = body.child(
                div()
                    .w_full()
                    .py(px(20.))
                    .px(px(8.))
                    .text_align(TextAlign::Center)
                    .text_size(px(12.))
                    .text_color(muted)
                    .child(empty_text),
            );
        }
        if !measurements.is_empty() {
            let group_title = self.t("editor:curves.measurements");
            let mut group = v_flex().w_full().flex_col().child(
                div()
                    .px(px(8.))
                    .py(px(6.))
                    .text_size(px(11.))
                    .font_medium()
                    .text_color(muted)
                    .child(format!("{group_title} {}", measurements.len())),
            );
            for (display_index, (_index, trace)) in measurements.iter().enumerate() {
                let checked = self.traces.visible_measurement_ids.contains(&trace.id);
                let label = self.tr_args("editor:curves.measurementName", &[("name", &trace.name)]);
                let delete_label = self.tr_args("editor:curves.delete", &[("name", &trace.name)]);
                let color = palette[display_index % palette.len()];
                let id_for_toggle = trace.id.clone();
                let id_for_delete = trace.id.clone();
                let checkbox = div()
                    .h(px(16.))
                    .w(px(16.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.))
                    .border_1()
                    .border_color(if checked {
                        design::primary()
                    } else {
                        design::input_border()
                    })
                    .bg(if checked {
                        design::primary()
                    } else {
                        design::field()
                    })
                    .child(
                        div().opacity(if checked { 1.0 } else { 0.0 }).child(
                            Icon::new(AssetIcon::Check)
                                .with_size(px(12.))
                                .text_color(design::primary_foreground()),
                        ),
                    );
                group = group.child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .rounded(px(6.))
                        .hover(|style| style.bg(design::accent()))
                        .child(
                            Button::new(("curve-row-meas", display_index))
                                .ghost()
                                .flex_1()
                                .min_w(px(0.))
                                .h(px(36.))
                                .px(px(8.))
                                .py(px(6.))
                                .rounded(px(6.))
                                .selected(checked)
                                .accessibility_label(label)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.toggle_measurement_visible(&id_for_toggle, cx);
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
                                                .text_size(px(12.))
                                                .text_color(foreground)
                                                .child(trace.name.clone()),
                                        )
                                        .child(
                                            div()
                                                .flex_none()
                                                .text_size(px(11.))
                                                .text_color(muted)
                                                .child(self.tr_args(
                                                    "library:unifiedTraces.points",
                                                    &[("count", &trace.points.len().to_string())],
                                                )),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .w(px(18.))
                                .h(px(18.))
                                .flex_none()
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(2.))
                                .border_1()
                                .border_color(design::green().opacity(0.28))
                                .bg(design::green().opacity(0.14))
                                .child(
                                    div()
                                        .text_size(px(10.))
                                        .font_semibold()
                                        .line_height(relative(1.0))
                                        .text_color(design::green())
                                        .child(self.t("library:unifiedTraces.measurementBadge")),
                                ),
                        )
                        .child(
                            Button::new(("curve-delete-meas", display_index))
                                .ghost()
                                .h(px(28.))
                                .w(px(28.))
                                .p(px(0.))
                                .mr(px(2.))
                                .rounded(px(6.))
                                .accessibility_label(delete_label.clone())
                                .tooltip(delete_label)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.remove_measurement_trace(&id_for_delete, window, cx);
                                }))
                                .child(
                                    Icon::new(AssetIcon::Trash)
                                        .with_size(px(13.))
                                        .text_color(muted),
                                ),
                        ),
                );
            }
            body = body.child(group);
        }
        if !targets.is_empty() {
            let group_title = self.t("editor:curves.targets");
            let mut group = v_flex().w_full().flex_col().child(
                div()
                    .px(px(8.))
                    .py(px(6.))
                    .text_size(px(11.))
                    .font_medium()
                    .text_color(muted)
                    .child(format!("{group_title} {}", targets.len())),
            );
            for (display_index, (_index, target)) in targets.iter().enumerate() {
                let checked = self.traces.active_target_ids.contains(&target.id);
                let label = self.tr_args("editor:curves.targetName", &[("name", &target.name)]);
                let color = design::muted();
                let id_for_toggle = target.id.clone();
                let is_custom = !self.traces.builtin_target_ids.contains(&target.id);
                let id_for_delete = target.id.clone();
                let checkbox = div()
                    .h(px(16.))
                    .w(px(16.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.))
                    .border_1()
                    .border_color(if checked {
                        design::primary()
                    } else {
                        design::input_border()
                    })
                    .bg(if checked {
                        design::primary()
                    } else {
                        design::field()
                    })
                    .child(
                        div().opacity(if checked { 1.0 } else { 0.0 }).child(
                            Icon::new(AssetIcon::Check)
                                .with_size(px(12.))
                                .text_color(design::primary_foreground()),
                        ),
                    );
                let mut row = h_flex()
                    .w_full()
                    .items_center()
                    .rounded(px(6.))
                    .hover(|style| style.bg(design::accent()))
                    .child(
                        Button::new(("curve-row-target", display_index))
                            .ghost()
                            .flex_1()
                            .min_w(px(0.))
                            .h(px(36.))
                            .px(px(8.))
                            .py(px(6.))
                            .rounded(px(6.))
                            .selected(checked)
                            .accessibility_label(label)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.toggle_active_target(&id_for_toggle, cx);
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
                                            .text_size(px(12.))
                                            .text_color(foreground)
                                            .child(target.name.clone()),
                                    ),
                            ),
                    );
                row = row.child(
                    div()
                        .w(px(18.))
                        .h(px(18.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .mr(px(2.))
                        .rounded(px(2.))
                        .border_1()
                        .border_color(design::yellow().opacity(0.28))
                        .bg(design::yellow().opacity(0.14))
                        .child(
                            div()
                                .text_size(px(10.))
                                .font_semibold()
                                .line_height(relative(1.0))
                                .text_color(design::warning_foreground())
                                .child(self.t("library:unifiedTraces.targetBadge")),
                        ),
                );
                if is_custom {
                    let delete_label =
                        self.tr_args("editor:curves.delete", &[("name", &target.name)]);
                    row = row.child(
                        Button::new(("curve-delete-target", display_index))
                            .ghost()
                            .h(px(28.))
                            .w(px(28.))
                            .p(px(0.))
                            .mr(px(2.))
                            .rounded(px(6.))
                            .accessibility_label(delete_label.clone())
                            .tooltip(delete_label)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.remove_custom_target(&id_for_delete, window, cx);
                            }))
                            .child(
                                Icon::new(AssetIcon::Trash)
                                    .with_size(px(13.))
                                    .text_color(muted),
                            ),
                    );
                }
                group = group.child(row);
            }
            body = body.child(group);
        }
        let search_aria = self.t("editor:curves.search");
        let add_label = self.t("editor:curves.add");
        let add_icon_label = add_label.clone();
        // Deferred: painted in the top layer so the popover stays above
        // later siblings (preamp/bands cards) where it overflows the graph card.
        deferred(
            v_flex()
                .id("curves-popup")
                .test_support()
                .absolute()
                .top(top)
                .right(right)
                .w(px(300.))
                .flex_col()
                .rounded(px(10.))
                .border_1()
                .border_color(design::border_medium())
                .bg(design::popover())
                .shadow_md()
                .child(
                    div()
                        .px(px(14.))
                        .pt(px(14.))
                        .pb(px(10.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_semibold()
                                .text_color(design::popover_foreground())
                                .child(self.t("editor:curves.graphTitle")),
                        )
                        .child(
                            div()
                                .mt(px(4.))
                                .text_size(px(12.))
                                .text_color(muted)
                                .child(self.t("editor:curves.description")),
                        ),
                )
                .child(
                    div()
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
                            Input::new(&self.curves_popover.search_input)
                                .aria_label(search_aria)
                                .appearance(false)
                                .bordered(false)
                                .focus_bordered(false)
                                .w_full()
                                .h_full()
                                .pl(px(32.))
                                .pr(px(8.))
                                .text_size(px(TYPE_LABEL))
                                .text_color(design::popover_foreground()),
                        ),
                )
                .child(body)
                .child(
                    div()
                        .w_full()
                        .p(px(6.))
                        .border_t_1()
                        .border_color(design::border())
                        .child(
                            Button::new("curves-add-file")
                                .ghost()
                                .w_full()
                                .h(px(32.))
                                .px(px(8.))
                                .rounded(px(6.))
                                .accessibility_label(add_label.clone())
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.close_curves_popover(window, cx);
                                    this.open_trace_modal(window, cx, TraceImportKind::General);
                                }))
                                .child(
                                    h_flex()
                                        .w_full()
                                        .items_center()
                                        .gap(px(6.))
                                        .child(
                                            Icon::new(AssetIcon::Plus)
                                                .with_size(px(16.))
                                                .text_color(foreground),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(12.))
                                                .text_color(foreground)
                                                .child(add_icon_label),
                                        ),
                                ),
                        ),
                ),
        )
    }
}
