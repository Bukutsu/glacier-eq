// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Checking for, downloading and installing app updates.

use std::path::PathBuf;

use glacier_platform::clock::Duration;
use gpui_kit::*;

use crate::diagnostics::{Level, record};
use crate::i18n::tr;
use crate::ui::Notice;
use crate::updater::{
    self, AvailableUpdate, UnsupportedReason, UpdateKind, UpdateProgress, UpdateSupport,
};

pub enum State {
    Unsupported(UnsupportedReason),
    Idle,
    Checking,
    UpToDate,
    Available(AvailableUpdate),
    Downloading {
        update: AvailableUpdate,
        progress: UpdateProgress,
        _redraw: Task<()>,
    },
    Ready {
        update: AvailableUpdate,
        file: PathBuf,
    },
    Restarting(AvailableUpdate),
    Failed(String),
}

pub struct Updates {
    pub state: State,
    kind: Option<UpdateKind>,
}

impl EventEmitter<Notice> for Updates {}

impl Updates {
    pub fn new() -> Self {
        let UpdateSupport {
            supported,
            reason,
            kind,
        } = updater::detect_support();
        Self {
            state: if supported {
                State::Idle
            } else {
                State::Unsupported(reason.unwrap_or(UnsupportedReason::Unpackaged))
            },
            kind: kind.filter(|_| supported),
        }
    }

    fn set(&mut self, state: State, cx: &mut Context<Self>) {
        self.state = state;
        cx.notify();
    }

    fn fail(&mut self, what: &str, error: String, cx: &mut Context<Self>) {
        record(Level::Error, "updates", format!("{what} failed: {error}"));
        self.set(State::Failed(error), cx);
    }

    /// `announce` also shows a notice, for the check at startup.
    pub fn check(&mut self, announce: bool, cx: &mut Context<Self>) {
        let Some(kind) = self.kind else {
            return;
        };
        if !matches!(self.state, State::Idle | State::UpToDate | State::Failed(_)) {
            return;
        }
        self.set(State::Checking, cx);
        let check = cx.background_spawn(async move {
            updater::check_for_update(kind, env!("CARGO_PKG_VERSION"))
        });
        cx.spawn(async move |this, cx| {
            let result = check.await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(Some(update)) => {
                    let version = update.version.clone();
                    record(
                        Level::Info,
                        "updates",
                        format!("Update {version} is available"),
                    );
                    if announce {
                        cx.emit(Notice::success(tr(
                            "settings:updates.availableToast",
                            &[("version", &version)],
                        )));
                    }
                    this.set(State::Available(update), cx);
                }
                Ok(None) => this.set(State::UpToDate, cx),
                Err(error) => this.fail("Update check", error, cx),
            });
        })
        .detach();
    }

    pub fn download(&mut self, cx: &mut Context<Self>) {
        let State::Available(update) = &self.state else {
            return;
        };
        let update = update.clone();
        let progress = UpdateProgress::default();
        let download = cx.background_spawn({
            let (update, progress) = (update.clone(), progress.clone());
            async move { updater::download_update(&update, &progress) }
        });
        let redraw = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(120))
                    .await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    return;
                }
            }
        });
        cx.spawn({
            let update = update.clone();
            async move |this, cx| {
                let result = download.await;
                let _ = this.update(cx, |this, cx| match result {
                    Ok(file) => this.set(State::Ready { update, file }, cx),
                    Err(error) => this.fail("Update download", error, cx),
                });
            }
        })
        .detach();
        self.set(
            State::Downloading {
                update,
                progress,
                _redraw: redraw,
            },
            cx,
        );
    }

    /// Replaces the app and restarts it.
    pub fn install(&mut self, cx: &mut Context<Self>) {
        let State::Ready { update, file } = &self.state else {
            return;
        };
        let (update, file) = (update.clone(), file.clone());
        let install = cx.background_spawn({
            let update = update.clone();
            async move { updater::install_update(&file, &update) }
        });
        cx.spawn(async move |this, cx| {
            if let Err(error) = install.await {
                let _ = this.update(cx, |this, cx| this.fail("Update installation", error, cx));
            }
        })
        .detach();
        self.set(State::Restarting(update), cx);
    }
}
