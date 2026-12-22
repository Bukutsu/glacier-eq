// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! DAC settings beyond EQ, and the named EQ banks.

use std::collections::BTreeMap;

use glacier_app::controls::{Applied, ControlId};
use glacier_core::DeviceError;
use glacier_core::device::Controls;
use glacier_platform::dac::Session;
use gpui_kit::*;

use super::Dac;
use crate::diagnostics::{Level, record};
use crate::i18n::{t, tr};
use crate::ui::Notice;

pub(super) async fn read_bank_names(
    dac: &mut Session<'_>,
) -> Result<BTreeMap<u8, String>, DeviceError> {
    let mut names = BTreeMap::new();
    if dac.profile().controls == Some(Controls::Melody) {
        for bank in dac.profile().protocol.user_eq_slots() {
            names.insert(*bank, dac.melody_name(*bank).await?);
        }
    }
    Ok(names)
}

fn failure_key(id: ControlId) -> &'static str {
    match id {
        ControlId::Ja11(_) => "device:ja11Controls.unknownOutcome",
        ControlId::Cayin(_) => "device:cayinControls.unknownOutcome",
        ControlId::MelodyPreset => "device:melodyControls.operationFailed",
        ControlId::DawnVolume | ControlId::DawnLed => "device:dawnProControls.updateFailed",
        _ => "device:deviceView.updateFailed",
    }
}

impl Dac {
    pub fn refresh_controls(&mut self, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        self.run(
            false,
            cx,
            async |dac| glacier_app::controls::read(dac).await,
            |this, result, cx| match result {
                Ok(mut reading) => {
                    if let Some(connected) = this.connected_mut() {
                        // Keep what was set here and cannot be read back.
                        for (id, value) in &connected.controls.values {
                            if !id.is_readable() {
                                reading.values.insert(*id, *value);
                            }
                        }
                        connected.controls = reading;
                    }
                }
                Err(error) => this.fail("device:deviceView.updateFailed", error, cx),
            },
        );
    }

    pub fn set_control(&mut self, id: ControlId, value: i32, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        if id == ControlId::MelodyPreset
            && let Some(connected) = self.connected_mut()
        {
            // Another preset plays from now on, so no bank is open.
            connected.bank = None;
            connected.saved = None;
            connected.playing = None;
            connected.problem = None;
        }
        self.run(
            false,
            cx,
            async move |dac| glacier_app::controls::apply(dac, id, value).await,
            move |this, result, cx| {
                let Some(connected) = this.connected_mut() else {
                    return;
                };
                let controls = &mut connected.controls;
                controls.errors.remove(&id);
                let problem = match result {
                    Ok(Applied::Confirmed(values)) => return controls.values.extend(values),
                    Ok(Applied::Unreadable) => {
                        controls.values.insert(id, value);
                        if id.restarts_dac() {
                            this.expect_restart(cx);
                        }
                        return;
                    }
                    Ok(Applied::Unverified) => {
                        let key = match id {
                            ControlId::Ja11(_) => "device:ja11Controls.unverifiedWrite",
                            _ => "device:cayinControls.unverified",
                        };
                        tr(key, &[("target", &value.to_string())])
                    }
                    Err(error) if error.is_disconnected() => {
                        return this.fail(failure_key(id), error, cx);
                    }
                    Err(error) => {
                        record(Level::Error, "device", format!("{id:?}: {error}"));
                        let (value, error) = (value.to_string(), error.to_string());
                        tr(
                            failure_key(id),
                            &[("target", &value), ("error", &error), ("err", &error)],
                        )
                    }
                };
                // Its value is unknown until the next successful read.
                controls.values.remove(&id);
                controls.errors.insert(id, problem.to_string());
                cx.emit(Notice::error(problem));
            },
        );
    }

    pub fn reset_controls(&mut self, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        self.run(
            false,
            cx,
            async |dac| {
                dac.reset_controls().await?;
                glacier_app::controls::read(dac).await
            },
            |this, result, cx| match result {
                Ok(reading) => {
                    if let Some(connected) = this.connected_mut() {
                        connected.controls = reading;
                    }
                    cx.emit(Notice::success(t("device:deviceView.controlsReset")));
                }
                Err(error) => this.fail("device:deviceView.controlsResetFailed", error, cx),
            },
        );
    }

    /// Opens a bank: the DAC plays it and the editor shows it.
    pub fn open_bank(&mut self, bank: u8, cx: &mut Context<Self>) {
        if !self.can_use_eq(cx) {
            return;
        }
        let revision = self.editor.read(cx).document().revision();
        if let Some(connected) = self.connected_mut() {
            connected.bank = None;
            connected.saved = None;
            connected.playing = None;
            connected.problem = None;
        }
        self.run(
            true,
            cx,
            async move |dac| {
                dac.select_bank(bank).await?;
                dac.read_eq().await
            },
            move |this, result, cx| {
                let error = match result {
                    // Edited meanwhile: keep the edits and leave no bank open,
                    // so that they cannot end up in the wrong one.
                    Ok(_) if !this.is_untouched(revision, cx) => return,
                    Ok((eq, warnings)) => {
                        if !warnings.is_empty() {
                            record(Level::Info, "device", warnings.join("; "));
                        }
                        if let Some(connected) = this.connected_mut() {
                            connected.bank = Some(bank);
                            connected.live_paused = false;
                            if connected.live_needs_bank() {
                                connected
                                    .controls
                                    .values
                                    .insert(ControlId::MelodyPreset, i32::from(bank));
                            }
                        }
                        return this.take_eq(&eq, true, cx);
                    }
                    Err(error) => error,
                };
                let key = "device:melodyControls.operationFailed";
                if let Some(connected) = this.connected_mut() {
                    connected.problem = Some(tr(key, &[("error", &error.to_string())]));
                }
                this.fail(key, error, cx);
            },
        );
    }

    /// Renames a Melody bank. `done` gets the error, if any.
    pub fn rename_bank(
        &mut self,
        bank: u8,
        name: String,
        cx: &mut Context<Self>,
        done: impl FnOnce(Option<String>, &mut App) + 'static,
    ) {
        if self.is_busy() {
            return;
        }
        self.run(
            false,
            cx,
            async move |dac| dac.set_melody_name(bank, &name).await,
            move |this, result, cx| {
                let error = match result {
                    Ok(name) => {
                        if let Some(connected) = this.connected_mut() {
                            connected.bank_names.insert(bank, name);
                        }
                        None
                    }
                    Err(error) => Some(error.to_string()),
                };
                done(error, cx);
            },
        );
    }
}
