// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! The page title, connection status, device actions and unfinished-work chip.

use glacier_app::draft::DraftRecovery;
use glacier_core::device::Progress;
use gpui_kit::assets::IconName as AssetIcon;
use gpui_kit::base::{Disableable as _, Selectable as _};
use gpui_kit::component::{
    Icon, Sizable as _, StyledExt as _,
    button::{Button, ButtonVariants},
    h_flex,
    popover::Popover,
    progress::Progress as ProgressBar,
    v_flex,
};
use gpui_kit::*;

use super::actions;
use super::choose_device::ChooseDevice;
use crate::design::{self, TYPE_LABEL, TYPE_SMALL, TYPE_TITLE};
use crate::i18n::{t, tr};
use crate::models::{Link, Models, PULLED_NAME};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Eq,
    Tuning,
    Profiles,
    Device,
    Settings,
}

/// The editor EQ name, translated when it came from a DAC.
pub(super) fn eq_title(models: &Models, cx: &App) -> SharedString {
    let name = models.doc(cx).name();
    if name == PULLED_NAME {
        t("library:profiles.pulledFromDac")
    } else {
        name.into()
    }
}

fn connection_status(models: &Models, cx: &App) -> (Hsla, SharedString) {
    let dac = models.dac(cx);
    match dac.link() {
        Link::Reconnecting { .. } => (design::yellow(), t("device:deviceOperations.reconnecting")),
        Link::Connected(connected) => {
            if connected.is_emulated() {
                (design::yellow(), t("shell:header.simulation"))
            } else if !connected.has_eq() {
                (design::muted(), t("shell:header.noHardwareExport"))
            } else if let Some(saved) = connected.saved.as_ref() {
                let document = models.doc(cx);
                if document.target().fit(saved) == *document.peq() {
                    (design::green(), t("shell:header.matches"))
                } else {
                    (design::yellow(), t("shell:header.unwritten"))
                }
            } else {
                (design::muted(), t("shell:header.unknown"))
            }
        }
        Link::Offline | Link::Connecting => (design::muted(), t("shell:header.offline")),
    }
}

fn profile_status(models: &Models, cx: &App) -> SharedString {
    let document = models.doc(cx);
    if !models.profiles.read(cx).is_stored(document.name()) {
        t("shell:header.profileUnsaved")
    } else if document.is_dirty() {
        t("shell:header.profileModified")
    } else {
        t("shell:header.profileSaved")
    }
}

fn progress_label(step: Progress) -> SharedString {
    match step {
        Progress::PreparingRead => t("device:pullEq.preparingEqRead"),
        Progress::ReadingPreamp => t("device:pullEq.readingDevicePreamp"),
        Progress::ReadingBand { index, total } => {
            let (index, total) = ((index + 1).to_string(), total.to_string());
            tr(
                "device:progress.readingBand",
                &[("index", &index), ("total", &total)],
            )
        }
        Progress::ReadComplete => t("device:pullEq.readComplete"),
        Progress::PreparingWrite => t("device:pushEq.preparingEqWrite"),
        Progress::WritingBand { index, total } => {
            let (index, total) = ((index + 1).to_string(), total.to_string());
            tr(
                "device:progress.writingBand",
                &[("index", &index), ("total", &total)],
            )
        }
        Progress::WritingPreamp => t("device:pushEq.writingPreamp"),
        Progress::Saving { restarts: true } => t("device:progress.savingRestarting"),
        Progress::Saving { restarts: false } => t("device:pushEq.savingEqToDac"),
        Progress::WriteComplete => t("device:pushEq.writeComplete"),
        Progress::TemporaryApplied => t("device:applyProfileToRam.temporaryEqApplied"),
    }
}

pub struct HeaderView {
    models: Models,
    tab: Tab,
    draft_open: bool,
    draft_focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl HeaderView {
    pub fn new(models: Models, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let subscriptions = vec![
            cx.observe(&models.editor, |_, _, cx| cx.notify()),
            cx.observe(&models.dac, |_, _, cx| cx.notify()),
            cx.observe(&models.profiles, |_, _, cx| cx.notify()),
            cx.observe(&models.settings, |_, _, cx| cx.notify()),
        ];
        Self {
            models,
            tab: Tab::Eq,
            draft_open: false,
            draft_focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    pub fn set_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        if self.tab != tab {
            self.tab = tab;
            cx.notify();
        }
    }

    fn page_title(&self, cx: &App) -> SharedString {
        match self.tab {
            Tab::Profiles => t("shell:navigation.profiles"),
            Tab::Tuning => t("shell:navigation.tuning"),
            Tab::Device => t("shell:navigation.device"),
            Tab::Settings => t("shell:navigation.settings"),
            Tab::Eq => eq_title(&self.models, cx),
        }
    }

    fn render_progress(&self, cx: &App) -> AnyElement {
        let Some(step) = self.models.dac(cx).progress() else {
            return div().into_any_element();
        };
        let (label, fraction) = match step {
            Some(step) => (progress_label(step), Some(step.fraction())),
            None => (t("shell:header.operationProgress"), None),
        };
        div()
            .id("header-progress")
            .test_support()
            .absolute()
            .bottom(px(0.))
            .left(px(0.))
            .w_full()
            .h(px(2.))
            .child(
                ProgressBar::new("header-progress-inner")
                    .with_size(gpui_kit::component::Size::Size(px(2.)))
                    .value(fraction.map_or(0.0, |fraction| fraction * 100.0))
                    .loading(fraction.is_none())
                    .color(design::primary())
                    .accessibility_label(label),
            )
            .into_any_element()
    }

    fn render_draft_chip(&self, cx: &Context<Self>) -> AnyElement {
        let recovery = self.models.editor.read(cx).recovery();
        if !recovery.is_pending() {
            return div().into_any_element();
        }
        let invalid = matches!(recovery, DraftRecovery::Invalid);
        let warning = design::warning_foreground();
        let label = t(if invalid {
            "editor:draft.pausedUnreadable"
        } else {
            "editor:draft.pausedUnfinished"
        });
        let title = t(if invalid {
            "editor:draft.discardHint"
        } else {
            "editor:draft.restoreHint"
        });
        let state = t(if invalid {
            "editor:draft.unreadable"
        } else {
            "editor:draft.unfinished"
        });
        let chip = Button::new("draft-recovery-chip")
            .ghost()
            .h(px(22.))
            .px(px(8.))
            .rounded(px(6.))
            .border_1()
            .border_color(warning.opacity(0.3))
            .bg(warning.opacity(0.08))
            .flex_none()
            .accessibility_label(label)
            .tooltip(title)
            .selected(self.draft_open)
            .child(
                h_flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        Icon::new(AssetIcon::Lock)
                            .with_size(px(13.))
                            .text_color(warning),
                    )
                    .child(
                        div()
                            .text_size(px(TYPE_SMALL))
                            .font_semibold()
                            .child(t("editor:draft.paused")),
                    )
                    .child(div().text_size(px(TYPE_SMALL)).child("·"))
                    .child(div().text_size(px(TYPE_SMALL)).child(state))
                    .child(
                        Icon::new(AssetIcon::ChevronDown)
                            .with_size(px(13.))
                            .text_color(warning),
                    ),
            );
        let panel_title = t(if invalid {
            "editor:draft.unreadableTitle"
        } else {
            "editor:draft.restoreTitle"
        });
        let panel_description = t(if invalid {
            "editor:draft.unreadableDescription"
        } else {
            "editor:draft.description"
        });
        let weak = cx.entity().downgrade();
        let weak_open = weak.clone();
        let weak_restore = weak.clone();
        let weak_discard = weak.clone();
        let focus_handle = self.draft_focus.clone();
        Popover::new("draft-recovery")
            .open(self.draft_open)
            .on_open_change(move |open, _, cx| {
                let _ = weak_open.update(cx, |this, cx| {
                    this.draft_open = *open;
                    cx.notify();
                });
            })
            .track_focus(&focus_handle)
            .offset(px(8.))
            .trigger(chip)
            .content(move |_, _, _| {
                let mut buttons = h_flex().items_center().gap(px(8.)).mt(px(12.));
                if !invalid {
                    let weak_restore = weak_restore.clone();
                    buttons = buttons.child(
                        Button::new("draft-restore")
                            .secondary()
                            .h(px(36.))
                            .px(px(12.))
                            .rounded(px(6.))
                            .accessibility_label(t("editor:draft.restore"))
                            .on_click(move |_, _, cx| {
                                let _ = weak_restore.update(cx, |this, cx| {
                                    this.draft_open = false;
                                    this.models
                                        .editor
                                        .update(cx, |editor, cx| editor.restore_draft(cx));
                                });
                            })
                            .child(t("editor:draft.restore")),
                    );
                }
                let weak_discard = weak_discard.clone();
                buttons = buttons.child(
                    Button::new("draft-discard")
                        .ghost()
                        .h(px(36.))
                        .px(px(12.))
                        .rounded(px(6.))
                        .accessibility_label(t("editor:draft.discard"))
                        .on_click(move |_, _, cx| {
                            let _ = weak_discard.update(cx, |this, cx| {
                                this.draft_open = false;
                                this.models
                                    .editor
                                    .update(cx, |editor, cx| editor.discard_draft(cx));
                            });
                        })
                        .child(t("editor:draft.discard")),
                );
                v_flex()
                    .w(px(276.))
                    .track_focus(&focus_handle)
                    .child(
                        div()
                            .text_size(px(TYPE_LABEL))
                            .font_semibold()
                            .text_color(design::popover_foreground())
                            .child(panel_title.clone()),
                    )
                    .child(
                        div()
                            .mt(px(8.))
                            .text_size(px(TYPE_SMALL))
                            .line_height(relative(1.5))
                            .text_color(design::muted())
                            .child(panel_description.clone()),
                    )
                    .child(buttons)
            })
            .into_any_element()
    }
}

impl Render for HeaderView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let models = self.models.clone();
        let dac = self.models.dac(cx);
        let connected = dac.connected();
        let busy = dac.is_busy();
        let locked = self.models.editor.read(cx).is_locked();
        let document = self.models.doc(cx);
        let foreground = design::text();
        let muted = design::muted();
        let (status_color, status_text) = connection_status(&models, cx);
        let can_undo = document.can_undo() && !busy && !locked;
        let can_redo = document.can_redo() && !busy && !locked;
        let icon_button =
            |id: &'static str, label: SharedString, icon: AssetIcon, enabled: bool| {
                Button::new(id)
                    .ghost()
                    .disabled(!enabled)
                    .h(px(36.))
                    .w(px(36.))
                    .p(px(0.))
                    .rounded(px(6.))
                    .accessibility_label(label.clone())
                    .tooltip(label)
                    .child(Icon::new(icon).with_size(px(18.)).text_color(if enabled {
                        foreground.opacity(0.78)
                    } else {
                        muted.opacity(0.45)
                    }))
            };
        let mut toolbar = h_flex()
            .items_center()
            .gap(px(8.))
            .child(
                h_flex()
                    .id("edit-history")
                    .role(Role::Group)
                    .aria_label(t("shell:header.editHistory"))
                    .items_center()
                    .gap(px(4.))
                    .child(
                        icon_button("undo", t("shell:actions.undo"), AssetIcon::Undo2, can_undo)
                            .on_click(
                                cx.listener(|this, _, _, cx| actions::undo(&this.models, cx)),
                            ),
                    )
                    .child(
                        icon_button("redo", t("shell:actions.redo"), AssetIcon::Redo2, can_redo)
                            .on_click(
                                cx.listener(|this, _, _, cx| actions::redo(&this.models, cx)),
                            ),
                    ),
            )
            .child(
                icon_button(
                    "export",
                    t("shell:header.export"),
                    AssetIcon::Download,
                    !busy && !locked,
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    actions::export_eq(&this.models, window, cx);
                })),
            );
        // The Device page owns connecting and disconnecting.
        if self.tab == Tab::Device {
        } else if let Some(connected) = connected {
            if connected.has_eq() {
                toolbar = toolbar.child(
                    Button::new("device-read")
                        .secondary()
                        .h(px(36.))
                        .px(px(12.))
                        .rounded(px(6.))
                        .disabled(busy || locked)
                        .accessibility_label(t("shell:header.read"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            actions::read_from_dac(&this.models, window, cx);
                        }))
                        .child(t("shell:header.read")),
                );
                if !dac.saves_automatically(cx) {
                    toolbar = toolbar.child(
                        Button::new("device-write")
                            .primary()
                            .h(px(36.))
                            .px(px(12.))
                            .rounded(px(6.))
                            .disabled(busy || locked)
                            .accessibility_label(t("shell:header.write"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                actions::write_to_dac(&this.models, window, cx);
                            }))
                            .child(t("shell:header.write")),
                    );
                }
            }
            toolbar = toolbar.child(
                Button::new("disconnect-dac")
                    .ghost()
                    .disabled(busy)
                    .h(px(36.))
                    .px(px(12.))
                    .rounded(px(6.))
                    .accessibility_label(t("shell:actions.disconnect"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.models.dac.update(cx, |dac, cx| dac.disconnect(cx));
                    }))
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                Icon::new(AssetIcon::Unlink)
                                    .with_size(px(16.))
                                    .text_color(foreground),
                            )
                            .child(
                                div()
                                    .text_size(px(TYPE_LABEL))
                                    .font_medium()
                                    .child(t("shell:actions.disconnect")),
                            ),
                    ),
            );
        } else {
            toolbar = toolbar.child(
                Button::new("connect-dac")
                    .primary()
                    .disabled(busy)
                    .h(px(36.))
                    .px(px(12.))
                    .rounded(px(6.))
                    .accessibility_label(t("shell:actions.connect"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        ChooseDevice::open(&this.models, window, cx);
                    }))
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(8.))
                            .child(Icon::new(AssetIcon::Link).with_size(px(16.)))
                            .child(
                                div()
                                    .text_size(px(TYPE_LABEL))
                                    .font_medium()
                                    .child(t("shell:actions.connect")),
                            ),
                    ),
            );
        }
        let is_reconnecting = matches!(dac.link(), Link::Reconnecting { .. });
        let is_connected = connected.is_some();
        let status_row = h_flex()
            .items_center()
            .gap(px(8.))
            .child(
                h_flex()
                    .min_w(px(0.))
                    .items_center()
                    .gap(px(6.))
                    .child(
                        Icon::new(if is_reconnecting {
                            AssetIcon::RotateCw
                        } else if is_connected {
                            AssetIcon::Link
                        } else {
                            AssetIcon::Unlink
                        })
                        .with_size(px(13.))
                        .flex_none()
                        .text_color(status_color),
                    )
                    .child(
                        div()
                            .min_w(px(0.))
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(TYPE_SMALL))
                            .line_height(relative(1.4))
                            .text_color(status_color)
                            .child(status_text),
                    ),
            )
            .child(
                h_flex()
                    .min_w(px(0.))
                    .items_center()
                    .gap(px(8.))
                    .child(div().text_size(px(TYPE_SMALL)).text_color(muted).child("·"))
                    .child(
                        div()
                            .min_w(px(0.))
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(TYPE_SMALL))
                            .line_height(relative(1.4))
                            .text_color(muted)
                            .child(profile_status(&models, cx)),
                    ),
            )
            .child(self.render_draft_chip(cx));
        v_flex()
            .relative()
            .w_full()
            .flex_none()
            .child(
                h_flex()
                    .w_full()
                    .h(px(76.))
                    .flex_shrink_0()
                    .items_center()
                    .justify_between()
                    .gap(px(16.))
                    .pb(px(16.))
                    .border_b_1()
                    .border_color(design::border())
                    .child(
                        v_flex()
                            .min_w(px(0.))
                            .gap(px(6.))
                            .child(
                                div()
                                    .text_size(px(TYPE_TITLE))
                                    .font_semibold()
                                    .line_height(relative(1.25))
                                    .text_color(foreground)
                                    .child(self.page_title(cx)),
                            )
                            .child(status_row),
                    )
                    .child(toolbar),
            )
            .child(self.render_progress(cx))
    }
}
