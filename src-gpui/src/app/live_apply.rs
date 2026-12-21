// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Live preview to the DAC RAM, ported from `useLiveApply.ts`.

use super::*;

impl GlacierShell {
    pub(super) fn melody_experimental(&self) -> bool {
        if !self.connection.connected {
            return false;
        }
        let Some(device) = self.selected_sim_device() else {
            return false;
        };
        device.controls == Some(glacier_core::device::Controls::Melody)
            && device.profile_name == "SNOWSKY Melody"
            && device.user_eq_slots.len() > 1
            && device.capabilities.supports_ram_apply
    }

    pub(super) fn melody_banks_available(&self) -> bool {
        if !self.connection.connected {
            return false;
        }
        self.selected_sim_device()
            .is_some_and(|device| device.user_eq_slots.len() > 1)
    }

    pub(super) fn unsaved_on_dac(&self) -> bool {
        self.device_panel
            .last_pushed_peq
            .as_ref()
            .map_or_else(|| self.is_dirty(), |pushed| *pushed != self.document.peq)
    }

    /// Returns `(is_melody_preview, melody_bank)` when live apply is active.
    pub(super) fn live_apply_active_scope(&self) -> Option<(bool, Option<u8>)> {
        if !self.connection.connected || self.draft_pending() {
            return None;
        }
        let caps = self.active_caps();
        if !caps.supports_ram_apply || !self.sim_hardware_eq() {
            return None;
        }
        if self.melody_experimental() {
            if self.melody_ui.live_enabled
                && self.melody_ui.bank.is_some()
                && !self.melody_ui.switching
            {
                return Some((true, self.melody_ui.bank));
            }
            return None;
        }
        if self.settings.live_apply {
            Some((false, None))
        } else {
            None
        }
    }

    pub(super) fn stop_live_apply(&mut self) {
        self.live_apply.generation = self.live_apply.generation.wrapping_add(1);
        self.live_apply.seq = self.live_apply.seq.wrapping_add(1);
        self.live_apply.save_seq = self.live_apply.save_seq.wrapping_add(1);
        self.live_apply.again = false;
        self.live_apply.diverged = false;
    }

    pub(super) fn pause_live_apply_for_operation(&mut self) {
        self.stop_live_apply();
    }

    pub(super) fn schedule_live_apply(&mut self, cx: &mut Context<Self>) {
        if self.live_apply_active_scope().is_none() {
            self.live_apply.seq = self.live_apply.seq.wrapping_add(1);
            self.live_apply.save_seq = self.live_apply.save_seq.wrapping_add(1);
            self.live_apply.again = false;
            return;
        }
        self.live_apply.save_seq = self.live_apply.save_seq.wrapping_add(1);
        self.schedule_live_apply_delay(100, cx);
    }

    pub(super) fn schedule_live_apply_delay(&mut self, delay_ms: u64, cx: &mut Context<Self>) {
        self.live_apply.seq = self.live_apply.seq.wrapping_add(1);
        let seq = self.live_apply.seq;
        let generation = self.live_apply.generation;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(delay_ms))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.live_apply.seq == seq && this.live_apply.generation == generation {
                    this.flush_live_apply(cx);
                }
            });
        })
        .detach();
    }

    fn compare_playing(&self) -> Option<PEQData> {
        if self.live_apply_active_scope().is_some() {
            Some(self.document.peq.clone())
        } else {
            self.device_panel.last_pushed_peq.clone()
        }
    }

    pub(super) fn can_compare(&self) -> bool {
        if !self.connection.connected || self.draft_pending() {
            return false;
        }
        let Some(record) = self
            .device_panel
            .selected_device
            .as_deref()
            .and_then(|path| self.device_record_by_path(path))
        else {
            return false;
        };
        record.hardware_eq
            && self.active_caps().supports_ram_apply
            && !self.melody_experimental()
            && self.compare_playing().is_some()
    }

    fn enter_compare_held(
        &mut self,
        playing: PEQData,
        bypassed: PEQData,
        was_live_active: bool,
        generation: u64,
        cx: &mut Context<Self>,
    ) {
        let level = self.settings.graph_view_mode() == "level";
        let sample_rate = self.active_caps().dsp_sample_rate;
        let model = self.active_response_model();
        if let Ok(curve) = compute_response_curve(&bypassed, level, sample_rate, model) {
            self.document.curve = curve;
        }
        if let Ok(curves) = compute_band_responses(&bypassed, sample_rate, model) {
            self.document.band_curves = curves;
        }
        self.compare_held = Some(CompareHeld {
            playing,
            generation,
            was_live_active,
        });
        self.hardware_busy = true;
        cx.notify();
    }

    pub(super) fn start_compare(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.compare_held.is_some()
            || self.compare_pending_end
            || self.hardware_busy
            || self.draft_pending()
            || !self.can_compare()
        {
            return;
        }
        let Some(playing) = self.compare_playing() else {
            return;
        };
        let scope = self.live_apply_active_scope();
        let was_live_active = scope.is_some();
        if was_live_active {
            self.pause_live_apply_for_operation();
        }
        let mut bypassed = playing.clone();
        for filter in &mut bypassed.filters {
            filter.enabled = false;
        }
        let bypassed = self.normalize_active_peq(&bypassed);
        let generation = self.connection.generation;
        let real = self.selected_real_device_index().is_some();
        self.compare_starting = true;
        if real {
            let Some(identity) = self.selected_real_identity() else {
                self.compare_starting = false;
                if was_live_active {
                    self.schedule_live_apply(cx);
                }
                return;
            };
            let identity_done = identity.clone();
            let melody_slot =
                scope.and_then(|(is_melody, bank)| if is_melody { bank } else { None });
            let bypassed_write = bypassed.clone();
            let started = self.spawn_hardware_task(
                cx,
                move || async move {
                    crate::hardware::live_apply(&identity, bypassed_write, melody_slot).await
                },
                move |this, result, window, cx| {
                    if !this.is_current_real(&identity_done, generation) {
                        return;
                    }
                    this.compare_starting = false;
                    match result {
                        Ok(_) => {
                            this.enter_compare_held(
                                playing,
                                bypassed,
                                was_live_active,
                                generation,
                                cx,
                            );
                            if this.compare_pending_end {
                                this.compare_pending_end = false;
                                this.end_compare(window, cx);
                            }
                        }
                        Err(error) => {
                            this.compare_pending_end = false;
                            if was_live_active && this.live_apply_active_scope().is_some() {
                                this.schedule_live_apply(cx);
                            }
                            let message =
                                this.tr_args("shell:compare.failed", &[("error", &error)]);
                            this.show_toast(message, ToastKind::Error, cx);
                        }
                    }
                },
            );
            if !started && was_live_active {
                self.schedule_live_apply(cx);
            }
            return;
        }
        let Some(index) = self.selected_sim_device_index() else {
            self.compare_starting = false;
            if was_live_active {
                self.schedule_live_apply(cx);
            }
            return;
        };
        if let Some(device) = self.device_panel.sim_devices.get_mut(index) {
            device.live_apply(&bypassed);
        }
        self.compare_starting = false;
        self.enter_compare_held(playing, bypassed, was_live_active, generation, cx);
    }

    pub(super) fn end_compare(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(held) = self.compare_held.take() else {
            // Only a hold whose start is still in flight needs a deferred
            // end; a stray release must not wedge future holds.
            if self.compare_starting {
                self.compare_pending_end = true;
            }
            return;
        };
        self.hardware_busy = false;
        self.recompute(cx);
        let restore = self.normalize_active_peq(&held.playing);
        let generation = held.generation;
        let was_live_active = held.was_live_active;
        let real = self.selected_real_device_index().is_some();
        if real {
            let Some(identity) = self.selected_real_identity() else {
                return;
            };
            let identity_done = identity.clone();
            let scope = self.live_apply_active_scope();
            let melody_slot =
                scope.and_then(|(is_melody, bank)| if is_melody { bank } else { None });
            let started = self.spawn_hardware_task(
                cx,
                move || async move {
                    crate::hardware::live_apply(&identity, restore, melody_slot).await
                },
                move |this, result, _window, cx| {
                    if !this.is_current_real(&identity_done, generation) {
                        return;
                    }
                    if let Err(error) = result {
                        let message = this.tr_args("shell:compare.failed", &[("error", &error)]);
                        this.show_toast(message, ToastKind::Error, cx);
                    }
                    if was_live_active && this.live_apply_active_scope().is_some() {
                        this.schedule_live_apply(cx);
                    }
                    cx.notify();
                },
            );
            if !started && was_live_active {
                self.schedule_live_apply(cx);
            }
            return;
        }
        if let Some(index) = self.selected_sim_device_index()
            && let Some(device) = self.device_panel.sim_devices.get_mut(index)
        {
            device.live_apply(&restore);
        }
        if was_live_active && self.live_apply_active_scope().is_some() {
            self.schedule_live_apply(cx);
        }
        cx.notify();
    }

    fn flush_live_apply(&mut self, cx: &mut Context<Self>) {
        let Some(scope) = self.live_apply_active_scope() else {
            return;
        };
        if self.live_apply.running {
            self.live_apply.again = true;
            return;
        }
        if self.hardware_busy || self.draft_pending() || !self.connection.connected {
            self.schedule_live_apply_delay(250, cx);
            return;
        }
        let unsaved = self.unsaved_on_dac();
        if !unsaved && !self.live_apply.diverged {
            return;
        }
        let peq = self.document.peq.clone();
        let sent_snapshot = peq.clone();
        let generation = self.live_apply.generation;
        let real = self.selected_real_device_index().is_some();
        let (is_melody, bank) = scope;
        let auto_save = !is_melody && real;
        self.live_apply.running = true;
        self.live_apply.again = false;
        if real {
            let Some(identity) = self.selected_real_identity() else {
                self.live_apply.running = false;
                return;
            };
            let connection_generation = self.connection.generation;
            let identity_for_done = identity.clone();
            let melody_slot = if is_melody { bank } else { None };
            let started =
                self.spawn_hardware_task(
                    cx,
                    move || async move {
                        crate::hardware::live_apply(&identity, peq, melody_slot).await
                    },
                    move |this, result, window, cx| {
                        if !this.is_current_real(&identity_for_done, connection_generation) {
                            this.live_apply.running = false;
                            return;
                        }
                        this.finish_live_apply(
                            result,
                            generation,
                            unsaved,
                            auto_save,
                            scope,
                            sent_snapshot,
                            Some(window),
                            cx,
                        );
                    },
                );
            if !started {
                self.live_apply.running = false;
                self.schedule_live_apply_delay(250, cx);
            }
            return;
        }
        let Some(index) = self.selected_sim_device_index() else {
            self.live_apply.running = false;
            return;
        };
        let result = if let Some(device) = self.device_panel.sim_devices.get_mut(index) {
            Ok((device.live_apply(&peq), Vec::new()))
        } else {
            Err("Simulated device is no longer available".to_string())
        };
        self.finish_live_apply(
            result,
            generation,
            unsaved,
            false,
            scope,
            sent_snapshot,
            None,
            cx,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_live_apply(
        &mut self,
        result: Result<(PEQData, Vec<String>), String>,
        generation: u64,
        _unsaved: bool,
        auto_save: bool,
        scope: (bool, Option<u8>),
        sent_snapshot: PEQData,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        self.live_apply.running = false;
        if self.live_apply.again {
            self.live_apply.again = false;
            self.schedule_live_apply_delay(250, cx);
        }
        if generation != self.live_apply.generation {
            return;
        }
        let still_active = self.live_apply_active_scope() == Some(scope);
        if !still_active {
            return;
        }
        match result {
            Ok((committed, warnings)) => {
                if !warnings.is_empty() {
                    crate::diagnostics::record(
                        crate::diagnostics::Level::Info,
                        "device",
                        format!("Live apply warnings: {}", warnings.join("; ")),
                    );
                }
                let _ = committed;
                let editor_drifted = self.document.peq != sent_snapshot;
                let still_unsaved = self.unsaved_on_dac();
                self.live_apply.diverged = editor_drifted || still_unsaved;
                if editor_drifted {
                    self.schedule_live_apply_delay(100, cx);
                }
                if auto_save && still_unsaved {
                    self.schedule_live_save(cx);
                }
            }
            Err(error) => {
                if scope.0 {
                    self.melody_ui.live_enabled = false;
                    let message = self.tr_args(
                        "device:melodyControls.operationFailed",
                        &[("error", &error)],
                    );
                    self.melody_ui.error = Some(message.to_string());
                    self.show_toast(message, ToastKind::Error, cx);
                } else {
                    if let Some(window) = window {
                        self.handle_hardware_failure(
                            "device:liveApply.liveApplyFailed",
                            "device:liveApply.liveApplyFailed",
                            error,
                            window,
                            cx,
                        );
                    } else {
                        let message = self.tr_args(
                            "device:liveApply.liveApplyFailed",
                            &[("error", &error), ("err", &error)],
                        );
                        self.show_toast(message, ToastKind::Error, cx);
                    }
                }
            }
        }
    }

    fn schedule_live_save(&mut self, cx: &mut Context<Self>) {
        self.live_apply.save_seq = self.live_apply.save_seq.wrapping_add(1);
        let seq = self.live_apply.save_seq;
        let generation = self.live_apply.generation;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(3000))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.live_apply.save_seq == seq && this.live_apply.generation == generation {
                    this.flush_live_save(cx);
                }
            });
        })
        .detach();
    }

    fn flush_live_save(&mut self, cx: &mut Context<Self>) {
        if !self.connection.connected
            || self.draft_pending()
            || self.live_apply.running
            || self.live_apply.saving
            || self.melody_experimental()
        {
            if self.connection.connected && self.live_apply_active_scope().is_some() {
                self.schedule_live_apply_delay(250, cx);
            }
            return;
        }
        if self.hardware_busy {
            self.live_apply.save_seq = self.live_apply.save_seq.wrapping_add(1);
            let seq = self.live_apply.save_seq;
            let generation = self.live_apply.generation;
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                let _ = this.update(cx, |this, cx| {
                    if this.live_apply.save_seq == seq && this.live_apply.generation == generation {
                        this.flush_live_save(cx);
                    }
                });
            })
            .detach();
            return;
        }
        let unsaved = self.unsaved_on_dac();
        if !unsaved {
            return;
        }
        let real = self.selected_real_device_index().is_some();
        if !real {
            return;
        }
        let Some(identity) = self.selected_real_identity() else {
            return;
        };
        let connection_generation = self.connection.generation;
        let identity_for_done = identity.clone();
        let snapshot = self.document.peq.clone();
        let snapshot_for_done = snapshot.clone();
        let snapshot_for_work = snapshot.clone();
        let skip_verification = self.settings.skip_push_verification;
        let generation = self.live_apply.generation;
        let fiio_slot = if self
            .selected_sim_device()
            .is_some_and(|device| device.user_eq_slots.len() > 1)
        {
            self.melody_ui.bank
        } else {
            None
        };
        self.live_apply.saving = true;
        let op_progress = self.begin_op_progress(cx);
        let op_progress_done = op_progress.clone();
        let started = self.spawn_hardware_task(
            cx,
            move || async move {
                crate::hardware::persistent_push(
                    &identity,
                    snapshot_for_work,
                    skip_verification,
                    None,
                    fiio_slot,
                    Some(op_progress.clone()),
                )
                .await
            },
            move |this, result, window, cx| {
                this.end_op_progress(&op_progress_done, cx);
                if !this.is_current_real(&identity_for_done, connection_generation) {
                    this.live_apply.saving = false;
                    return;
                }
                this.finish_live_save(result, generation, snapshot_for_done, window, cx);
            },
        );
        if !started {
            self.live_apply.saving = false;
        }
    }

    fn finish_live_save(
        &mut self,
        result: Result<crate::hardware::PushOutcome, String>,
        generation: u64,
        snapshot: PEQData,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.live_apply.saving = false;
        if generation != self.live_apply.generation {
            return;
        }
        match result {
            Ok(outcome) => {
                if !outcome.warnings.is_empty() {
                    crate::diagnostics::record(
                        crate::diagnostics::Level::Info,
                        "device",
                        format!("Live save warnings: {}", outcome.warnings.join("; ")),
                    );
                }
                let normalized = self.normalize_active_peq(&outcome.committed);
                self.device_panel.last_pushed_peq = Some(normalized.clone());
                self.live_apply.diverged = false;
                if self.document.peq == snapshot {
                    if self.document.peq != normalized {
                        self.push_undo_snapshot();
                        self.document.peq = normalized;
                        self.document.active_band = self
                            .document
                            .peq
                            .filters
                            .iter()
                            .position(|filter| filter.enabled)
                            .unwrap_or(0);
                        self.drag = None;
                        self.input_edit = None;
                        self.slider_gesture = None;
                        self.sync_controls_to_active(window, cx);
                        self.sync_preamp_controls(window, cx);
                        self.recompute(cx);
                    }
                } else {
                    self.schedule_live_apply(cx);
                }
                if outcome.restarts {
                    self.expect_restart(window, cx);
                }
            }
            Err(error) => {
                self.handle_hardware_failure(
                    "device:liveApply.liveApplyFailed",
                    "device:liveApply.liveApplyFailed",
                    error,
                    window,
                    cx,
                );
            }
        }
    }
}
