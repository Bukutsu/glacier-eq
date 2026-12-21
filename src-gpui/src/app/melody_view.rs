// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Melody DAC banks, bank chooser and rename dialog, plus the shared
//! multi-slot bank workflow used by device writes.

use super::*;
use glacier_app::sim::normalize_to_caps;
use glacier_core::eq::graph::format_db;

impl GlacierShell {
    pub(super) fn slot_bank_number(&self, slot: u8) -> usize {
        self.selected_sim_device()
            .and_then(|device| {
                device
                    .user_eq_slots
                    .iter()
                    .position(|candidate| *candidate == slot)
            })
            .map_or(slot.saturating_sub(159) as usize, |index| index + 1)
    }

    pub(super) fn is_melody_control(&self) -> bool {
        self.connected
            && self.selected_sim_device().is_some_and(|device| {
                device.controls == Some(glacier_core::device::Controls::Melody)
            })
    }

    pub(super) fn reset_controls_ui(&mut self) {
        self.controls_ui = ControlsUiState::default();
        self.melody_ui = MelodyUiState::default();
        self.filter_response_hover = None;
        self.filter_response_open = false;
        self.filter_response_freq = false;
    }

    pub(super) fn melody_editor_name(&self, slot: u8) -> SharedString {
        let number = self.slot_bank_number(slot).to_string();
        self.tr_args("device:melodyBanks.editorName", &[("number", &number)])
    }

    pub(super) fn refresh_melody_names(&mut self, cx: &mut Context<Self>) {
        if !self.connected || !self.is_melody_control() {
            self.melody_ui.names.clear();
            self.melody_ui.names_loaded = false;
            self.melody_ui.names_loading = false;
            self.melody_ui.names_error = None;
            cx.notify();
            return;
        }
        if self.melody_ui.names_loading {
            return;
        }
        let slots = self
            .selected_sim_device()
            .map(|device| device.user_eq_slots.clone())
            .unwrap_or_default();
        if self.selected_real_device_index().is_some() {
            let Some(identity) = self.selected_real_identity() else {
                return;
            };
            if self.hardware_busy {
                return;
            }
            let generation = self.connection_generation;
            self.melody_ui.names_loading = true;
            self.melody_ui.names_error = None;
            cx.notify();
            let identity_for_done = identity.clone();
            let _ = self.spawn_hardware_task(
                cx,
                move || async move {
                    let mut names = BTreeMap::new();
                    for slot in slots {
                        names.insert(slot, crate::hardware::melody_name(&identity, slot).await?);
                    }
                    Ok::<BTreeMap<u8, String>, String>(names)
                },
                move |this, result, window, cx| {
                    if !this.is_current_real(&identity_for_done, generation) {
                        return;
                    }
                    this.melody_ui.names_loading = false;
                    match result {
                        Ok(names) => {
                            this.melody_ui.names = names;
                            this.melody_ui.names_loaded = true;
                            this.melody_ui.names_error = None;
                            this.sync_bank_chooser_select(window, cx);
                        }
                        Err(error) => {
                            this.melody_ui.names_loaded = false;
                            this.melody_ui.names_error = Some(error.clone());
                            let _ = this.handle_hardware_failure(
                                "device:melodyControls.operationFailed",
                                "device:melodyControls.operationFailed",
                                error,
                                window,
                                cx,
                            );
                        }
                    }
                    cx.notify();
                },
            );
            return;
        }
        let index = self.selected_sim_device_index();
        let names = index
            .and_then(|index| self.sim_devices.get_mut(index))
            .map(|device| {
                let mut selected = BTreeMap::new();
                for slot in &slots {
                    let name = device
                        .melody
                        .names
                        .get(slot)
                        .cloned()
                        .unwrap_or_else(|| format!("USER{}", slot.saturating_sub(159)));
                    selected.insert(*slot, name);
                }
                selected
            })
            .unwrap_or_default();
        self.melody_ui.names = names;
        self.melody_ui.names_loaded = true;
        self.melody_ui.names_loading = false;
        self.melody_ui.names_error = None;
        cx.notify();
    }

    pub(super) fn request_melody_bank_switch(
        &mut self,
        slot: u8,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.melody_banks_available()
            || self.melody_ui.switching
            || self.hardware_busy
            || self.draft_pending()
        {
            return;
        }
        let Some(device) = self.selected_sim_device() else {
            return;
        };
        if !device.user_eq_slots.contains(&slot) {
            return;
        }
        if self.melody_ui.bank == Some(slot) && self.melody_ui.error.is_none() {
            return;
        }
        let current_bank = self.melody_ui.bank;
        let unsaved = self.unsaved_on_dac();
        if let Some(current) = current_bank.filter(|_| unsaved) {
            let current_number = self.slot_bank_number(current).to_string();
            let target_number = self.slot_bank_number(slot).to_string();
            let message = self.tr_args(
                "device:melodyBanks.discardMessage",
                &[("number", &current_number)],
            );
            let confirm_label = self.tr_args(
                "device:melodyBanks.discardAndSwitch",
                &[("number", &target_number)],
            );
            self.open_confirm(
                ConfirmState {
                    title: self.t("device:melodyBanks.discardTitle"),
                    message,
                    confirm_label,
                    cancel_label: self.t("shell:actions.cancel"),
                    danger: true,
                    action: ConfirmAction::MelodyBankSwitch(slot),
                },
                cx,
            );
            return;
        }
        if current_bank.is_none() && self.is_dirty() {
            self.open_confirm(
                ConfirmState {
                    title: self.t("device:pullEq.discardChanges"),
                    message: self.t("device:pullEq.discardConfirmation"),
                    confirm_label: self.t("device:pullEq.discardAndRead"),
                    cancel_label: self.t("shell:actions.cancel"),
                    danger: false,
                    action: ConfirmAction::MelodyBankSwitch(slot),
                },
                cx,
            );
            return;
        }
        self.perform_melody_bank_switch(slot, window, cx);
    }

    pub(super) fn perform_melody_bank_switch(
        &mut self,
        slot: u8,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.melody_banks_available()
            || self.melody_ui.switching
            || self.hardware_busy
            || self.draft_pending()
        {
            return;
        }
        let Some(device) = self.selected_sim_device().cloned() else {
            return;
        };
        if !device.user_eq_slots.contains(&slot) {
            return;
        }
        self.pause_live_apply_for_operation();
        self.melody_ui.error = None;
        self.melody_ui.switching = true;
        self.melody_ui.bank = None;
        self.last_pushed_peq = None;
        let is_melody = device.controls == Some(glacier_core::device::Controls::Melody);
        let generation = self.connection_generation;
        let expected_revision = self.editor_revision;
        if self.selected_real_device_index().is_some() {
            let Some(identity) = self.selected_real_identity() else {
                self.melody_ui.switching = false;
                return;
            };
            let path_for_done = identity.path.clone();
            let identity_for_done = identity.clone();
            let started = self.spawn_hardware_task(
                cx,
                move || async move {
                    crate::hardware::select_user_bank_and_read(&identity, slot, is_melody).await
                },
                move |this, result, window, cx| {
                    this.finish_melody_bank_switch(
                        &path_for_done,
                        Some(&identity_for_done),
                        generation,
                        expected_revision,
                        slot,
                        is_melody,
                        result,
                        window,
                        cx,
                    );
                },
            );
            if !started {
                self.melody_ui.switching = false;
                self.melody_ui.bank = None;
            }
            cx.notify();
            return;
        }
        let Some(index) = self.selected_sim_device_index() else {
            self.melody_ui.switching = false;
            return;
        };
        let result = (|| -> Result<(PEQData, Vec<String>), String> {
            let device = self
                .sim_devices
                .get_mut(index)
                .ok_or_else(|| "Simulated device is no longer available".to_string())?;
            if is_melody {
                device.melody_preset(Some(i32::from(slot)))?;
            } else {
                device.set_user_eq_bank(slot)?;
            }
            Ok((device.read_eq(), Vec::new()))
        })();
        let path = device.path;
        self.finish_melody_bank_switch(
            &path,
            None,
            generation,
            expected_revision,
            slot,
            is_melody,
            result,
            window,
            cx,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_melody_bank_switch(
        &mut self,
        path: &str,
        identity: Option<&crate::hardware::DeviceIdentity>,
        generation: u64,
        expected_revision: u64,
        slot: u8,
        is_melody: bool,
        result: Result<(PEQData, Vec<String>), String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = if let Some(identity) = identity {
            self.is_current_real(identity, generation)
        } else {
            self.connected
                && self.connection_generation == generation
                && self.selected_device.as_deref() == Some(path)
        };
        if !current {
            return;
        }
        self.melody_ui.switching = false;
        match result {
            Ok((raw, warnings)) => {
                if self.editor_revision != expected_revision {
                    self.melody_ui.bank = None;
                    self.last_pushed_peq = None;
                    cx.notify();
                    return;
                }
                let caps = self.active_caps();
                let normalized = normalize_to_caps(raw, &caps);
                self.push_undo_snapshot();
                self.peq = normalized.clone();
                self.editor_clean_peq = normalized.clone();
                self.last_pushed_peq = Some(normalized);
                self.selected_preset = self.melody_editor_name(slot).to_string();
                self.active_band = self
                    .peq
                    .filters
                    .iter()
                    .position(|filter| filter.enabled)
                    .unwrap_or(0);
                self.save_as_open = false;
                self.clear_profile_inputs(window, cx);
                self.drag = None;
                self.input_edit = None;
                self.slider_gesture = None;
                self.sync_controls_to_active(window, cx);
                self.sync_preamp_controls(window, cx);
                self.recompute(cx);
                self.melody_ui.bank = Some(slot);
                if is_melody {
                    self.melody_ui.preset = Some(slot);
                }
                self.melody_ui.error = None;
                self.live_apply_diverged = false;
                self.schedule_live_apply(cx);
                if !warnings.is_empty() {
                    crate::diagnostics::record(
                        crate::diagnostics::Level::Info,
                        "device",
                        format!("DAC bank read warnings: {}", warnings.join("; ")),
                    );
                }
                crate::diagnostics::record(
                    crate::diagnostics::Level::Info,
                    "device",
                    format!("Opened DAC bank {slot}"),
                );
                self.sync_sim_controls(window, cx);
            }
            Err(error) => {
                self.melody_ui.live_enabled = false;
                let message = self.tr_args(
                    "device:melodyControls.operationFailed",
                    &[("error", &error)],
                );
                self.melody_ui.error = Some(message.to_string());
                let _ = self.handle_hardware_failure(
                    "device:melodyControls.operationFailed",
                    "device:melodyControls.operationFailed",
                    error,
                    window,
                    cx,
                );
            }
        }
        cx.notify();
    }

    pub(super) fn request_save_editor_to_bank(&mut self, slot: u8, cx: &mut Context<Self>) {
        if !self.melody_banks_available()
            || self.melody_ui.switching
            || self.hardware_busy
            || self.draft_pending()
        {
            return;
        }
        let is_melody = self.is_melody_control();
        let number = self.slot_bank_number(slot).to_string();
        let count = self
            .peq
            .filters
            .iter()
            .filter(|filter| filter.enabled)
            .count()
            .to_string();
        let preamp = format_db(self.peq.global_gain);
        let title = self.tr_args("device:pushEq.writeMelodyBankTitle", &[("bank", &number)]);
        let message = self.translator.text(
            if count == "1" {
                "device:pushEq.confirmWriteToMelodyBank_one"
            } else {
                "device:pushEq.confirmWriteToMelodyBank_other"
            },
            &[("bank", &number), ("count", &count), ("preamp", &preamp)],
        );
        let confirm_label =
            self.tr_args("device:pushEq.writeMelodyBankAction", &[("bank", &number)]);
        self.open_confirm(
            ConfirmState {
                title,
                message: SharedString::from(message),
                confirm_label,
                cancel_label: self.t("shell:actions.cancel"),
                danger: true,
                action: ConfirmAction::SaveEditorToBank {
                    slot,
                    melody: is_melody,
                },
            },
            cx,
        );
    }

    pub(super) fn request_melody_preset(&mut self, preset: i32, cx: &mut Context<Self>) {
        if !self.connected || self.hardware_busy || self.draft_pending() {
            return;
        }
        if self.melody_experimental() && self.melody_ui.bank.is_some() && self.unsaved_on_dac() {
            let number = self
                .slot_bank_number(self.melody_ui.bank.unwrap_or(160))
                .to_string();
            let message = self.tr_args("device:melodyBanks.discardMessage", &[("number", &number)]);
            self.open_confirm(
                ConfirmState {
                    title: self.t("device:melodyBanks.discardTitle"),
                    message,
                    confirm_label: self.t("device:melodyBanks.discardAction"),
                    cancel_label: self.t("shell:actions.cancel"),
                    danger: true,
                    action: ConfirmAction::MelodyPreset(preset),
                },
                cx,
            );
            return;
        }
        self.perform_melody_preset(preset, cx);
    }

    pub(super) fn perform_melody_preset(&mut self, preset: i32, cx: &mut Context<Self>) {
        if !self.connected || self.hardware_busy || self.draft_pending() {
            return;
        }
        self.pause_live_apply_for_operation();
        self.melody_ui.bank = None;
        self.melody_ui.switching = false;
        self.melody_ui.error = None;
        self.last_pushed_peq = None;
        let Some(device) = self.selected_sim_device().cloned() else {
            return;
        };
        if self.selected_real_device_index().is_some() {
            let Some(identity) = self.selected_real_identity() else {
                return;
            };
            let generation = self.connection_generation;
            let identity_for_done = identity.clone();
            let _ = self.spawn_hardware_task(
                cx,
                move || async move {
                    crate::hardware::melody_preset(&identity, Some(preset as u8)).await
                },
                move |this, result, window, cx| {
                    if !this.is_current_real(&identity_for_done, generation) {
                        return;
                    }
                    match result {
                        Ok(Some(actual)) => {
                            this.melody_ui.preset = Some(actual);
                            this.melody_ui.error = None;
                            this.sync_sim_controls(window, cx);
                        }
                        Ok(None) => {}
                        Err(error) => {
                            this.melody_ui.live_enabled = false;
                            let message = this.tr_args(
                                "device:melodyControls.operationFailed",
                                &[("error", &error)],
                            );
                            this.melody_ui.error = Some(message.to_string());
                            let _ = this.handle_hardware_failure(
                                "device:melodyControls.operationFailed",
                                "device:melodyControls.operationFailed",
                                error,
                                window,
                                cx,
                            );
                        }
                    }
                    cx.notify();
                },
            );
            return;
        }
        let Some(index) = self.selected_sim_device_index() else {
            return;
        };
        if let Some(device) = self.sim_devices.get_mut(index) {
            match device.melody_preset(Some(preset)) {
                Ok(actual) => {
                    self.melody_ui.preset = Some(actual as u8);
                    self.melody_ui.error = None;
                }
                Err(error) => {
                    self.melody_ui.live_enabled = false;
                    let message = self.tr_args(
                        "device:melodyControls.operationFailed",
                        &[("error", &error)],
                    );
                    self.melody_ui.error = Some(message.to_string());
                }
            }
        }
        let _ = device;
        cx.notify();
    }

    pub(super) fn open_bank_chooser(
        &mut self,
        peq: PEQData,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(device) = self.selected_sim_device().cloned() else {
            return;
        };
        self.pause_live_apply_for_operation();
        let slots = device.user_eq_slots.clone();
        if slots.len() <= 1 {
            return;
        }
        let Some(path) = self.selected_device.clone() else {
            return;
        };
        let is_melody = device.controls == Some(glacier_core::device::Controls::Melody);
        let selected_slot = slots[0];
        let _ = &path;
        self.melody_ui.chooser = Some(BankChooserState {
            peq,
            slots,
            is_melody,
            selected_slot,
        });
        self.melody_ui.error = None;
        if is_melody && !self.melody_ui.names_loaded {
            self.melody_ui.names_loaded = false;
            self.refresh_melody_names(cx);
        } else if is_melody && self.selected_real_device_index().is_some() {
            // Refresh names whenever the chooser opens so a renamed bank is
            // never shown with a stale label.
            self.melody_ui.names_loading = false;
            self.refresh_melody_names(cx);
        }
        self.sync_bank_chooser_select(window, cx);
        cx.notify();
    }

    pub(super) fn close_bank_chooser(&mut self, cx: &mut Context<Self>) {
        if self.melody_ui.chooser.take().is_some() {
            self.schedule_live_apply(cx);
            cx.notify();
        }
    }

    pub(super) fn bank_chooser_label(
        &self,
        slot: u8,
        index: usize,
        is_melody: bool,
    ) -> SharedString {
        let number = (index + 1).to_string();
        if is_melody && let Some(name) = self.melody_ui.names.get(&slot) {
            return self.tr_args(
                "device:melodySave.userBankNamed",
                &[("number", &number), ("name", name)],
            );
        }
        self.tr_args("device:melodySave.userBank", &[("number", &number)])
    }

    pub(super) fn sync_bank_chooser_select(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chooser) = self.melody_ui.chooser.as_ref() else {
            self.bank_chooser_select.update(cx, |select, cx| {
                select.set_items(Vec::new(), window, cx);
                select.set_selected_value(&SharedString::default(), window, cx);
            });
            return;
        };
        let items: Vec<SharedString> = chooser
            .slots
            .iter()
            .enumerate()
            .map(|(index, slot)| self.bank_chooser_label(*slot, index, chooser.is_melody))
            .collect();
        let selected = chooser
            .slots
            .iter()
            .position(|slot| *slot == chooser.selected_slot)
            .map(|index| items.get(index).cloned().unwrap_or_default())
            .unwrap_or_default();
        self.bank_chooser_select.update(cx, |select, cx| {
            select.set_items(items, window, cx);
            select.set_selected_value(&selected, window, cx);
        });
    }

    pub(super) fn bank_chooser_save_enabled(&self) -> bool {
        let Some(chooser) = self.melody_ui.chooser.as_ref() else {
            return false;
        };
        if self.hardware_busy {
            return false;
        }
        if !chooser.is_melody {
            return true;
        }
        self.melody_ui.names_loaded
            && !self.melody_ui.names_loading
            && self.melody_ui.names_error.is_none()
    }

    pub(super) fn confirm_bank_chooser(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.hardware_busy || !self.bank_chooser_save_enabled() {
            return;
        }
        let Some(chooser) = self.melody_ui.chooser.take() else {
            return;
        };
        self.apply_push_to_bank(
            chooser.peq,
            chooser.selected_slot,
            chooser.is_melody,
            false,
            window,
            cx,
        );
        cx.notify();
    }

    pub(super) fn open_melody_rename(
        &mut self,
        slot: u8,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.melody_ui.switching || self.hardware_busy {
            return;
        }
        let current = self.melody_ui.names.get(&slot).cloned().unwrap_or_default();
        self.melody_ui.rename_slot = Some(slot);
        self.melody_ui.rename_busy = false;
        self.melody_ui.rename_error = None;
        self.melody_rename_input.update(cx, |input, cx| {
            input.set_value(current, window, cx);
        });
        cx.notify();
    }

    pub(super) fn close_melody_rename(&mut self, cx: &mut Context<Self>) {
        if self.melody_ui.rename_busy {
            return;
        }
        if self.melody_ui.rename_slot.take().is_some() {
            self.melody_ui.rename_error = None;
            cx.notify();
        }
    }

    pub(super) fn submit_melody_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.melody_ui.rename_busy {
            return;
        }
        let Some(slot) = self.melody_ui.rename_slot else {
            return;
        };
        let name = self.melody_rename_input.read(cx).value().to_string();
        if name.is_empty() || name.len() > 8 || !name.chars().all(|ch| ch.is_ascii_alphanumeric()) {
            return;
        }
        let current = self.melody_ui.names.get(&slot).cloned().unwrap_or_default();
        if name.eq_ignore_ascii_case(&current) {
            return;
        }
        self.melody_ui.rename_busy = true;
        self.melody_ui.rename_error = None;
        cx.notify();
        if self.selected_real_device_index().is_some() {
            let Some(identity) = self.selected_real_identity() else {
                self.melody_ui.rename_busy = false;
                return;
            };
            let generation = self.connection_generation;
            let identity_for_done = identity.clone();
            let name_for_done = name.clone();
            let started =
                self.spawn_hardware_task(
                    cx,
                    move || async move {
                        crate::hardware::set_melody_name(&identity, slot, &name).await
                    },
                    move |this, result, window, cx| {
                        if !this.is_current_real(&identity_for_done, generation) {
                            return;
                        }
                        this.finish_melody_rename(slot, name_for_done.clone(), result, window, cx);
                    },
                );
            if !started {
                self.melody_ui.rename_busy = false;
            }
            return;
        }
        let Some(index) = self.selected_sim_device_index() else {
            self.melody_ui.rename_busy = false;
            return;
        };
        let result = self.sim_devices.get_mut(index).map_or_else(
            || Err("Simulated device is no longer available".to_string()),
            |device| device.melody_name(slot, Some(name.clone())),
        );
        // Reuse the shared completion path without a hardware task.
        self.melody_ui.rename_busy = false;
        match result {
            Ok(actual) => {
                self.melody_ui.names.insert(slot, actual);
                self.melody_ui.names_loaded = true;
                self.melody_ui.rename_slot = None;
                self.melody_ui.rename_error = None;
                self.sync_bank_chooser_select(window, cx);
            }
            Err(error) => {
                self.melody_ui.rename_error = Some(error);
            }
        }
        cx.notify();
    }

    fn finish_melody_rename(
        &mut self,
        slot: u8,
        _name: String,
        result: Result<String, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.melody_ui.rename_busy = false;
        match result {
            Ok(actual) => {
                self.melody_ui.names.insert(slot, actual);
                self.melody_ui.names_loaded = true;
                self.melody_ui.rename_slot = None;
                self.melody_ui.rename_error = None;
                self.sync_bank_chooser_select(window, cx);
            }
            Err(error) => {
                self.melody_ui.rename_error = Some(error);
            }
        }
        cx.notify();
    }

    pub(super) fn render_dac_banks(&self, cx: &mut Context<Self>) -> Option<Div> {
        if !self.melody_banks_available() {
            return None;
        }
        let device = self.selected_sim_device()?;
        let slots = device.user_eq_slots.clone();
        let is_melody = device.controls == Some(glacier_core::device::Controls::Melody);
        let busy = self.melody_ui.switching || self.hardware_busy || self.melody_ui.names_loading;
        let muted = design::muted();
        let foreground = design::text();
        let title = self.t("device:melodyBanks.title");
        let instructions = self.t("device:melodyBanks.instructions");

        let mut heading = h_flex()
            .w_full()
            .items_start()
            .justify_between()
            .gap(px(12.));
        heading = heading.child(
            v_flex()
                .flex_1()
                .min_w(px(0.))
                .gap(px(4.))
                .child(
                    div()
                        .text_size(px(TYPE_SMALL))
                        .font_medium()
                        .line_height(relative(1.5))
                        .text_color(muted)
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(TYPE_SMALL))
                        .line_height(relative(1.5))
                        .text_color(muted)
                        .child(instructions),
                ),
        );
        if is_melody {
            let refresh_label = self.t("device:melodyControls.refreshSettings");
            heading = heading.child(
                Button::new("melody-banks-refresh")
                    .ghost()
                    .disabled(busy)
                    .h(px(32.))
                    .w(px(32.))
                    .p(px(0.))
                    .rounded(px(6.))
                    .accessibility_label(refresh_label)
                    .on_click(cx.listener(|this, _, _window, cx| {
                        this.refresh_melody_names(cx);
                    }))
                    .child(
                        Icon::new(AssetIcon::RotateCw)
                            .with_size(px(16.))
                            .text_color(muted),
                    ),
            );
        }

        let mut rows = v_flex().w_full().flex_col().gap(px(2.)).px(px(8.));
        for (index, slot) in slots.iter().copied().enumerate() {
            let is_current = self.melody_ui.bank == Some(slot);
            let number = (index + 1).to_string();
            let bank_title = self.tr_args("device:melodySave.userBank", &[("number", &number)]);
            let meta =
                if is_melody {
                    SharedString::from(
                        self.melody_ui.names.get(&slot).cloned().unwrap_or_else(|| {
                            self.t("device:melodyBanks.storedOnDac").to_string()
                        }),
                    )
                } else {
                    self.t("device:melodyBanks.storedOnDac")
                };
            let open_label = self.tr_args("device:melodyBanks.openLabel", &[("number", &number)]);
            let mut open_button = Button::new(("melody-bank-open", index))
                .ghost()
                .flex_1()
                .min_w(px(0.))
                .h(px(52.))
                .px(px(12.))
                .py(px(8.))
                .rounded(px(6.))
                .selected(is_current)
                .disabled(busy)
                .accessibility_label(open_label)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.request_melody_bank_switch(slot, window, cx);
                }));
            open_button = open_button.child(
                v_flex()
                    .w_full()
                    .min_w(px(0.))
                    .items_start()
                    .gap(px(2.))
                    .child(
                        div()
                            .min_w(px(0.))
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(TYPE_LABEL))
                            .font_medium()
                            .text_color(if is_current {
                                design::accent_foreground()
                            } else {
                                foreground
                            })
                            .child(bank_title),
                    )
                    .child(
                        div()
                            .min_w(px(0.))
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(TYPE_SMALL))
                            .line_height(relative(1.4))
                            .text_color(muted)
                            .child(meta),
                    ),
            );
            let mut row = h_flex()
                .w_full()
                .min_w(px(0.))
                .min_h(px(52.))
                .items_center()
                .gap(px(8.))
                .pr(px(4.))
                .rounded(px(6.))
                .bg(if is_current {
                    design::accent()
                } else {
                    design::card()
                });
            if is_current {
                row = row.child(
                    div()
                        .absolute()
                        .left(px(0.))
                        .top(px(10.))
                        .bottom(px(10.))
                        .w(px(2.))
                        .rounded(px(2.))
                        .bg(design::primary()),
                );
            }
            row = row.child(open_button);
            let mut actions = h_flex().flex_none().items_center().gap(px(2.));
            if is_current {
                actions = actions.child(
                    div()
                        .flex_none()
                        .rounded(px(6.))
                        .border_1()
                        .border_color(design::primary().opacity(0.4))
                        .bg(design::primary().opacity(0.08))
                        .px(px(8.))
                        .py(px(2.))
                        .text_size(px(TYPE_SMALL))
                        .font_medium()
                        .text_color(design::primary())
                        .child(self.t("device:melodyBanks.editing")),
                );
            } else {
                let save_label =
                    self.tr_args("device:melodyBanks.saveEditorLabel", &[("number", &number)]);
                actions = actions.child(
                    Button::new(("melody-bank-save", index))
                        .ghost()
                        .disabled(busy)
                        .h(px(28.))
                        .w(px(28.))
                        .p(px(0.))
                        .rounded(px(6.))
                        .accessibility_label(save_label.clone())
                        .tooltip(save_label)
                        .on_click(cx.listener(move |this, _, _window, cx| {
                            this.request_save_editor_to_bank(slot, cx);
                        }))
                        .child(
                            Icon::new(AssetIcon::Save)
                                .with_size(px(15.))
                                .text_color(muted),
                        ),
                );
            }
            if is_melody {
                let rename_label =
                    self.tr_args("device:melodyBanks.renameLabel", &[("number", &number)]);
                actions = actions.child(
                    Button::new(("melody-bank-rename", index))
                        .ghost()
                        .disabled(busy)
                        .h(px(28.))
                        .w(px(28.))
                        .p(px(0.))
                        .rounded(px(6.))
                        .accessibility_label(rename_label.clone())
                        .tooltip(rename_label)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_melody_rename(slot, window, cx);
                        }))
                        .child(
                            Icon::new(AssetIcon::Pencil)
                                .with_size(px(15.))
                                .text_color(muted),
                        ),
                );
            }
            row = row.child(actions);
            rows = rows.child(row);
        }

        let mut section = v_flex()
            .w_full()
            .flex_col()
            .gap(px(8.))
            .mt(px(12.))
            .pb(px(12.))
            .border_b_1()
            .border_color(design::border_subtle())
            .child(heading)
            .child(rows);

        if self.melody_experimental() {
            let live_label = self.t("device:melodyBanks.live");
            let weak = cx.entity().downgrade();
            let switch = Switch::new("melody-live")
                .with_size(Size::Large)
                .checked(self.melody_ui.live_enabled)
                .disabled(busy)
                .accessibility_label(live_label.clone())
                .on_change(move |next, _window, cx| {
                    let enabled = *next;
                    let _ = weak.update(cx, |this, cx| {
                        this.melody_ui.live_enabled = enabled;
                        this.melody_ui.error = None;
                        if enabled {
                            this.schedule_live_apply(cx);
                        } else {
                            this.pause_live_apply_for_operation();
                        }
                        cx.notify();
                    });
                });
            section = section
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap(px(12.))
                        .child(
                            div()
                                .text_size(px(TYPE_SMALL))
                                .text_color(muted)
                                .child(live_label),
                        )
                        .child(switch),
                )
                .child(
                    div()
                        .text_size(px(TYPE_SMALL))
                        .line_height(relative(1.5))
                        .text_color(muted)
                        .child(self.t("device:melodyBanks.liveDescription")),
                );
        }
        if let Some(error) = &self.melody_ui.error {
            section = section.child(
                div()
                    .w_full()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(design::destructive_foreground().opacity(0.4))
                    .px(px(12.))
                    .py(px(10.))
                    .text_size(px(TYPE_SMALL))
                    .text_color(design::destructive_foreground())
                    .child(error.clone()),
            );
        }
        if let Some(error) = &self.melody_ui.names_error {
            section = section.child(
                div()
                    .w_full()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(design::destructive_foreground().opacity(0.4))
                    .px(px(12.))
                    .py(px(10.))
                    .text_size(px(TYPE_SMALL))
                    .text_color(design::destructive_foreground())
                    .child(error.clone()),
            );
        }
        let _ = foreground;
        Some(section)
    }

    pub(super) fn render_melody_rename_modal(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(slot) = self.melody_ui.rename_slot else {
            return div().into_any_element();
        };
        let muted = design::muted();
        let foreground = design::text();
        let number = self.slot_bank_number(slot).to_string();
        let title = self.tr_args("device:melodyBanks.renameLabel", &[("number", &number)]);
        let close_label = self.tr_args("shell:actions.close", &[("title", &title)]);
        let busy = self.melody_ui.rename_busy;
        let name = self.melody_rename_input.read(cx).value().to_string();
        let valid = !name.is_empty()
            && name.len() <= 8
            && name.chars().all(|ch| ch.is_ascii_alphanumeric());
        let current = self.melody_ui.names.get(&slot).cloned().unwrap_or_default();
        let unchanged = name.eq_ignore_ascii_case(&current);
        let field_label = self.t("device:melodyControls.slotName");
        let help = self.t("device:melodyControls.nameDescription");
        let cancel_label = self.t("device:melodyBanks.cancelRename");
        let rename_label = self.t("device:melodyControls.rename");

        let mut body = v_flex()
            .w_full()
            .flex_col()
            .gap(px(8.))
            .px(px(24.))
            .pb(px(20.))
            .child(
                div()
                    .text_size(px(TYPE_LABEL))
                    .font_medium()
                    .text_color(foreground)
                    .child(field_label.clone()),
            )
            .child(
                div()
                    .w_full()
                    .h(px(36.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(design::input_border())
                    .bg(design::field())
                    .child(
                        Input::new(&self.melody_rename_input)
                            .appearance(false)
                            .bordered(false)
                            .focus_bordered(false)
                            .flex_1()
                            .min_w(px(0.))
                            .h_full()
                            .p(px(0.))
                            .text_size(px(TYPE_LABEL))
                            .text_color(foreground)
                            .aria_label(field_label.clone()),
                    ),
            )
            .child(
                div()
                    .text_size(px(TYPE_SMALL))
                    .line_height(relative(1.5))
                    .text_color(muted)
                    .child(help),
            );
        if let Some(error) = &self.melody_ui.rename_error {
            body = body.child(
                div()
                    .w_full()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(design::destructive_foreground().opacity(0.4))
                    .px(px(12.))
                    .py(px(10.))
                    .text_size(px(TYPE_SMALL))
                    .text_color(design::destructive_foreground())
                    .child(error.clone()),
            );
        }
        body = body.child(
            h_flex()
                .w_full()
                .justify_end()
                .gap(px(8.))
                .mt(px(8.))
                .child(
                    Button::new("melody-rename-cancel")
                        .ghost()
                        .disabled(busy)
                        .h(px(36.))
                        .px(px(12.))
                        .rounded(px(6.))
                        .accessibility_label(cancel_label.clone())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.close_melody_rename(cx);
                        }))
                        .child(cancel_label),
                )
                .child(
                    Button::new("melody-rename-save")
                        .primary()
                        .disabled(busy || !valid || unchanged)
                        .h(px(36.))
                        .px(px(12.))
                        .rounded(px(6.))
                        .accessibility_label(rename_label.clone())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.submit_melody_rename(window, cx);
                        }))
                        .child(rename_label),
                ),
        );

        div()
            .id("melody-rename-backdrop")
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .right(px(0.))
            .bottom(px(0.))
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x00000073))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.close_melody_rename(cx)),
            )
            .child(
                v_flex()
                    .focus_trap("melody-rename-modal", &self.melody_rename_focus)
                    .role(Role::Dialog)
                    .aria_label(title.clone())
                    .w(px(420.))
                    .max_w(px(420.))
                    .max_h(relative(0.85))
                    .overflow_hidden()
                    .rounded(px(10.))
                    .border_1()
                    .border_color(design::border())
                    .bg(design::popover())
                    .shadow_lg()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap(px(16.))
                            .pt(px(20.))
                            .pb(px(12.))
                            .px(px(24.))
                            .child(
                                div()
                                    .text_size(px(TYPE_BODY))
                                    .font_semibold()
                                    .text_color(foreground)
                                    .child(title),
                            )
                            .child(
                                Button::new("melody-rename-close")
                                    .ghost()
                                    .disabled(busy)
                                    .h(px(36.))
                                    .w(px(36.))
                                    .p(px(0.))
                                    .rounded(px(6.))
                                    .accessibility_label(close_label)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.close_melody_rename(cx);
                                    }))
                                    .child(
                                        Icon::new(AssetIcon::X)
                                            .with_size(px(16.))
                                            .text_color(muted),
                                    ),
                            ),
                    )
                    .child(
                        design::v_scroll("melody-rename-scroll")
                            .flex_1()
                            .min_h(px(0.))
                            .child(body),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn render_bank_chooser_modal(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(chooser) = self.melody_ui.chooser.as_ref() else {
            return div().into_any_element();
        };
        let muted = design::muted();
        let foreground = design::text();
        let title = self.t("device:melodySave.title");
        let close_label = self.tr_args("shell:actions.close", &[("title", &title)]);
        let count = chooser
            .peq
            .filters
            .iter()
            .filter(|filter| filter.enabled)
            .count()
            .to_string();
        let preamp = format_db(chooser.peq.global_gain);
        let confirm_text = self.tr_args(
            "device:pushEq.confirmWrite",
            &[("count", &count), ("preamp", &preamp)],
        );
        let bank_label = self.t("device:melodySave.bank");
        let effect = self.t("device:melodySave.effect");
        let loading = chooser.is_melody && !self.melody_ui.names_loaded;
        let names_error = if chooser.is_melody {
            self.melody_ui.names_error.clone()
        } else {
            None
        };
        let save_enabled = self.bank_chooser_save_enabled();
        let cancel_label = self.t("device:melodySave.cancel");
        let save_label = self.t("device:melodySave.save");
        let retry_label = self.t("device:melodySave.retry");
        let loading_label = self.t("device:melodySave.loading");

        let mut body = v_flex()
            .w_full()
            .flex_col()
            .gap(px(16.))
            .px(px(24.))
            .pb(px(20.))
            .child(
                div()
                    .text_size(px(TYPE_SMALL))
                    .line_height(relative(1.5))
                    .text_color(muted)
                    .child(confirm_text),
            )
            .child(
                v_flex()
                    .w_full()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(px(TYPE_LABEL))
                            .font_medium()
                            .text_color(foreground)
                            .child(bank_label.clone()),
                    )
                    .child(
                        Select::new(&self.bank_chooser_select)
                            .disabled(!save_enabled)
                            .accessibility_label(bank_label.clone())
                            .w_full()
                            .h(px(36.))
                            .px(px(10.))
                            .rounded(px(6.))
                            .bg(design::field())
                            .border_color(design::input_border())
                            .text_color(foreground)
                            .text_size(px(TYPE_LABEL)),
                    ),
            )
            .child(
                div()
                    .text_size(px(TYPE_SMALL))
                    .line_height(relative(1.5))
                    .text_color(muted)
                    .child(effect),
            );
        if let Some(error) = names_error {
            let retry = Button::new("bank-chooser-retry")
                .secondary()
                .h(px(32.))
                .px(px(10.))
                .rounded(px(6.))
                .accessibility_label(retry_label.clone())
                .on_click(cx.listener(|this, _, _window, cx| {
                    this.melody_ui.names_loading = false;
                    this.refresh_melody_names(cx);
                }))
                .child(retry_label);
            body = body.child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap(px(8.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(design::destructive_foreground().opacity(0.4))
                    .px(px(12.))
                    .py(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(TYPE_SMALL))
                            .text_color(design::destructive_foreground())
                            .child(self.tr_args(
                                "device:melodyControls.operationFailed",
                                &[("error", &error)],
                            )),
                    )
                    .child(retry),
            );
        } else if loading {
            body = body.child(
                div()
                    .text_size(px(TYPE_SMALL))
                    .text_color(muted)
                    .child(loading_label),
            );
        }
        body = body.child(
            h_flex()
                .w_full()
                .justify_end()
                .gap(px(8.))
                .child(
                    Button::new("bank-chooser-cancel")
                        .ghost()
                        .h(px(36.))
                        .px(px(12.))
                        .rounded(px(6.))
                        .accessibility_label(cancel_label.clone())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.close_bank_chooser(cx);
                        }))
                        .child(cancel_label),
                )
                .child(
                    Button::new("bank-chooser-save")
                        .primary()
                        .disabled(!save_enabled)
                        .h(px(36.))
                        .px(px(12.))
                        .rounded(px(6.))
                        .accessibility_label(save_label.clone())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.confirm_bank_chooser(window, cx);
                        }))
                        .child(save_label),
                ),
        );

        div()
            .id("bank-chooser-backdrop")
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .right(px(0.))
            .bottom(px(0.))
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x00000073))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.close_bank_chooser(cx)),
            )
            .child(
                v_flex()
                    .focus_trap("bank-chooser-modal", &self.bank_chooser_focus)
                    .role(Role::Dialog)
                    .aria_label(title.clone())
                    .w(px(460.))
                    .max_w(px(460.))
                    .max_h(relative(0.85))
                    .overflow_hidden()
                    .rounded(px(10.))
                    .border_1()
                    .border_color(design::border())
                    .bg(design::popover())
                    .shadow_lg()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap(px(16.))
                            .pt(px(20.))
                            .pb(px(12.))
                            .px(px(24.))
                            .child(
                                div()
                                    .text_size(px(TYPE_BODY))
                                    .font_semibold()
                                    .text_color(foreground)
                                    .child(title),
                            )
                            .child(
                                Button::new("bank-chooser-close")
                                    .ghost()
                                    .h(px(36.))
                                    .w(px(36.))
                                    .p(px(0.))
                                    .rounded(px(6.))
                                    .accessibility_label(close_label)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.close_bank_chooser(cx);
                                    }))
                                    .child(
                                        Icon::new(AssetIcon::X)
                                            .with_size(px(16.))
                                            .text_color(muted),
                                    ),
                            ),
                    )
                    .child(
                        design::v_scroll("bank-chooser-scroll")
                            .flex_1()
                            .min_h(px(0.))
                            .child(body),
                    ),
            )
            .into_any_element()
    }
}
