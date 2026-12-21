// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Draft recovery chip + popover (DraftRecovery.tsx + useEditorDraft.ts).

use super::profiles_view::profile_identity_key;
use super::*;
use crate::draft;

impl GlacierShell {
    pub(super) fn draft_pending(&self) -> bool {
        self.draft.recovery.is_pending()
    }

    pub(super) fn sync_draft(&mut self) {
        if self.draft.recovery.is_pending() {
            return;
        }
        let value = if self.is_dirty() {
            let draft = draft::EditorDraft {
                version: 1,
                name: self.profiles_panel.selected_preset.clone(),
                peq: self.document.peq.clone(),
            };
            match serde_json::to_string(&draft) {
                Ok(value) => value,
                Err(error) => {
                    if !self.draft.warned {
                        self.draft.warned = true;
                        crate::diagnostics::record(
                            crate::diagnostics::Level::Error,
                            "draft",
                            format!("Failed to serialize editor draft: {error}"),
                        );
                    }
                    return;
                }
            }
        } else {
            "null".to_string()
        };
        if value == self.draft.last_value {
            return;
        }
        match draft::write_value(&value) {
            Ok(()) => {
                self.draft.last_value = value;
                self.draft.warned = false;
            }
            Err(error) => {
                if !self.draft.warned {
                    self.draft.warned = true;
                    crate::diagnostics::record(
                        crate::diagnostics::Level::Error,
                        "draft",
                        error.clone(),
                    );
                    // TS notifies once; the last persisted draft is older
                    // than the editor, so silence would look like recovery.
                    let message = self.tr_args("editor:draft.saveFailed", &[("error", &error)]);
                    self.draft.pending_error = Some(message);
                }
            }
        }
    }

    fn restore_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pending) = self.draft.recovery.pending().cloned() else {
            return;
        };
        self.push_undo_snapshot();
        let normalized =
            glacier_app::sim::normalize_to_caps(pending.peq.clone(), &self.active_caps());
        self.document.peq = normalized;
        let name = if !pending.name.is_empty()
            && profile_identity_key(&pending.name) != profile_identity_key(DEFAULT_PROFILE_NAME)
        {
            pending.name.clone()
        } else {
            self.t("editor:draft.recovered").to_string()
        };
        self.profiles_panel.selected_preset = name.clone();
        self.document.active_band = self
            .document
            .peq
            .filters
            .iter()
            .position(|filter| filter.enabled)
            .unwrap_or(0);
        self.profiles_panel.save_as_open = true;
        self.profiles_panel.name_input.update(cx, |input, cx| {
            input.set_value(name, window, cx);
        });
        self.profiles_panel.search_input.update(cx, |input, cx| {
            input.set_value("", window, cx);
        });
        self.draft.recovery = draft::DraftRecovery::None;
        self.draft.popover_open = false;
        self.draft.last_value.clear();
        self.drag = None;
        self.input_edit = None;
        self.slider_gesture = None;
        self.last_wheel = None;
        self.rebuild_editor_sliders(window, cx);
        self.sync_controls_to_active(window, cx);
        self.sync_preamp_controls(window, cx);
        self.recompute(cx);
        self.show_toast(
            self.t("editor:draft.restoredNotice"),
            ToastKind::Success,
            cx,
        );
        cx.notify();
    }

    fn discard_draft(&mut self, cx: &mut Context<Self>) {
        self.draft.recovery = draft::DraftRecovery::None;
        self.draft.popover_open = false;
        self.draft.last_value.clear();
        self.sync_draft();
        cx.notify();
    }

    pub(super) fn render_draft_chip(&self, cx: &mut Context<Self>) -> AnyElement {
        let invalid = matches!(self.draft.recovery, draft::DraftRecovery::Invalid);
        let pending = self.draft.recovery.is_pending();
        if !pending {
            return div().into_any_element();
        }
        let warning = design::warning_foreground();
        let label = if invalid {
            self.t("editor:draft.pausedUnreadable")
        } else {
            self.t("editor:draft.pausedUnfinished")
        };
        let title = if invalid {
            self.t("editor:draft.discardHint")
        } else {
            self.t("editor:draft.restoreHint")
        };
        let paused = self.t("editor:draft.paused");
        let state = if invalid {
            self.t("editor:draft.unreadable")
        } else {
            self.t("editor:draft.unfinished")
        };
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
            .selected(self.draft.popover_open)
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
                            .text_size(px(12.))
                            .font_semibold()
                            .line_height(relative(1.4))
                            .text_color(design::text())
                            .child(paused),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .line_height(relative(1.4))
                            .text_color(design::text())
                            .child("·"),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .line_height(relative(1.4))
                            .text_color(design::text())
                            .child(state),
                    )
                    .child(
                        Icon::new(AssetIcon::ChevronDown)
                            .with_size(px(13.))
                            .text_color(warning),
                    ),
            );
        let panel_title = if invalid {
            self.t("editor:draft.unreadableTitle")
        } else {
            self.t("editor:draft.restoreTitle")
        };
        let panel_description = if invalid {
            self.t("editor:draft.unreadableDescription")
        } else {
            self.t("editor:draft.description")
        };
        let restore_label = self.t("editor:draft.restore");
        let discard_label = self.t("editor:draft.discard");
        let weak = cx.weak_entity();
        let weak_open = weak.clone();
        let weak_restore = weak.clone();
        let weak_discard = weak.clone();
        let focus_handle = self.draft_popover_focus.clone();
        Popover::new("draft-recovery")
            .open(self.draft.popover_open)
            .on_open_change(move |open, _, cx| {
                let _ = weak_open.update(cx, |app, cx| {
                    app.draft.popover_open = *open;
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
                            .accessibility_label(restore_label.clone())
                            .on_click(move |_, window, cx| {
                                let _ = weak_restore.update(cx, |app, cx| {
                                    app.restore_draft(window, cx);
                                });
                            })
                            .child(restore_label.clone()),
                    );
                }
                let weak_discard = weak_discard.clone();
                buttons = buttons.child(
                    Button::new("draft-discard")
                        .ghost()
                        .h(px(36.))
                        .px(px(12.))
                        .rounded(px(6.))
                        .accessibility_label(discard_label.clone())
                        .on_click(move |_, _, cx| {
                            let _ = weak_discard.update(cx, |app, cx| {
                                app.discard_draft(cx);
                            });
                        })
                        .child(discard_label.clone()),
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
