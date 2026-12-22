// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Live apply: the DAC follows the editor while the user edits.

use glacier_app::live::{LiveStep, next_step};
use glacier_platform::clock::Duration;
use gpui_kit::*;

use super::{Connected, Dac};
use crate::i18n::tr;
use crate::ui::Notice;

/// Long enough to skip most of a drag, short enough to feel immediate.
const APPLY_DELAY: Duration = Duration::from_millis(100);
/// Flash wears out, so saving waits until the user pauses.
const SAVE_DELAY: Duration = Duration::from_millis(3_000);

impl Dac {
    /// Whether edits are being sent to the DAC as they are made.
    pub fn is_live(&self, cx: &App) -> bool {
        let Some(connected) = self.connected() else {
            return false;
        };
        let possible = connected.has_eq()
            && connected.device.profile.caps.supports_ram_apply
            && !self.editor.read(cx).has_pending_draft();
        possible
            && if connected.live_needs_bank() {
                connected.bank.is_some() && !connected.live_paused
            } else {
                self.settings.read(cx).get().live_apply
            }
    }

    /// Whether live edits are also saved, so that no Write button is needed.
    pub fn saves_automatically(&self, cx: &App) -> bool {
        self.is_live(cx) && self.connected().is_some_and(|c| !c.live_needs_bank())
    }

    /// Whether unplugging the DAC now would lose what the editor shows.
    pub fn has_unsaved_eq(&self, cx: &App) -> bool {
        let document = self.editor.read(cx).document();
        match self
            .connected()
            .and_then(|connected| connected.saved.as_ref())
        {
            Some(saved) => saved != document.peq(),
            None => document.is_dirty(),
        }
    }

    fn live_step(&self, cx: &App) -> LiveStep {
        let Some(connected) = self.connected().filter(|_| self.is_live(cx)) else {
            return LiveStep::Idle;
        };
        let document = self.editor.read(cx).document();
        // Without a known DAC state, only a real edit may overwrite it.
        let unknown = connected.saved.is_none() && !document.is_dirty();
        if unknown || connected.live_skips == Some(document.revision()) {
            return LiveStep::Idle;
        }
        next_step(
            document.peq(),
            connected.playing.as_ref(),
            connected.saved.as_ref(),
            !connected.live_needs_bank(),
        )
    }

    /// Leaves the current EQ alone until the user changes it.
    pub(super) fn skip_live(&mut self, cx: &App) {
        let revision = self.editor.read(cx).document().revision();
        if let Some(connected) = self.connected_mut() {
            connected.live_skips = Some(revision);
        }
    }

    /// Decides the next step after any change. Replacing the task restarts the
    /// wait, so a stream of edits becomes one write. Whatever is running calls
    /// this again when it ends.
    pub(super) fn schedule_live(&mut self, cx: &mut Context<Self>) {
        self.live = None;
        if self.is_busy() {
            return;
        }
        let delay = match self.live_step(cx) {
            LiveStep::Idle => return,
            LiveStep::Apply => APPLY_DELAY,
            LiveStep::Save => SAVE_DELAY,
        };
        self.live = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let _ = this.update(cx, |this, cx| {
                if this.is_busy() {
                    return;
                }
                match this.live_step(cx) {
                    LiveStep::Idle => {}
                    LiveStep::Apply => this.apply_live(cx),
                    LiveStep::Save => {
                        let bank = this.connected().and_then(|connected| connected.bank);
                        this.save_eq(bank, false, cx);
                    }
                }
            });
        }));
    }

    fn apply_live(&mut self, cx: &mut Context<Self>) {
        let Some(connected) = self.connected() else {
            return;
        };
        let bank = connected.bank.filter(|_| connected.live_needs_bank());
        let eq = self.editor.read(cx).document().peq().clone();
        let sent = eq.clone();
        self.run(
            false,
            cx,
            async move |dac| {
                if let Some(bank) = bank {
                    dac.set_write_bank(bank)?;
                }
                dac.live_apply(eq).await
            },
            move |this, result, cx| {
                let error = match result {
                    Ok(_) => {
                        if let Some(connected) = this.connected_mut() {
                            connected.playing = Some(sent);
                        }
                        return;
                    }
                    Err(error) => error,
                };
                this.skip_live(cx);
                if bank.is_none() {
                    return this.fail("device:liveApply.liveApplyFailed", error, cx);
                }
                let message = tr(
                    "device:melodyControls.operationFailed",
                    &[("error", &error.to_string())],
                );
                if let Some(connected) = this.connected_mut() {
                    connected.live_paused = true;
                    connected.problem = Some(message.clone());
                }
                cx.emit(Notice::error(message));
            },
        );
    }
}

impl Dac {
    /// Turns live editing of the open Melody bank off or back on.
    pub fn pause_live(&mut self, paused: bool, cx: &mut Context<Self>) {
        if let Some(connected) = self.connected_mut() {
            connected.live_paused = paused;
            connected.problem = None;
        }
        self.schedule_live(cx);
        cx.notify();
    }
}

impl Connected {
    pub fn is_live_paused(&self) -> bool {
        self.live_paused
    }

    /// Melody plays what is in the open bank, so live edits go there and only
    /// the user decides to save them.
    pub fn live_needs_bank(&self) -> bool {
        self.family() == Some(glacier_core::device::Controls::Melody)
    }
}
