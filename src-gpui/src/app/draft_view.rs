// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Draft recovery chip + popover (DraftRecovery.tsx + useEditorDraft.ts).

use super::profiles_view::profile_identity_key;
use super::*;
use crate::draft;

impl GlacierApp {
    pub(super) fn draft_pending(&self) -> bool {
        self.draft_recovery.is_pending()
    }

    pub(super) fn sync_draft(&mut self) {
        if self.draft_recovery.is_pending() {
            return;
        }
        let value = if self.is_dirty() {
            let draft = draft::EditorDraft {
                version: 1,
                name: self.selected_preset.clone(),
                peq: self.peq.clone(),
            };
            match serde_json::to_string(&draft) {
                Ok(value) => value,
                Err(error) => {
                    if !self.draft_warned {
                        self.draft_warned = true;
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
        if value == self.draft_last_value {
            return;
        }
        match draft::write_value(&value) {
            Ok(()) => {
                self.draft_last_value = value;
                self.draft_warned = false;
            }
            Err(error) => {
                if !self.draft_warned {
                    self.draft_warned = true;
                    crate::diagnostics::record(crate::diagnostics::Level::Error, "draft", error);
                }
            }
        }
    }

    fn close_draft_popover(&mut self, cx: &mut Context<Self>) {
        self.draft_popover_open = false;
        cx.notify();
    }

    fn restore_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pending) = self.draft_recovery.pending().cloned() else {
            return;
        };
        self.push_undo_snapshot();
        let normalized =
            crate::sim_device::normalize_to_caps(pending.peq.clone(), &self.active_caps());
        self.peq = normalized;
        let name = if !pending.name.is_empty()
            && profile_identity_key(&pending.name) != profile_identity_key(DEFAULT_PROFILE_NAME)
        {
            pending.name.clone()
        } else {
            self.t("editor:draft.recovered").to_string()
        };
        self.selected_preset = name.clone();
        self.active_band = self
            .peq
            .filters
            .iter()
            .position(|filter| filter.enabled)
            .unwrap_or(0);
        self.save_as_open = true;
        self.profile_name_input.update(cx, |input, cx| {
            input.set_value(name, window, cx);
        });
        self.profile_search_input.update(cx, |input, cx| {
            input.set_value("", window, cx);
        });
        self.draft_recovery = draft::DraftRecovery::None;
        self.draft_popover_open = false;
        self.draft_last_value.clear();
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
        self.draft_recovery = draft::DraftRecovery::None;
        self.draft_popover_open = false;
        self.draft_last_value.clear();
        self.sync_draft();
        cx.notify();
    }

    pub(super) fn render_draft_chip(&self, cx: &mut Context<Self>) -> AnyElement {
        let invalid = matches!(self.draft_recovery, draft::DraftRecovery::Invalid);
        let pending = self.draft_recovery.is_pending();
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
        Button::new("draft-recovery-chip")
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
            .on_click(cx.listener(|this, _, _, cx| {
                this.draft_popover_open = !this.draft_popover_open;
                cx.notify();
            }))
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
            )
            .into_any_element()
    }

    pub(super) fn render_draft_popover(&self, cx: &mut Context<Self>) -> AnyElement {
        if !self.draft_popover_open || !self.draft_recovery.is_pending() {
            return div().into_any_element();
        }
        let invalid = matches!(self.draft_recovery, draft::DraftRecovery::Invalid);
        let title = if invalid {
            self.t("editor:draft.unreadableTitle")
        } else {
            self.t("editor:draft.restoreTitle")
        };
        let description = if invalid {
            self.t("editor:draft.unreadableDescription")
        } else {
            self.t("editor:draft.description")
        };
        let restore_label = self.t("editor:draft.restore");
        let discard_label = self.t("editor:draft.discard");
        let mut buttons = h_flex().items_center().gap(px(8.)).mt(px(12.));
        if !invalid {
            buttons = buttons.child(
                Button::new("draft-restore")
                    .secondary()
                    .h(px(36.))
                    .px(px(12.))
                    .rounded(px(6.))
                    .accessibility_label(restore_label.clone())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.restore_draft(window, cx);
                    }))
                    .child(restore_label),
            );
        }
        buttons = buttons.child(
            Button::new("draft-discard")
                .ghost()
                .h(px(36.))
                .px(px(12.))
                .rounded(px(6.))
                .accessibility_label(discard_label.clone())
                .on_click(cx.listener(|this, _, _, cx| {
                    this.discard_draft(cx);
                }))
                .child(discard_label),
        );
        div()
            .id("draft-backdrop")
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .right(px(0.))
            .bottom(px(0.))
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.close_draft_popover(cx)),
            )
            .child(
                v_flex()
                    .focus_trap("draft-popover", &self.draft_popover_focus)
                    .absolute()
                    .left(px(350.))
                    .top(px(105.))
                    .w(px(300.))
                    .flex_col()
                    .p(px(16.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(design::border_medium())
                    .bg(design::popover())
                    .shadow_md()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .text_size(px(TYPE_LABEL))
                            .font_semibold()
                            .text_color(design::popover_foreground())
                            .child(title),
                    )
                    .child(
                        div()
                            .mt(px(8.))
                            .text_size(px(TYPE_SMALL))
                            .line_height(relative(1.5))
                            .text_color(design::muted())
                            .child(description),
                    )
                    .child(buttons),
            )
            .into_any_element()
    }
}
