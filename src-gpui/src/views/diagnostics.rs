// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! The diagnostics log: what happened, searchable, ready to copy into a bug
//! report.

use std::borrow::BorrowMut as _;

use glacier_app::online::fuzzy_match;
use gpui_kit::assets::IconName as AssetIcon;
use gpui_kit::base::Selectable as _;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::{
    Sizable as _, Size, StyledExt as _,
    button::{Button, ButtonVariants},
    h_flex,
    input::{Input, InputEvent, InputState},
    scroll::ScrollableElement as _,
    switch::Switch,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::design::{self, TYPE_CAPTION, TYPE_SMALL};
use crate::diagnostics::{self, Event, Level, ReportContext};
use crate::i18n::{t, tr};
use crate::models::Models;
use crate::ui::{self, icon_button, labeled_button};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Filter {
    #[default]
    All,
    Error,
    Warn,
    Info,
}

impl Filter {
    fn matches(self, level: Level) -> bool {
        match self {
            Self::All => true,
            Self::Error => level == Level::Error,
            Self::Warn => level == Level::Warn,
            Self::Info => level == Level::Info,
        }
    }

    fn label(self) -> SharedString {
        t(match self {
            Self::All => "editor:diagnostics.levels.All",
            Self::Error => "editor:diagnostics.levels.Error",
            Self::Warn => "editor:diagnostics.levels.Warn",
            Self::Info => "editor:diagnostics.levels.Info",
        })
    }
}

const FILTERS: [Filter; 4] = [Filter::All, Filter::Error, Filter::Warn, Filter::Info];

pub struct DiagnosticsView {
    models: Models,
    search: Entity<InputState>,
    filter: Filter,
    follow: bool,
    seen: usize,
    scroll: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl DiagnosticsView {
    pub fn open(models: &Models, window: &mut Window, cx: &mut App) {
        let view = cx.new(|cx| Self::new(models.clone(), window, cx));
        ui::open_dialog(t("shell:navigation.diagnostics"), 800., view, window, cx);
    }

    fn new(models: Models, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx));
        Self {
            _subscriptions: vec![
                cx.observe(&models.settings, |_, _, cx| cx.notify()),
                cx.subscribe(&search, |_, _, event, cx| {
                    if matches!(event, InputEvent::Change) {
                        cx.notify();
                    }
                }),
            ],
            models,
            search,
            filter: Filter::All,
            follow: true,
            seen: diagnostics::snapshot().len(),
            scroll: ScrollHandle::new(),
        }
    }

    fn context(&self, cx: &App) -> ReportContext {
        let connected = self.models.dac(cx).connected();
        let (device_name, device_id, protocol, transport) = match connected {
            Some(connected) => (
                Some(connected.device.profile.name.to_string()),
                Some(format!(
                    "{:04X}:{:04X}",
                    connected.device.vendor_id, connected.device.product_id
                )),
                Some(connected.device.profile.protocol.id.to_string()),
                Some(if connected.is_emulated() {
                    "Emulated".to_string()
                } else {
                    "HIDAPI (direct)".to_string()
                }),
            ),
            None => (None, None, None, None),
        };
        ReportContext {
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
            transport,
        }
    }

    fn filtered<'a>(&self, events: &'a [Event], query: &str) -> Vec<&'a Event> {
        events
            .iter()
            .filter(|event| self.filter.matches(event.level))
            .filter(|event| {
                query.is_empty()
                    || fuzzy_match(query, &event.message)
                    || fuzzy_match(query, &event.source)
                    || fuzzy_match(query, &event.timestamp)
            })
            .collect()
    }
}

impl Render for DiagnosticsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let events = diagnostics::snapshot();
        if self.follow && self.seen != events.len() {
            self.seen = events.len();
            self.scroll.scroll_to_bottom();
        }
        let query = self.search.read(cx).value().trim().to_lowercase();
        let filtered = self.filtered(&events, &query);
        let report = diagnostics::format_report(
            &filtered
                .iter()
                .map(|event| (*event).clone())
                .collect::<Vec<_>>(),
            &self.context(cx),
        );
        let foreground = design::text();
        let muted = design::muted();
        let count = |level: Level| events.iter().filter(|event| event.level == level).count();
        let counts = h_flex()
            .items_center()
            .gap(px(12.))
            .text_size(px(TYPE_SMALL))
            .line_height(relative(1.5))
            .child(div().text_color(design::destructive_foreground()).child(tr(
                "editor:diagnostics.errors",
                &[("count", &count(Level::Error).to_string())],
            )))
            .child(div().text_color(design::warning_foreground()).child(tr(
                "editor:diagnostics.warnings",
                &[("count", &count(Level::Warn).to_string())],
            )))
            .child(div().text_color(muted).child(tr(
                "editor:diagnostics.infoEvents",
                &[("count", &count(Level::Info).to_string())],
            )));
        let severity = h_flex()
            .id("diag-severity-group")
            .role(Role::Group)
            .aria_label(t("editor:diagnostics.severity"))
            .flex_none()
            .items_center()
            .gap(px(2.))
            .p(px(3.))
            .rounded(px(6.))
            .bg(design::accent())
            .children(FILTERS.into_iter().enumerate().map(|(index, filter)| {
                let active = self.filter == filter;
                let label = filter.label();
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
                        this.filter = filter;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .text_size(px(TYPE_SMALL))
                            .text_color(if active { foreground } else { muted })
                            .child(label),
                    )
            }));
        let search = h_flex()
            .flex_1()
            .min_w(px(0.))
            .h(px(44.))
            .px(px(10.))
            .items_center()
            .rounded(px(6.))
            .border_1()
            .border_color(design::input_border())
            .bg(design::field())
            .child(
                Input::new(&self.search)
                    .aria_label(t("editor:diagnostics.search"))
                    .appearance(false)
                    .bordered(false)
                    .focus_bordered(false)
                    .flex_1()
                    .min_w(px(0.))
                    .h_full()
                    .text_size(px(TYPE_SMALL))
                    .text_color(foreground)
                    .font_family(cx.theme().mono_font_family.clone()),
            );
        let controls = h_flex()
            .w_full()
            .items_center()
            .gap(px(8.))
            .child(severity)
            .child(search);
        let rows = if filtered.is_empty() {
            let text = t(if events.is_empty() {
                "editor:diagnostics.empty"
            } else {
                "editor:diagnostics.noMatch"
            });
            v_flex()
                .w_full()
                .min_h(px(120.))
                .p(px(16.))
                .text_size(px(TYPE_SMALL))
                .text_color(muted)
                .child(text)
                .into_any_element()
        } else {
            let last = filtered.len() - 1;
            v_flex()
                .w_full()
                .children(filtered.into_iter().enumerate().map(|(index, event)| {
                    let color = match event.level {
                        Level::Error => design::destructive_foreground(),
                        Level::Warn => design::warning_foreground(),
                        Level::Info => muted,
                    };
                    v_flex()
                        .w_full()
                        .p(px(12.))
                        .gap(px(6.))
                        .when(index < last, |row| {
                            row.border_b_1().border_color(design::border_subtle())
                        })
                        .child(
                            h_flex()
                                .items_center()
                                .flex_wrap()
                                .gap(px(12.))
                                .child(
                                    div()
                                        .text_size(px(TYPE_CAPTION))
                                        .font_family(cx.theme().mono_font_family.clone())
                                        .text_color(muted)
                                        .child(event.timestamp.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(TYPE_CAPTION))
                                        .font_semibold()
                                        .text_color(color)
                                        .child(event.level.label()),
                                ),
                        )
                        .child(
                            div()
                                .w_full()
                                .text_size(px(TYPE_SMALL))
                                .text_color(foreground)
                                .child(format!("[{}] {}", event.source, event.message)),
                        )
                }))
                .into_any_element()
        };
        let log_box = v_flex()
            .id("diagnostics-log-box")
            .role(Role::Log)
            .aria_label(t("editor:diagnostics.log"))
            .flex_1()
            .min_h(px(120.))
            .w_full()
            .overflow_hidden()
            .rounded(px(6.))
            .border_1()
            .border_color(design::border())
            .bg(design::card())
            .child(
                div()
                    .id("diagnostics-log")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(rows)
                    .vertical_scrollbar(&self.scroll),
            );
        let shown = self.filtered(&events, &query).len();
        let count_label = tr(
            "editor:diagnostics.eventCount",
            &[
                ("shown", &shown.to_string()),
                ("count", &events.len().to_string()),
            ],
        );
        let auto_discard = ui::setting_row(
            t("editor:diagnostics.autoDiscard"),
            t("editor:diagnostics.autoDiscardDescription"),
            ui::toggle(
                "debug-auto-discard",
                t("editor:diagnostics.autoDiscard"),
                self.models.settings(cx).debug_auto_discard,
                {
                    let settings = self.models.settings.clone();
                    move |checked, _, cx| {
                        settings.update(cx, |settings, _cx| {
                            settings.debug_auto_discard = checked;
                        });
                    }
                },
            ),
            true,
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
                                    .checked(self.follow)
                                    .accessibility_label(t("editor:diagnostics.follow"))
                                    .on_click(cx.listener(|this, next, _, _| {
                                        this.follow = *next;
                                        if this.follow {
                                            this.seen = diagnostics::snapshot().len();
                                            this.scroll.scroll_to_bottom();
                                        }
                                    })),
                            )
                            .child(
                                div()
                                    .text_size(px(TYPE_SMALL))
                                    .text_color(muted)
                                    .child(t("editor:diagnostics.follow")),
                            ),
                    )
                    .child(
                        icon_button(
                            "diagnostics-jump",
                            AssetIcon::ArrowDownToLine,
                            t("editor:diagnostics.jumpLatest"),
                        )
                        .on_click(cx.listener(|this, _, _, _| {
                            this.follow = true;
                            this.seen = diagnostics::snapshot().len();
                            this.scroll.scroll_to_bottom();
                        })),
                    )
                    .child(
                        labeled_button(
                            "diagnostics-copy",
                            AssetIcon::Copy,
                            t("editor:diagnostics.copy"),
                        )
                        .secondary()
                        .tooltip(t("editor:diagnostics.copyDescription"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let app: &mut App = cx.borrow_mut();
                            app.write_to_clipboard(ClipboardItem::new_string(report.clone()));
                            let _ = this;
                            cx.notify();
                        })),
                    )
                    .child(
                        icon_button(
                            "diagnostics-clear",
                            AssetIcon::Trash,
                            t("editor:diagnostics.clear"),
                        )
                        .on_click(cx.listener(|_, _, _, cx| {
                            diagnostics::clear();
                            cx.notify();
                        })),
                    ),
            );
        v_flex()
            .w_full()
            .h(px(540.))
            .gap(px(12.))
            .px(px(16.))
            .pb(px(16.))
            .child(auto_discard)
            .child(counts)
            .child(controls)
            .child(log_box)
            .child(footer)
    }
}
