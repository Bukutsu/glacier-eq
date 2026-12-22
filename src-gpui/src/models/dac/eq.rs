// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Reading, writing and resetting the EQ on the DAC.

use glacier_app::editor::Document;
use glacier_core::PEQData;
use glacier_core::device::session::UNVERIFIED_PUSH_WARNING;
use glacier_core::profile_match::{ProfileCandidate, matching_profile_name};
use gpui_kit::*;

use super::{Dac, with_warnings};
use crate::i18n::{t, tr};
use crate::ui::Notice;

/// What the editor calls an EQ that matches no stored profile.
pub const PULLED_NAME: &str = "Pulled from device";

impl Dac {
    /// Whether the EQ can be read or written right now.
    pub fn can_use_eq(&self, cx: &App) -> bool {
        self.connected().is_some_and(super::Connected::has_eq)
            && !self.is_busy()
            && !self.editor.read(cx).has_pending_draft()
    }

    fn document<'a>(&self, cx: &'a App) -> &'a Document {
        self.editor.read(cx).document()
    }

    /// Whether the user has left the editor alone since `revision`, so that
    /// its EQ may be replaced.
    pub(super) fn is_untouched(&self, revision: u64, cx: &App) -> bool {
        self.document(cx).revision() == revision || self.settings.read(cx).debug_auto_discard
    }

    /// The DAC has this EQ now. `replace` also shows it in the editor.
    pub(super) fn take_eq(&mut self, eq: &PEQData, replace: bool, cx: &mut Context<Self>) {
        let document = self.document(cx);
        let fitted = document.target().fit(eq);
        let target = document.target().clone();
        let bank = self
            .connected()
            .and_then(|c| c.bank.map(|bank| c.bank_title(bank)));
        let name = bank.map(|title| title.to_string()).or_else(|| {
            let profiles = self.profiles.read(cx);
            let candidates = profiles.stored().map(|profile| ProfileCandidate {
                name: &profile.name,
                data: &profile.data,
            });
            matching_profile_name(&fitted, candidates, &target.caps, target.protocol)
        });
        if let Some(connected) = self.connected_mut() {
            connected.saved = Some(fitted.clone());
            connected.playing = Some(fitted.clone());
        }
        if replace {
            let name = name.unwrap_or_else(|| PULLED_NAME.to_string());
            self.editor
                .update(cx, |editor, cx| editor.load(&name, &fitted, cx));
        }
    }

    pub fn pull(&mut self, cx: &mut Context<Self>) {
        if !self.can_use_eq(cx) {
            return;
        }
        let revision = self.document(cx).revision();
        self.run(
            true,
            cx,
            async |dac| dac.read_eq().await,
            move |this, result, cx| match result {
                Ok((eq, warnings)) => {
                    let replace = this.is_untouched(revision, cx);
                    this.take_eq(&eq, replace, cx);
                    cx.emit(Notice::success(with_warnings(
                        "device:pullEq.completionWarnings",
                        t("device:pullEq.loadedEqFromDac"),
                        &warnings,
                    )));
                }
                Err(error) => this.fail("device:pullEq.readFailed", error, cx),
            },
        );
    }

    /// Saves the editor's EQ on the DAC, in `bank` if it has banks.
    pub fn push(&mut self, bank: Option<u8>, cx: &mut Context<Self>) {
        if self.can_use_eq(cx) {
            self.save_eq(bank, true, cx);
        }
    }

    /// `announce` is off for the automatic save after live edits.
    pub(super) fn save_eq(&mut self, bank: Option<u8>, announce: bool, cx: &mut Context<Self>) {
        let eq = self.document(cx).peq().clone();
        let sent = eq.clone();
        let skip_verification = self.settings.read(cx).get().skip_push_verification;
        self.run(
            true,
            cx,
            async move |dac| {
                if let Some(bank) = bank {
                    dac.set_write_bank(bank)?;
                }
                let (eq, warnings) = if skip_verification {
                    dac.unverified_push(eq).await?
                } else {
                    dac.persistent_push(eq).await?
                };
                Ok((eq, warnings, dac.save_restarts_device()))
            },
            move |this, result, cx| {
                let (stored, mut warnings, restarts) = match result {
                    Ok(outcome) => outcome,
                    Err(error) if announce => {
                        return this.fail("device:pushEq.writeFailed", error, cx);
                    }
                    Err(error) => {
                        this.skip_live(cx);
                        return this.fail("device:liveApply.liveApplyFailed", error, cx);
                    }
                };
                // The user chose to skip verification; no need to repeat it.
                warnings.retain(|warning| warning != UNVERIFIED_PUSH_WARNING);
                let fitted = this.document(cx).target().fit(&stored);
                if let Some(connected) = this.connected_mut() {
                    connected.saved = Some(fitted.clone());
                    connected.playing = Some(fitted.clone());
                    if bank.is_some() {
                        connected.bank = bank;
                    }
                }
                // Show what was stored, unless the user has moved on.
                this.editor.update(cx, |editor, cx| {
                    let current = *editor.document().peq() == sent;
                    editor.edit(cx, |document| current && document.adopt(&fitted));
                });
                // Saving to a bank the user picked opens that bank.
                let title = this
                    .connected()
                    .zip(bank.filter(|_| announce))
                    .map(|(connected, bank)| connected.bank_title(bank));
                if let Some(title) = title {
                    this.editor
                        .update(cx, |editor, cx| editor.mark_saved(&title, cx));
                }
                let real = this.connected().is_some_and(|c| !c.is_emulated());
                let message = if restarts {
                    this.expect_restart(cx);
                    t("device:pushEq.savedRestarting")
                } else {
                    t("device:pushEq.savedEqToDac")
                };
                if !announce {
                    return;
                }
                if real {
                    this.settings
                        .update(cx, |settings, cx| settings.count_save_to_dac(cx));
                }
                cx.emit(Notice::success(with_warnings(
                    "device:pushEq.completionWarnings",
                    message,
                    &warnings,
                )));
            },
        );
    }

    /// Plays an EQ until the DAC is unplugged, without saving it.
    pub fn play_temporarily(&mut self, name: String, eq: PEQData, cx: &mut Context<Self>) {
        let supported = self
            .connected()
            .is_some_and(|connected| connected.device.profile.caps.supports_ram_apply);
        if !supported || !self.can_use_eq(cx) {
            return;
        }
        self.run(
            true,
            cx,
            async move |dac| dac.apply_ram(eq).await,
            move |this, result, cx| match result {
                Ok((eq, warnings)) => {
                    if let Some(connected) = this.connected_mut() {
                        connected.playing = Some(eq.clone());
                    }
                    this.editor
                        .update(cx, |editor, cx| editor.load(&name, &eq, cx));
                    // Temporary means temporary: no automatic save.
                    this.skip_live(cx);
                    cx.emit(Notice::success(with_warnings(
                        "device:applyProfileToRam.completionWarnings",
                        tr(
                            "device:applyProfileToRam.appliedProfile",
                            &[("name", &name)],
                        ),
                        &warnings,
                    )));
                }
                Err(error) => this.fail("device:applyProfileToRam.applyFailed", error, cx),
            },
        );
    }

    /// Stores a flat EQ on the DAC and shows it.
    pub fn reset_eq(&mut self, cx: &mut Context<Self>) {
        if !self.can_use_eq(cx) {
            return;
        }
        let revision = self.document(cx).revision();
        let bank = self.connected().and_then(|connected| connected.bank);
        self.run(
            true,
            cx,
            async move |dac| {
                if let Some(bank) = bank {
                    dac.set_write_bank(bank)?;
                }
                if dac.reset_eq().await? {
                    return Ok(None);
                }
                Ok(Some(dac.read_eq().await))
            },
            move |this, result, cx| match result {
                Ok(None) => {
                    this.expect_restart(cx);
                    cx.emit(Notice::success(t(
                        "device:deviceOperations.resetRestarting",
                    )));
                }
                Ok(Some(Ok((eq, _)))) => {
                    let replace = this.is_untouched(revision, cx);
                    this.take_eq(&eq, replace, cx);
                    cx.emit(Notice::success(t("device:deviceOperations.resetComplete")));
                }
                Ok(Some(Err(_))) => {
                    cx.emit(Notice::error(t(
                        "device:deviceOperations.resetReadbackFailed",
                    )));
                }
                Err(error) => this.fail("device:resetDeviceEq.resetFailed", error, cx),
            },
        );
    }

    pub fn factory_reset(&mut self, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        let revision = self.document(cx).revision();
        self.run(
            true,
            cx,
            async |dac| {
                dac.factory_reset().await?;
                Ok((glacier_app::controls::read(dac).await, dac.read_eq().await))
            },
            move |this, result, cx| match result {
                Ok((controls, eq)) => {
                    if let (Some(connected), Ok(controls)) = (this.connected_mut(), controls) {
                        connected.controls = controls;
                    }
                    match eq {
                        Ok((eq, _)) => {
                            let replace = this.is_untouched(revision, cx);
                            this.take_eq(&eq, replace, cx);
                            cx.emit(Notice::success(t("device:deviceView.factoryResetComplete")));
                        }
                        Err(error) => cx.emit(Notice::error(tr(
                            "device:deviceView.factoryResetReadFailed",
                            &[("error", &error.to_string())],
                        ))),
                    }
                }
                Err(error) => this.fail("device:deviceView.factoryResetFailed", error, cx),
            },
        );
    }
}
