// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Software-update card and background check/download/install flow.

use super::*;

impl GlacierShell {
    pub(super) fn check_update_on_launch(&mut self, cx: &mut Context<Self>) {
        if self.update_ui.support.supported {
            self.start_update_check(true, cx);
        }
    }

    pub(super) fn start_update_check(&mut self, announce: bool, cx: &mut Context<Self>) {
        if !self.update_ui.support.supported {
            return;
        }
        match self.update_ui.state {
            updater::UpdateState::Checking
            | updater::UpdateState::Available
            | updater::UpdateState::Downloading { .. }
            | updater::UpdateState::Ready { .. }
            | updater::UpdateState::Restarting { .. } => return,
            _ => {}
        }
        let Some(kind) = self.update_ui.support.kind else {
            return;
        };
        self.update_ui.state = updater::UpdateState::Checking;
        cx.notify();
        self.spawn_background_task(
            cx,
            move || updater::check_for_update(kind, APP_VERSION),
            move |this, result, _window, cx| {
                match result {
                    Ok(Some(update)) => {
                        let version = update.version.clone();
                        this.update_ui.available = Some(update);
                        this.update_ui.state = updater::UpdateState::Available;
                        if announce {
                            let message = this.tr_args(
                                "settings:updates.availableToast",
                                &[("version", &version)],
                            );
                            this.show_toast(message, ToastKind::Success, cx);
                        }
                        crate::diagnostics::record(
                            crate::diagnostics::Level::Info,
                            "updates",
                            format!("Update {version} is available"),
                        );
                    }
                    Ok(None) => {
                        this.update_ui.available = None;
                        this.update_ui.state = updater::UpdateState::UpToDate;
                    }
                    Err(error) => {
                        crate::diagnostics::record(
                            crate::diagnostics::Level::Error,
                            "updates",
                            format!("Update check failed: {error}"),
                        );
                        this.update_ui.state = updater::UpdateState::Error { message: error };
                    }
                }
                cx.notify();
            },
        );
    }

    fn schedule_update_progress_poll(&mut self, cx: &mut Context<Self>) {
        if !matches!(
            self.update_ui.state,
            updater::UpdateState::Downloading { .. }
        ) {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(120))
                .await;
            let _ = this.update(cx, |this, cx| {
                this.refresh_update_download_progress();
                if matches!(
                    this.update_ui.state,
                    updater::UpdateState::Downloading { .. }
                ) {
                    cx.notify();
                    this.schedule_update_progress_poll(cx);
                }
            });
        })
        .detach();
    }

    fn refresh_update_download_progress(&mut self) {
        let (progress, total_known) = self
            .update_ui
            .progress
            .as_ref()
            .map_or((0.0, false), updater::UpdateProgress::percent);
        if let updater::UpdateState::Downloading {
            progress: current,
            total_known: known,
            ..
        } = &mut self.update_ui.state
        {
            *current = progress;
            *known = total_known;
        }
    }

    pub(super) fn download_update(&mut self, cx: &mut Context<Self>) {
        let Some(update) = self.update_ui.available.clone() else {
            return;
        };
        if !matches!(self.update_ui.state, updater::UpdateState::Available) {
            return;
        }
        let version = update.version.clone();
        let progress = updater::UpdateProgress::default();
        self.update_ui.progress = Some(progress.clone());
        self.update_ui.state = updater::UpdateState::Downloading {
            version,
            progress: 0.0,
            total_known: false,
        };
        cx.notify();
        self.schedule_update_progress_poll(cx);
        self.spawn_background_task(
            cx,
            move || updater::download_update(&update, &progress),
            |this, result, _window, cx| {
                this.update_ui.progress = None;
                let version = this
                    .update_ui
                    .available
                    .as_ref()
                    .map(|update| update.version.clone())
                    .unwrap_or_default();
                match result {
                    Ok(path) => {
                        this.update_ui.downloaded_path = Some(path);
                        this.update_ui.state = updater::UpdateState::Ready { version };
                    }
                    Err(error) => {
                        crate::diagnostics::record(
                            crate::diagnostics::Level::Error,
                            "updates",
                            format!("Update download failed: {error}"),
                        );
                        this.update_ui.state = updater::UpdateState::Error { message: error };
                    }
                }
                cx.notify();
            },
        );
    }

    pub(super) fn request_install_update(&mut self, cx: &mut Context<Self>) {
        if self.hardware_busy {
            return;
        }
        let Some(update) = self.update_ui.available.as_ref() else {
            return;
        };
        if !matches!(self.update_ui.state, updater::UpdateState::Ready { .. }) {
            return;
        }
        let version = update.version.clone();
        let message = self.tr_args(
            "settings:updates.restartExplanation",
            &[("version", &version)],
        );
        self.open_confirm(
            ConfirmState {
                title: self.t("settings:updates.restartTitle"),
                message,
                confirm_label: self.t("settings:updates.restart"),
                cancel_label: self.t("settings:common.cancel"),
                danger: false,
                action: ConfirmAction::InstallUpdate,
            },
            cx,
        );
    }

    pub(super) fn install_downloaded_update(&mut self, cx: &mut Context<Self>) {
        if self.hardware_busy {
            return;
        }
        let Some(update) = self.update_ui.available.clone() else {
            return;
        };
        let Some(path) = self.update_ui.downloaded_path.clone() else {
            return;
        };
        let version = update.version.clone();
        self.hardware_busy = true;
        self.update_ui.state = updater::UpdateState::Restarting {
            version: version.clone(),
        };
        cx.notify();
        self.spawn_background_task(
            cx,
            move || updater::install_update(&path, &update),
            move |this, result, _window, cx| {
                if let Err(error) = result {
                    this.hardware_busy = false;
                    crate::diagnostics::record(
                        crate::diagnostics::Level::Error,
                        "updates",
                        format!("Update installation failed: {error}"),
                    );
                    this.update_ui.state = updater::UpdateState::Error { message: error };
                }
                cx.notify();
            },
        );
    }

    pub(super) fn render_update_section(&self, cx: &mut Context<Self>) -> Div {
        let muted = design::muted();
        let title = self.t("settings:updates.title");
        let current_version = APP_VERSION;
        let unsupported_reason = match &self.update_ui.state {
            updater::UpdateState::Unsupported(reason) => Some(*reason),
            _ => None,
        };
        let unsupported = unsupported_reason.is_some();
        let busy = matches!(
            self.update_ui.state,
            updater::UpdateState::Checking
                | updater::UpdateState::Downloading { .. }
                | updater::UpdateState::Restarting { .. }
        );
        let mut error_text = None;
        let description = match &self.update_ui.state {
            updater::UpdateState::Unsupported(reason) => self.t(reason.key()),
            updater::UpdateState::Idle => {
                self.tr_args("settings:updates.idle", &[("version", current_version)])
            }
            updater::UpdateState::Checking => self.t("settings:updates.checking"),
            updater::UpdateState::UpToDate => {
                self.tr_args("settings:updates.upToDate", &[("version", current_version)])
            }
            updater::UpdateState::Available => {
                let version = self
                    .update_ui
                    .available
                    .as_ref()
                    .map(|update| update.version.clone())
                    .unwrap_or_default();
                self.tr_args("settings:updates.available", &[("version", &version)])
            }
            updater::UpdateState::Downloading {
                version,
                progress,
                total_known,
            } => {
                if *total_known {
                    let percent = (progress * 100.0).round().clamp(0.0, 100.0) as i32;
                    let percent_text = percent.to_string();
                    self.tr_args(
                        "settings:updates.downloadingPercent",
                        &[("version", version), ("percent", &percent_text)],
                    )
                } else {
                    self.tr_args("settings:updates.downloading", &[("version", version)])
                }
            }
            updater::UpdateState::Ready { version } => {
                self.tr_args("settings:updates.ready", &[("version", version)])
            }
            updater::UpdateState::Restarting { version } => {
                self.tr_args("settings:updates.restarting", &[("version", version)])
            }
            updater::UpdateState::Error { message } => {
                error_text = Some(message.clone());
                self.tr_args("settings:updates.failed", &[("error", message)])
            }
        };
        let (action_label, action_icon, primary, action_disabled) = match &self.update_ui.state {
            updater::UpdateState::Unsupported(_) => (
                self.t("settings:updates.check"),
                AssetIcon::Lock,
                false,
                true,
            ),
            updater::UpdateState::Checking => (
                self.t("settings:common.checking"),
                AssetIcon::RotateCw,
                false,
                true,
            ),
            updater::UpdateState::UpToDate => (
                self.t("settings:updates.checkAgain"),
                AssetIcon::RotateCw,
                false,
                false,
            ),
            updater::UpdateState::Available => (
                self.t("settings:updates.download"),
                AssetIcon::Download,
                true,
                false,
            ),
            updater::UpdateState::Downloading { .. } | updater::UpdateState::Restarting { .. } => (
                self.t("settings:common.working"),
                AssetIcon::Download,
                true,
                true,
            ),
            updater::UpdateState::Ready { .. } => (
                self.t("settings:updates.restart"),
                AssetIcon::RotateCw,
                true,
                false,
            ),
            updater::UpdateState::Error { .. } => (
                self.t("settings:updates.retry"),
                AssetIcon::RotateCw,
                false,
                false,
            ),
            _ => (
                self.t("settings:updates.check"),
                AssetIcon::RotateCw,
                false,
                busy,
            ),
        };
        let badge = if matches!(
            self.update_ui.state,
            updater::UpdateState::Available | updater::UpdateState::Ready { .. }
        ) {
            Some(self.t("settings:updates.badgeAvailable"))
        } else if unsupported {
            Some(self.t("settings:updates.badgeUnsupported"))
        } else {
            None
        };

        let mut icon_color = muted;
        if matches!(
            self.update_ui.state,
            updater::UpdateState::Available
                | updater::UpdateState::Ready { .. }
                | updater::UpdateState::Downloading { .. }
        ) {
            icon_color = design::ring();
        }
        let mut title_row = h_flex().items_center().gap(px(8.)).child(
            div()
                .text_size(px(TYPE_LABEL))
                .font_weight(FontWeight(500.))
                .line_height(relative(1.35))
                .text_color(if unsupported { muted } else { design::text() })
                .child(title),
        );
        if let Some(badge) = badge {
            title_row = title_row.child(
                div()
                    .flex_none()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(design::input_border())
                    .px(px(8.))
                    .py(px(2.))
                    .text_size(px(TYPE_SMALL))
                    .font_medium()
                    .line_height(relative(1.6))
                    .text_color(muted)
                    .child(badge),
            );
        }
        let info = v_flex()
            .flex_1()
            .min_w(px(0.))
            .gap(px(4.))
            .child(title_row)
            .child(
                div()
                    .text_size(px(TYPE_SMALL))
                    .line_height(relative(1.5))
                    .text_color(if error_text.is_some() {
                        design::destructive_foreground()
                    } else {
                        muted
                    })
                    .child(description),
            );
        let status = match &self.update_ui.state {
            updater::UpdateState::Idle
            | updater::UpdateState::UpToDate
            | updater::UpdateState::Error { .. } => Some(ActionOrCheck::Check),
            updater::UpdateState::Available => Some(ActionOrCheck::Download),
            updater::UpdateState::Ready { .. } => Some(ActionOrCheck::Install),
            _ => None,
        };
        let action_disabled = action_disabled
            || (matches!(self.update_ui.state, updater::UpdateState::Ready { .. })
                && self.hardware_busy);
        let mut action_button = Button::new("update-action")
            .disabled(action_disabled)
            .h(px(36.))
            .px(px(12.))
            .rounded(px(6.))
            .accessibility_label(action_label.clone())
            .on_click(cx.listener(move |this, _, _, cx| match status {
                Some(ActionOrCheck::Check) => this.start_update_check(false, cx),
                Some(ActionOrCheck::Download) => this.download_update(cx),
                Some(ActionOrCheck::Install) => this.request_install_update(cx),
                None => {}
            }))
            .child(
                h_flex()
                    .items_center()
                    .gap(px(8.))
                    .child(Icon::new(action_icon).with_size(px(16.)).text_color(muted))
                    .child(
                        div()
                            .text_size(px(TYPE_LABEL))
                            .font_medium()
                            .child(action_label),
                    ),
            );
        action_button = if primary {
            action_button.primary()
        } else {
            action_button.secondary()
        };
        let mut card = v_flex()
            .w_full()
            .flex_col()
            .rounded(px(10.))
            .border_1()
            .border_color(if unsupported {
                design::border_subtle()
            } else {
                design::border()
            })
            .px(px(16.))
            .child(
                h_flex()
                    .w_full()
                    .min_h(px(76.))
                    .py(px(16.))
                    .gap(px(12.))
                    .items_center()
                    .child(
                        Icon::new(if unsupported {
                            AssetIcon::Lock
                        } else {
                            AssetIcon::Download
                        })
                        .with_size(px(20.))
                        .text_color(icon_color),
                    )
                    .child(info)
                    .child(action_button),
            );
        if let updater::UpdateState::Downloading {
            progress,
            total_known: true,
            ..
        } = &self.update_ui.state
        {
            card = card.child(
                div().w_full().mb(px(14.)).child(
                    gpui_kit::component::progress::Progress::new("update-download-bar")
                        .with_size(Size::Size(px(4.)))
                        .value(progress.clamp(0.0, 1.0) * 100.0)
                        .color(design::ring()),
                ),
            );
        }
        if let updater::UpdateState::Available = self.update_ui.state
            && let Some(update) = &self.update_ui.available
            && let Some(notes) = &update.notes
        {
            card = card.child(
                div()
                    .w_full()
                    .pb(px(14.))
                    .text_size(px(TYPE_SMALL))
                    .line_height(relative(1.5))
                    .text_color(muted)
                    .child(notes.clone()),
            );
        }
        let mut section = v_flex().w_full().flex_col().child(card);
        if !unsupported {
            section = section.child(
                div()
                    .pt(px(8.))
                    .text_size(px(TYPE_SMALL))
                    .line_height(relative(1.4))
                    .text_color(muted)
                    .child(self.t("settings:updates.privacy")),
            );
        }
        section
    }
}

#[derive(Clone, Copy)]
enum ActionOrCheck {
    Check,
    Download,
    Install,
}
