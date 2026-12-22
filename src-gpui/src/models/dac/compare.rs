// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Hold to compare: the DAC plays the EQ with every filter off until the
//! button is released.

use glacier_core::PEQData;
use gpui_kit::*;

use super::{Connected, Dac};
use crate::i18n::tr;
use crate::ui::Notice;

pub struct Compare {
    /// What to put back.
    playing: PEQData,
    phase: Phase,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// The bypass is on its way to the DAC.
    Starting,
    /// Released before the bypass even arrived.
    Released,
    Held,
    Restoring,
}

impl Dac {
    pub fn is_comparing(&self) -> bool {
        self.connected().is_some_and(|c| c.compare.is_some())
    }

    /// Whether the filters are off right now.
    pub fn is_bypassed(&self) -> bool {
        self.connected()
            .and_then(|connected| connected.compare.as_ref())
            .is_some_and(|compare| compare.phase == Phase::Held)
    }

    pub fn can_compare(&self, cx: &App) -> bool {
        self.connected().is_some_and(|connected| {
            connected.has_eq()
                && connected.device.profile.caps.supports_ram_apply
                && !connected.live_needs_bank()
                && (self.is_live(cx) || connected.saved.is_some())
        }) && !self.editor.read(cx).has_pending_draft()
    }

    pub fn start_compare(&mut self, cx: &mut Context<Self>) {
        if self.is_busy() || !self.can_compare(cx) {
            return;
        }
        let editor = self.editor.read(cx).document();
        let live = self.is_live(cx).then(|| editor.peq().clone());
        let saved = self
            .connected()
            .and_then(|connected| connected.saved.clone());
        let Some(playing) = live.or(saved) else {
            return;
        };
        let mut bypassed = playing.clone();
        for filter in &mut bypassed.filters {
            filter.enabled = false;
        }
        let shown = bypassed.clone();
        let started = self.run(
            false,
            cx,
            async move |dac| dac.live_apply(bypassed).await,
            move |this, result, cx| {
                let Some(compare) = this.compare_mut() else {
                    return;
                };
                let released = compare.phase == Phase::Released;
                compare.phase = Phase::Held;
                if let Err(error) = result {
                    // The bypass may have arrived in part: put the EQ back.
                    this.report_compare(&error, cx);
                    this.restore(cx);
                } else if released {
                    this.restore(cx);
                } else {
                    this.editor
                        .update(cx, |editor, cx| editor.set_preview(Some(shown), cx));
                }
            },
        );
        if let Some(connected) = self.connected_mut().filter(|_| started) {
            connected.compare = Some(Compare {
                playing,
                phase: Phase::Starting,
            });
        }
    }

    /// Safe to call at any time, also when nothing is held.
    pub fn end_compare(&mut self, cx: &mut Context<Self>) {
        let Some(compare) = self.compare_mut() else {
            return;
        };
        match compare.phase {
            Phase::Starting => compare.phase = Phase::Released,
            Phase::Held => self.restore(cx),
            Phase::Released | Phase::Restoring => {}
        }
    }

    fn compare_mut(&mut self) -> Option<&mut Compare> {
        self.connected_mut()?.compare.as_mut()
    }

    fn restore(&mut self, cx: &mut Context<Self>) {
        let Some(compare) = self.compare_mut() else {
            return;
        };
        compare.phase = Phase::Restoring;
        let playing = compare.playing.clone();
        let restored = playing.clone();
        self.editor
            .update(cx, |editor, cx| editor.set_preview(None, cx));
        self.run(
            false,
            cx,
            async move |dac| dac.live_apply(playing).await,
            move |this, result, cx| {
                if let Some(Connected {
                    compare, playing, ..
                }) = this.connected_mut()
                {
                    *compare = None;
                    *playing = result.is_ok().then_some(restored);
                }
                if let Err(error) = result {
                    this.report_compare(&error, cx);
                }
            },
        );
    }

    fn report_compare(&mut self, error: &glacier_core::DeviceError, cx: &mut Context<Self>) {
        let message = tr("shell:compare.failed", &[("error", &error.to_string())]);
        cx.emit(Notice::error(message));
    }
}
