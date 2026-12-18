// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Offline Add-curve modal (AddTraceModal.tsx) and curve-file import.

use glacier_core::autoeq::parse_curve_text;

use super::*;

impl GlacierApp {
    fn close_trace_modal(&mut self, cx: &mut Context<Self>) {
        self.trace_modal_kind = None;
        self.trace_error = None;
        cx.notify();
    }

    pub(super) fn begin_trace_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.draft_pending() {
            return;
        }
        let kind = self.trace_modal_kind.unwrap_or(TraceImportKind::General);
        let prompt = match kind {
            TraceImportKind::General => self.t("library:addTraceModal.importFile"),
            TraceImportKind::Measurement => self.t("library:tuningPanel.addMeasurement"),
        };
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
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = receiver.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let name = path
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Curve".to_string());
            let content = match std::fs::read_to_string(&path) {
                Ok(content) => content,
                Err(error) => {
                    let _ = this.update_in(cx, |this, _window, cx| {
                        this.trace_error = Some(this.tr_args(
                            "library:addTraceModal.couldNotImportFile",
                            &[("error", &error.to_string())],
                        ));
                        cx.notify();
                    });
                    return;
                }
            };
            let points = match parse_curve_text(&content) {
                Ok(points) => points
                    .into_iter()
                    .map(|(freq, db)| (freq as f32, db as f32))
                    .collect::<Vec<_>>(),
                Err(error) => {
                    let _ = this.update_in(cx, |this, _window, cx| {
                        this.trace_error = Some(this.tr_args(
                            "library:addTraceModal.couldNotImportFile",
                            &[("error", &error)],
                        ));
                        cx.notify();
                    });
                    return;
                }
            };
            let point_count = points.len().to_string();
            let lower_name = name.to_lowercase();
            let header_hint = content
                .lines()
                .filter(|line| line.trim_start().starts_with(['#', '/']))
                .collect::<String>()
                .to_lowercase();
            let is_target = kind == TraceImportKind::General
                && (lower_name.contains("target") || header_hint.contains("target"));
            let _ = this.update_in(cx, |this, window, cx| {
                this.trace_modal_kind = None;
                this.trace_error = None;
                if is_target {
                    let id = format!("custom-target:{}", this.builtin_targets.len());
                    this.builtin_targets.push(TraceData {
                        id: id.clone(),
                        name: name.clone(),
                        points,
                    });
                    this.active_target_ids.push(id);
                    let items =
                        tuning_view::target_select_items(&this.builtin_targets, &this.translator);
                    this.tuning_target_select.update(cx, |select, cx| {
                        select.set_items(items, window, cx);
                    });
                    this.show_toast(
                        this.tr_args(
                            "library:addTraceModal.loadedTarget",
                            &[("name", &name), ("count", &point_count)],
                        ),
                        ToastKind::Success,
                        cx,
                    );
                } else {
                    let id = format!("measurement:{}", this.tuning_measurements.len());
                    this.tuning_measurements.push(TraceData {
                        id: id.clone(),
                        name: name.clone(),
                        points,
                    });
                    this.visible_measurement_ids.push(id);
                    let items = this
                        .tuning_measurements
                        .iter()
                        .map(|measurement| SharedString::from(measurement.name.clone()))
                        .collect::<Vec<_>>();
                    this.tuning_measurement_select.update(cx, |select, cx| {
                        select.set_items(items, window, cx);
                    });
                    this.show_toast(
                        this.tr_args(
                            "library:addTraceModal.loadedMeasurement",
                            &[("name", &name), ("count", &point_count)],
                        ),
                        ToastKind::Success,
                        cx,
                    );
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn report_download_unavailable(&mut self, cx: &mut Context<Self>) {
        let offline = self.t("library:addTraceModal.offlineDatabase");
        self.trace_error = Some(self.tr_args(
            "library:addTraceModal.couldNotDownloadDatabase",
            &[("error", offline.as_ref())],
        ));
        cx.notify();
    }

    pub(super) fn render_trace_modal(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(kind) = self.trace_modal_kind else {
            return div().into_any_element();
        };
        let muted = design::muted();
        let foreground = design::text();
        let title = match kind {
            TraceImportKind::General => self.t("library:addTraceModal.addACurve"),
            TraceImportKind::Measurement => self.t("library:tuningPanel.addMeasurement"),
        };
        let close_label = self.tr_args("shell:actions.close", &[("title", &title)]);
        let description = self.t("library:addTraceModal.description");
        let field_label = self.t("library:addTraceModal.headphoneOrBrand");
        let download_help = self.t("library:addTraceModal.downloadHelp");
        let download_label = self.t("library:addTraceModal.downloadDatabase");
        let import_label = self.t("library:addTraceModal.importFile");
        let file_kind = if kind == TraceImportKind::Measurement {
            self.t("library:tuningPanel.measurement")
        } else {
            self.t("library:addTraceModal.measurementOrTargetFile")
        };
        let file_ext = self.t("library:addTraceModal.csvOrTxt");

        let search_field = div()
            .w_full()
            .h(px(36.))
            .px(px(14.))
            .flex()
            .items_center()
            .rounded(px(6.))
            .border_1()
            .border_color(design::input_border())
            .bg(design::field())
            .child(
                Input::new(&self.trace_search_input)
                    .aria_label(field_label.clone())
                    .disabled(true)
                    .appearance(false)
                    .bordered(false)
                    .focus_bordered(false)
                    .flex_1()
                    .min_w(px(0.))
                    .h_full()
                    .p(px(0.))
                    .text_size(px(TYPE_BODY))
                    .text_color(foreground),
            );

        let download_prompt = v_flex()
            .w_full()
            .items_start()
            .gap(px(12.))
            .pt(px(4.))
            .child(
                div()
                    .text_size(px(TYPE_LABEL))
                    .line_height(relative(1.5))
                    .text_color(muted)
                    .child(download_help),
            )
            .child(
                Button::new("trace-download-database")
                    .secondary()
                    .h(px(36.))
                    .px(px(12.))
                    .rounded(px(6.))
                    .accessibility_label(download_label.clone())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.report_download_unavailable(cx);
                    }))
                    .child(download_label),
            );

        let search_card = v_flex()
            .w_full()
            .flex_col()
            .gap(px(8.))
            .p(px(14.))
            .rounded(px(10.))
            .border_1()
            .border_color(design::border_subtle())
            .bg(design::popover())
            .child(
                div()
                    .text_size(px(TYPE_LABEL))
                    .font_medium()
                    .text_color(foreground)
                    .child(field_label),
            )
            .child(search_field)
            .child(download_prompt);

        let file_row = h_flex()
            .w_full()
            .items_center()
            .gap(px(16.))
            .p(px(14.))
            .pt(px(12.))
            .pb(px(12.))
            .rounded(px(10.))
            .border_1()
            .border_color(design::border_subtle())
            .bg(design::popover())
            .child(
                Button::new("trace-import-file")
                    .secondary()
                    .h(px(36.))
                    .px(px(12.))
                    .rounded(px(6.))
                    .flex_none()
                    .accessibility_label(import_label.clone())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.begin_trace_import(window, cx);
                    }))
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(8.))
                            .child(Icon::new(AssetIcon::Upload).with_size(px(16.)))
                            .child(
                                div()
                                    .text_size(px(TYPE_LABEL))
                                    .font_medium()
                                    .child(import_label),
                            ),
                    ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w(px(0.))
                    .gap(px(0.))
                    .child(
                        div()
                            .text_size(px(TYPE_SMALL))
                            .line_height(relative(1.5))
                            .text_color(foreground)
                            .child(file_kind),
                    )
                    .child(
                        div()
                            .text_size(px(TYPE_SMALL))
                            .line_height(relative(1.5))
                            .text_color(muted)
                            .child(file_ext),
                    ),
            );

        let mut body = v_flex()
            .w_full()
            .flex_col()
            .gap(px(16.))
            .px(px(20.))
            .pb(px(20.))
            .child(
                div()
                    .text_size(px(TYPE_LABEL))
                    .line_height(relative(1.5))
                    .text_color(muted)
                    .child(description),
            );
        if let Some(error) = &self.trace_error {
            body = body.child(
                div()
                    .w_full()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(design::destructive_foreground().opacity(0.4))
                    .px(px(12.))
                    .py(px(10.))
                    .text_size(px(TYPE_SMALL))
                    .line_height(relative(1.5))
                    .text_color(design::destructive_foreground())
                    .child(error.clone()),
            );
        }
        body = body.child(search_card).child(file_row);

        div()
            .id("trace-backdrop")
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .right(px(0.))
            .bottom(px(0.))
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x00000073))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.close_trace_modal(cx)),
            )
            .child(
                v_flex()
                    .id("trace-modal")
                    .role(Role::Dialog)
                    .aria_label(title.clone())
                    .w(px(640.))
                    .max_w(px(640.))
                    .max_h(px(660.))
                    .overflow_hidden()
                    .rounded(px(10.))
                    .border_1()
                    .border_color(design::border())
                    .bg(design::popover())
                    .shadow_lg()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap(px(16.))
                            .pt(px(20.))
                            .pb(px(12.))
                            .px(px(24.))
                            .child(
                                div()
                                    .text_size(px(TYPE_BODY))
                                    .font_semibold()
                                    .line_height(relative(1.4))
                                    .text_color(foreground)
                                    .child(title),
                            )
                            .child(
                                Button::new("trace-close")
                                    .ghost()
                                    .h(px(36.))
                                    .w(px(36.))
                                    .p(px(0.))
                                    .rounded(px(6.))
                                    .accessibility_label(close_label)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.close_trace_modal(cx);
                                    }))
                                    .child(
                                        Icon::new(AssetIcon::X)
                                            .with_size(px(16.))
                                            .text_color(muted),
                                    ),
                            ),
                    )
                    .child(body),
            )
            .into_any_element()
    }
}
