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
use super::window_frame;
use crate::design::{self, TYPE_LABEL, TYPE_SMALL, TYPE_TITLE};
use crate::i18n::{t, tr};
use crate::models::{Link, Models, PULLED_NAME, Profiles};
use crate::ui::{self, small};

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

/// Whether the DAC holds the EQ in the editor, with a color for it.
pub(super) fn connection_status(models: &Models, cx: &App) -> (Hsla, SharedString) {
    let dac = models.dac(cx);
    match dac.link() {
        Link::Reconnecting { .. } => (design::yellow(), t("device:deviceOperations.reconnecting")),
        Link::Connected(connected) => {
            if connected.is_emulated() {
                (design::yellow(), t("device:sidebarDevice.simulation"))
            } else if !connected.has_eq() {
                (design::muted(), t("shell:header.noHardware"))
            } else if let Some(saved) = connected.saved.as_ref() {
                let document = models.doc(cx);
                if document.target().fit(saved) == *document.peq() {
                    (design::green(), t("shell:header.saved"))
                } else {
                    (design::yellow(), t("shell:header.notSaved"))
                }
            } else {
                (design::muted(), t("shell:header.unknown"))
            }
        }
        Link::Offline | Link::Connecting => (design::muted(), t("shell:header.offline")),
    }
}

/// What the user could lose, or None when the EQ is stored or untouched.
fn unsaved_status(models: &Models, cx: &App) -> Option<SharedString> {
    let document = models.doc(cx);
    let stored = models.profiles.read(cx).is_stored(document.name());
    if stored && document.is_dirty() {
        Some(t("library:profilesView.unsavedChanges"))
    } else if !stored && (document.is_dirty() || !Profiles::is_reserved(document.name())) {
        Some(t("library:profilesView.notSaved"))
    } else {
        None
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

    fn render_progress(&self, cx: &App) -> Option<impl IntoElement> {
        let step = self.models.dac(cx).progress()?;
        let (label, fraction) = match step {
            Some(step) => (progress_label(step), Some(step.fraction())),
            None => (t("shell:header.operationProgress"), None),
        };
        Some(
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
                ),
        )
    }

    fn render_draft_chip(&self, cx: &Context<Self>) -> Option<impl IntoElement> {
        let recovery = self.models.editor.read(cx).recovery();
        if !recovery.is_pending() {
            return None;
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
            .rounded(px(design::RADIUS))
            .bg(warning.opacity(0.12))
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
        Some(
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
                            ui::button("draft-restore", t("editor:draft.restore"))
                                .secondary()
                                .on_click(move |_, _, cx| {
                                    let _ = weak_restore.update(cx, |this, cx| {
                                        this.draft_open = false;
                                        this.models
                                            .editor
                                            .update(cx, |editor, cx| editor.restore_draft(cx));
                                    });
                                }),
                        );
                    }
                    let weak_discard = weak_discard.clone();
                    buttons = buttons.child(
                        ui::button("draft-discard", t("editor:draft.discard"))
                            .ghost()
                            .on_click(move |_, _, cx| {
                                let _ = weak_discard.update(cx, |this, cx| {
                                    this.draft_open = false;
                                    this.models
                                        .editor
                                        .update(cx, |editor, cx| editor.discard_draft(cx));
                                });
                            }),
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
                }),
        )
    }
}

impl HeaderView {
    /// Undo, redo, export and the DAC actions, for the pages about an EQ.
    fn render_toolbar(&self, tiny: bool, cx: &Context<Self>) -> Div {
        let dac = self.models.dac(cx);
        let busy = dac.is_busy();
        let locked = self.models.editor.read(cx).is_locked();
        let document = self.models.doc(cx);
        let icon_button = |id: &'static str, key: &str, icon: AssetIcon, enabled: bool| {
            ui::disable_if(
                ui::icon_button(id, icon, t(key)).size(px(design::CONTROL)),
                !enabled || busy || locked,
            )
        };
        let history = h_flex()
            .id("edit-history")
            .role(Role::Group)
            .aria_label(t("shell:header.editHistory"))
            .items_center()
            .child(
                icon_button(
                    "undo",
                    "shell:actions.undo",
                    AssetIcon::Undo2,
                    document.can_undo(),
                )
                .on_click(cx.listener(|this, _, _, cx| actions::undo(&this.models, cx))),
            )
            .child(
                icon_button(
                    "redo",
                    "shell:actions.redo",
                    AssetIcon::Redo2,
                    document.can_redo(),
                )
                .on_click(cx.listener(|this, _, _, cx| actions::redo(&this.models, cx))),
            );
        let export = icon_button("export", "shell:header.export", AssetIcon::Share, true).on_click(
            cx.listener(|this, _, window, cx| actions::export_eq(&this.models, window, cx)),
        );
        let toolbar = h_flex()
            .flex_none()
            .items_center()
            .child(history)
            .child(export);
        let Some(connected) = dac.connected() else {
            return toolbar.child(
                action(
                    "connect-dac",
                    AssetIcon::Link,
                    t("shell:actions.connect"),
                    tiny,
                )
                .primary()
                .ml(px(8.))
                .disabled(busy)
                .on_click(cx.listener(|this, _, window, cx| {
                    ChooseDevice::open(&this.models, window, cx);
                })),
            );
        };
        if !connected.has_eq() {
            return toolbar;
        }
        let read = action(
            "device-read",
            AssetIcon::Download,
            t("shell:header.read"),
            tiny,
        )
        .secondary()
        .ml(px(8.))
        .disabled(busy || locked)
        .on_click(cx.listener(|this, _, window, cx| {
            actions::read_from_dac(&this.models, window, cx);
        }));
        let write = (!dac.saves_automatically(cx)).then(|| {
            action(
                "device-write",
                AssetIcon::Save,
                t("shell:header.write"),
                tiny,
            )
            .primary()
            .ml(px(8.))
            .disabled(busy || locked)
            .on_click(cx.listener(|this, _, window, cx| {
                actions::write_to_dac(&this.models, window, cx);
            }))
        });
        toolbar.child(read).children(write)
    }
}

/// A toolbar button that keeps only its icon where the title needs the room.
fn action(id: &'static str, icon: AssetIcon, label: SharedString, tiny: bool) -> Button {
    if tiny {
        ui::icon_button(id, icon, label)
            .size(px(design::CONTROL))
            .text_color(design::text())
    } else {
        ui::labeled_button(id, icon, label)
    }
}

impl Render for HeaderView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cx = &*cx;
        let about_eq = matches!(self.tab, Tab::Eq | Tab::Tuning | Tab::Profiles);
        // The sidebar shows the DAC's status; small windows have no sidebar.
        let width = window.viewport_size().width;
        let compact = super::is_compact(width);
        let tiny = width < px(480.);
        let status = if compact && about_eq {
            let (color, text) = connection_status(&self.models, cx);
            Some(
                h_flex()
                    .flex_none()
                    .items_center()
                    .gap(px(6.))
                    .child(div().size(px(6.)).rounded_full().bg(color))
                    .children((!tiny).then(|| small(text, design::muted()))),
            )
        } else if self.tab == Tab::Eq {
            unsaved_status(&self.models, cx).map(|text| small(text, design::muted()).flex_none())
        } else {
            None
        };
        let title = window_frame::drag_area("header-title")
            .h_full()
            .min_w(px(0.))
            .flex()
            .items_center()
            .gap(px(10.))
            .child(
                div()
                    .min_w(px(0.))
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(TYPE_TITLE))
                    .font_medium()
                    .text_color(design::text())
                    .child(self.page_title(cx)),
            )
            .children(status);
        h_flex()
            .relative()
            .w_full()
            .h(px(52.))
            .flex_none()
            .items_center()
            .gap(px(10.))
            .pl(px(20.))
            .pr(px(12.))
            .child(title)
            .children(self.render_draft_chip(cx))
            .child(window_frame::drag_area("header-drag").h_full().flex_1())
            .children(about_eq.then(|| self.render_toolbar(tiny, cx)))
            .children(window_frame::controls())
            .children(self.render_progress(cx))
    }
}
