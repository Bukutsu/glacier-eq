// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Diagnostics dialog ported from DiagnosticsPanel.tsx.

use super::*;
use crate::diagnostics::{self, Level};

impl GlacierShell {
    fn diagnostic_context(&self) -> diagnostics::ReportContext {
        let (device_name, device_id, protocol) = if self.connected
            && let Some(identity) = self.selected_real_identity()
        {
            let profile = glacier_core::device::get_supported_device_with_name(
                identity.vendor_id,
                identity.product_id,
                Some(&identity.profile_name),
            );
            (
                Some(identity.profile_name.clone()),
                Some(format!(
                    "{:04X}:{:04X}",
                    identity.vendor_id, identity.product_id
                )),
                profile.map(|profile| profile.protocol.id.to_string()),
            )
        } else if self.connected {
            match self.selected_sim_device() {
                Some(device) => (
                    Some(device.profile_name.clone()),
                    Some(format!(
                        "{:04X}:{:04X}",
                        device.vendor_id, device.product_id
                    )),
                    None,
                ),
                None => (None, None, None),
            }
        } else {
            (None, None, None)
        };
        let has_device = device_name.is_some();
        diagnostics::ReportContext {
            generated_at: diagnostics::iso_timestamp_now(),
            app_version: option_env!("GLACIER_EQ_RELEASE_VERSION")
                .unwrap_or(env!("CARGO_PKG_VERSION"))
                .to_string(),
            runtime: "Desktop".to_string(),
            platform: std::env::consts::OS.to_string(),
            architecture: Some(std::env::consts::ARCH.to_string()),
            device_name,
            device_id,
            protocol,
            transport: if has_device {
                Some("HIDAPI (direct)".to_string())
            } else {
                None
            },
        }
    }

    fn close_diagnostics(&mut self, cx: &mut Context<Self>) {
        self.diagnostics_open = false;
        cx.notify();
    }

    fn copy_diagnostics_report(&mut self, report: String, cx: &mut Context<Self>) {
        let app: &mut App = cx.borrow_mut();
        app.write_to_clipboard(ClipboardItem::new_string(report));
        self.show_toast(self.t("editor:diagnostics.copied"), ToastKind::Success, cx);
    }

    pub(super) fn render_diagnostics_dialog(&self, cx: &mut Context<Self>) -> AnyElement {
        if !self.diagnostics_open {
            return div().into_any_element();
        }
        let muted = design::muted();
        let foreground = design::text();
        let title = self.t("shell:navigation.diagnostics");
        let close_label = self.tr_args("shell:actions.close", &[("title", &title)]);
        let events = diagnostics::snapshot();
        let query = self
            .diag_search_input
            .read(cx)
            .value()
            .trim()
            .to_lowercase();
        let error_count = events.iter().filter(|e| e.level == Level::Error).count();
        let warn_count = events.iter().filter(|e| e.level == Level::Warn).count();
        let info_count = events.iter().filter(|e| e.level == Level::Info).count();
        let filtered: Vec<&diagnostics::Event> = events
            .iter()
            .filter(|event| self.diag_filter.matches(event.level))
            .filter(|event| {
                query.is_empty()
                    || crate::online_db::fuzzy_match(&query, &event.message)
                    || crate::online_db::fuzzy_match(&query, &event.source)
                    || crate::online_db::fuzzy_match(&query, &event.timestamp)
            })
            .collect();
        let filtered_events: Vec<diagnostics::Event> =
            filtered.iter().map(|event| (*event).clone()).collect();
        let report = diagnostics::format_report(
            &filtered_events,
            &self.diagnostic_context(),
            &self.translator,
        );
        let copy_label = self.t("editor:diagnostics.copy");
        let clear_label = self.t("editor:diagnostics.clear");

        let counts = h_flex()
            .w_full()
            .items_center()
            .gap(px(12.))
            .text_size(px(TYPE_SMALL))
            .line_height(relative(1.5))
            .child(
                div()
                    .text_color(design::destructive_foreground())
                    .child(self.tr_args(
                        "editor:diagnostics.errors",
                        &[("count", &error_count.to_string())],
                    )),
            )
            .child(
                div()
                    .text_color(design::warning_foreground())
                    .child(self.tr_args(
                        "editor:diagnostics.warnings",
                        &[("count", &warn_count.to_string())],
                    )),
            )
            .child(div().text_color(muted).child(self.tr_args(
                "editor:diagnostics.infoEvents",
                &[("count", &info_count.to_string())],
            )));

        let mut severity_group = h_flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .p(px(3.))
            .rounded(px(6.))
            .bg(design::accent())
            .id("diag-severity-group")
            .role(Role::Group)
            .aria_label(self.t("editor:diagnostics.severity"));
        for (index, filter) in DiagFilter::ALL.into_iter().enumerate() {
            let level_key = match filter {
                DiagFilter::All => "editor:diagnostics.levels.All",
                DiagFilter::Error => "editor:diagnostics.levels.Error",
                DiagFilter::Warn => "editor:diagnostics.levels.Warn",
                DiagFilter::Info => "editor:diagnostics.levels.Info",
            };
            let label = self.t(level_key);
            let active = self.diag_filter == filter;
            severity_group = severity_group.child(
                Button::new(("diag-level", index))
                    .ghost()
                    .h(px(32.))
                    .px(px(8.))
                    .rounded(px(4.))
                    .bg(if active {
                        design::popover()
                    } else {
                        transparent_black()
                    })
                    .selected(active)
                    .accessibility_label(label.clone())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.diag_filter = filter;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .text_size(px(TYPE_SMALL))
                            .line_height(relative(1.4))
                            .text_color(if active { foreground } else { muted })
                            .child(label),
                    ),
            );
        }

        let search_aria = self.t("editor:diagnostics.search");
        let search_box = div()
            .flex_1()
            .min_w(px(0.))
            .h(px(44.))
            .rounded(px(6.))
            .border_1()
            .border_color(design::input_border())
            .bg(design::field())
            .child(
                Input::new(&self.diag_search_input)
                    .aria_label(search_aria)
                    .appearance(false)
                    .bordered(false)
                    .focus_bordered(false)
                    .w_full()
                    .h_full()
                    .px(px(10.))
                    .text_size(px(TYPE_SMALL))
                    .text_color(foreground)
                    .font_family(cx.theme().mono_font_family.clone()),
            );

        let controls = h_flex()
            .w_full()
            .items_center()
            .gap(px(8.))
            .child(severity_group)
            .child(search_box);

        let mut log_scroll = div()
            .id("diagnostics-log")
            .flex_1()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&self.diag_log_scroll);
        if filtered.is_empty() {
            let empty_text = if events.is_empty() {
                self.t("editor:diagnostics.empty")
            } else {
                self.t("editor:diagnostics.noMatch")
            };
            log_scroll = log_scroll.child(
                div()
                    .w_full()
                    .min_h(px(120.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .p(px(16.))
                    .text_size(px(TYPE_SMALL))
                    .text_color(muted)
                    .child(empty_text),
            );
        } else {
            for (index, event) in filtered.iter().enumerate() {
                let level_color = match event.level {
                    Level::Error => design::destructive_foreground(),
                    Level::Warn => design::warning_foreground(),
                    Level::Info => muted,
                };
                let mut row = v_flex()
                    .w_full()
                    .p(px(12.))
                    .gap(px(6.))
                    .child(
                        h_flex()
                            .items_center()
                            .flex_wrap()
                            .gap(px(12.))
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .font_family(cx.theme().mono_font_family.clone())
                                    .text_color(muted)
                                    .child(event.timestamp.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .font_semibold()
                                    .text_color(level_color)
                                    .child(event.level.label()),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .text_size(px(12.))
                            .line_height(relative(1.6))
                            .text_color(foreground)
                            .child(format!("[{}] {}", event.source, event.message)),
                    );
                if index + 1 < filtered.len() {
                    row = row.border_b_1().border_color(design::border_subtle());
                }
                log_scroll = log_scroll.child(row);
            }
        }

        let log_box = v_flex()
            .id("diagnostics-log-box")
            .relative()
            .role(Role::Log)
            .aria_label(self.t("editor:diagnostics.log"))
            .flex_1()
            .min_h(px(120.))
            .w_full()
            .flex_col()
            .overflow_hidden()
            .rounded(px(6.))
            .border_1()
            .border_color(design::border())
            .bg(design::card())
            .child(log_scroll)
            .vertical_scrollbar(&self.diag_log_scroll);

        let count_label = self.tr_args(
            "editor:diagnostics.eventCount",
            &[
                ("shown", &filtered.len().to_string()),
                ("count", &events.len().to_string()),
            ],
        );
        let footer = h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .text_size(px(TYPE_SMALL))
            .text_color(muted)
            .child(div().child(count_label))
            .child(
                h_flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(4.))
                            .child(
                                Switch::new("diag-follow")
                                    .with_size(Size::Small)
                                    .checked(self.diag_follow)
                                    .accessibility_label(self.t("editor:diagnostics.follow"))
                                    .on_click(cx.listener(|this, next, _, _| {
                                        this.diag_follow = *next;
                                        if this.diag_follow {
                                            this.diag_seen_events =
                                                crate::diagnostics::snapshot().len();
                                            this.diag_log_scroll.scroll_to_bottom();
                                        }
                                    })),
                            )
                            .child(
                                div()
                                    .text_size(px(TYPE_SMALL))
                                    .text_color(muted)
                                    .child(self.t("editor:diagnostics.follow")),
                            ),
                    )
                    .child(
                        Button::new("diagnostics-jump")
                            .ghost()
                            .h(px(36.))
                            .px(px(8.))
                            .rounded(px(6.))
                            .accessibility_label(self.t("editor:diagnostics.jumpLatest"))
                            .tooltip(self.t("editor:diagnostics.jumpLatest"))
                            .on_click(cx.listener(|this, _, _, _| {
                                this.diag_follow = true;
                                this.diag_seen_events = crate::diagnostics::snapshot().len();
                                this.diag_log_scroll.scroll_to_bottom();
                            }))
                            .child(
                                Icon::new(AssetIcon::ArrowDownToLine)
                                    .with_size(px(16.))
                                    .text_color(muted),
                            ),
                    )
                    .child(
                        Button::new("diagnostics-copy")
                            .secondary()
                            .h(px(36.))
                            .px(px(12.))
                            .rounded(px(6.))
                            .accessibility_label(copy_label.clone())
                            .tooltip(self.t("editor:diagnostics.copyDescription"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.copy_diagnostics_report(report.clone(), cx);
                            }))
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(Icon::new(AssetIcon::Copy).with_size(px(16.)))
                                    .child(
                                        div()
                                            .text_size(px(TYPE_SMALL))
                                            .font_medium()
                                            .child(copy_label),
                                    ),
                            ),
                    )
                    .child(
                        Button::new("diagnostics-clear")
                            .ghost()
                            .h(px(36.))
                            .w(px(36.))
                            .p(px(0.))
                            .rounded(px(6.))
                            .accessibility_label(clear_label.clone())
                            .tooltip(clear_label)
                            .on_click(cx.listener(|_this, _, _, cx| {
                                diagnostics::clear();
                                cx.notify();
                            }))
                            .child(
                                Icon::new(AssetIcon::Trash)
                                    .with_size(px(16.))
                                    .text_color(design::destructive_foreground()),
                            ),
                    ),
            );

        div()
            .id("diagnostics-backdrop")
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .right(px(0.))
            .bottom(px(0.))
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .px(px(16.))
            .bg(rgba(0x00000073))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.close_diagnostics(cx)),
            )
            .child(
                v_flex()
                    .focus_trap("diagnostics-modal", &self.diagnostics_focus)
                    .role(Role::Dialog)
                    .aria_label(title.clone())
                    .w_full()
                    .h(relative(0.85))
                    .max_w(px(800.))
                    .max_h(px(600.))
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
                                Button::new("diagnostics-close")
                                    .ghost()
                                    .h(px(36.))
                                    .w(px(36.))
                                    .p(px(0.))
                                    .rounded(px(6.))
                                    .accessibility_label(close_label)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.close_diagnostics(cx);
                                    }))
                                    .child(
                                        Icon::new(AssetIcon::X)
                                            .with_size(px(16.))
                                            .text_color(muted),
                                    ),
                            ),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_h(px(0.))
                            .w_full()
                            .px(px(16.))
                            .pb(px(16.))
                            .gap(px(12.))
                            .child(self.render_toggle_setting_row(
                                SettingToggle::DebugAutoDiscard,
                                self.t("editor:diagnostics.autoDiscard"),
                                self.t("editor:diagnostics.autoDiscardDescription"),
                                self.debug_auto_discard,
                                false,
                                false,
                                cx,
                            ))
                            .child(counts)
                            .child(controls)
                            .child(log_box)
                            .child(footer),
                    ),
            )
            .into_any_element()
    }
}
