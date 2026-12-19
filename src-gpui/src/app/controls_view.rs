// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Live control panels for Dawn Pro, JA11, Melody and Cayin devices, shared
//! by simulated previews and real HID devices.

use super::simulation_view::{
    MELODY_PRESETS, cayin_auto_off_items, cayin_eq_mode_items, cayin_filter_items,
    dawn_filter_items, dawn_led_items, melody_preset_items,
};
use super::*;

const CAYIN_READABLE: [&str; 10] = [
    "eq_mode",
    "volume",
    "output_mode",
    "gain",
    "balance",
    "filter",
    "brightness",
    "auto_off",
    "theme",
    "uac",
];

const JA11_KEYS: [&str; 3] = ["microphone", "uac", "volume"];

fn cayin_sim_value(state: &sim_device::CayinState, key: &str) -> i32 {
    match key {
        "eq_mode" => state.eq_mode,
        "volume" => state.volume,
        "work_mode" => state.work_mode,
        "output_mode" => state.output_mode,
        "gain" => state.gain,
        "balance" => state.balance,
        "filter" => state.filter,
        "brightness" => state.brightness,
        "auto_off" => state.auto_off,
        "theme" => state.theme,
        _ => state.uac,
    }
}

fn dawn_volume_raw(step: u8) -> u8 {
    const CODES: [u8; 61] = [
        255, 200, 180, 170, 160, 150, 140, 130, 122, 116, 110, 106, 102, 98, 94, 90, 88, 86, 84,
        82, 80, 78, 76, 74, 72, 70, 68, 66, 64, 62, 60, 58, 56, 54, 52, 50, 48, 46, 44, 42, 40, 38,
        36, 34, 32, 30, 28, 26, 24, 22, 20, 18, 16, 14, 12, 10, 8, 6, 4, 2, 0,
    ];
    CODES.get(usize::from(step)).copied().unwrap_or(0)
}

impl GlacierApp {
    pub(super) fn initialize_controls_for_connection(
        &mut self,
        real: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.controls_ui = ControlsUiState::default();
        self.melody_ui = MelodyUiState::default();
        self.filter_response_hover = None;
        self.filter_response_open = false;
        self.filter_response_freq = false;
        let Some(device) = self.selected_sim_device().cloned() else {
            return;
        };
        if !real {
            self.populate_sim_controls(&device);
            if device.controls == Some(glacier_core::device::Controls::Melody) {
                self.refresh_melody_names(cx);
            }
        } else {
            match device.controls {
                Some(glacier_core::device::Controls::DawnPro) => self.refresh_dawn_controls(cx),
                Some(glacier_core::device::Controls::Ja11) => self.refresh_ja11_controls(cx),
                Some(glacier_core::device::Controls::Cayin) => self.refresh_cayin_controls(cx),
                Some(glacier_core::device::Controls::Melody) => self.refresh_melody_names(cx),
                _ => {}
            }
        }
        self.sync_sim_controls(window, cx);
        self.sync_dawn_ui(window, cx);
        self.sync_ja11_ui(window, cx);
        self.sync_cayin_ui(window, cx);
        self.sync_melody_ui(window, cx);
    }

    fn populate_sim_controls(&mut self, device: &SimDevice) {
        let mut ui = ControlsUiState::default();
        match device.controls {
            Some(glacier_core::device::Controls::DawnPro) => {
                let snapshot = device.dawn.clone();
                ui.dawn.loaded = true;
                ui.dawn.volume_draft = Some(snapshot.volume_step);
                ui.dawn.snapshot = Some(snapshot);
            }
            Some(glacier_core::device::Controls::Ja11) => {
                for (key, value) in [
                    ("microphone", device.ja11.microphone),
                    ("uac", device.ja11.uac),
                    ("volume", device.ja11.volume),
                ] {
                    ui.ja11.insert(
                        key.to_string(),
                        ControlField {
                            value: Some(value),
                            draft: Some(value),
                            error: None,
                        },
                    );
                }
            }
            Some(glacier_core::device::Controls::Cayin) => {
                for key in CAYIN_READABLE {
                    let value = cayin_sim_value(&device.cayin, key);
                    ui.cayin.insert(
                        key.to_string(),
                        ControlField {
                            value: Some(value),
                            draft: Some(value),
                            error: None,
                        },
                    );
                }
                ui.cayin
                    .insert("work_mode".to_string(), ControlField::default());
            }
            _ => {}
        }
        self.controls_ui = ui;
    }

    pub(super) fn reload_controls_after_reset(
        &mut self,
        reset_work_mode: bool,
        cx: &mut Context<Self>,
    ) {
        let is_sim = self.selected_real_device_index().is_none();
        let controls = self
            .selected_sim_device()
            .and_then(|device| device.controls);
        if reset_work_mode {
            self.controls_ui.cayin.remove("work_mode");
        }
        match controls {
            Some(glacier_core::device::Controls::DawnPro) => {
                if is_sim {
                    if let Some(device) = self.selected_sim_device().cloned() {
                        let snapshot = device.dawn.clone();
                        self.controls_ui.dawn.loading = false;
                        self.controls_ui.dawn.working = false;
                        self.controls_ui.dawn.error = None;
                        self.controls_ui.dawn.loaded = true;
                        self.controls_ui.dawn.volume_draft = Some(snapshot.volume_step);
                        self.controls_ui.dawn.snapshot = Some(snapshot);
                    }
                } else {
                    self.refresh_dawn_controls(cx);
                }
            }
            Some(glacier_core::device::Controls::Ja11) => {
                if is_sim {
                    if let Some(device) = self.selected_sim_device().cloned() {
                        let mut fields = BTreeMap::new();
                        for (key, value) in [
                            ("microphone", device.ja11.microphone),
                            ("uac", device.ja11.uac),
                            ("volume", device.ja11.volume),
                        ] {
                            fields.insert(
                                key.to_string(),
                                ControlField {
                                    value: Some(value),
                                    draft: Some(value),
                                    error: None,
                                },
                            );
                        }
                        self.controls_ui.ja11 = fields;
                        self.controls_ui.ja11_loading = false;
                        self.controls_ui.ja11_working = false;
                        self.controls_ui.ja11_error = None;
                    }
                } else {
                    self.refresh_ja11_controls(cx);
                }
            }
            Some(glacier_core::device::Controls::Cayin) => {
                if is_sim {
                    if let Some(device) = self.selected_sim_device().cloned() {
                        let work_mode = self.controls_ui.cayin.get("work_mode").cloned();
                        let mut fields = BTreeMap::new();
                        for key in CAYIN_READABLE {
                            let value = cayin_sim_value(&device.cayin, key);
                            fields.insert(
                                key.to_string(),
                                ControlField {
                                    value: Some(value),
                                    draft: Some(value),
                                    error: None,
                                },
                            );
                        }
                        if let Some(work_mode) = work_mode {
                            fields.insert("work_mode".to_string(), work_mode);
                        }
                        self.controls_ui.cayin = fields;
                        self.controls_ui.cayin_loading = false;
                        self.controls_ui.cayin_working = false;
                        self.controls_ui.cayin_error = None;
                    }
                } else {
                    self.refresh_cayin_controls(cx);
                }
            }
            Some(glacier_core::device::Controls::Melody) => {
                self.melody_ui.names.clear();
                self.melody_ui.names_loaded = false;
                self.melody_ui.names_loading = false;
                self.refresh_melody_names(cx);
            }
            _ => {}
        }
    }

    // ── Dawn Pro ──────────────────────────────────────────────────────────

    pub(super) fn refresh_dawn_controls(&mut self, cx: &mut Context<Self>) {
        let Some(device) = self.selected_sim_device().cloned() else {
            return;
        };
        if device.controls != Some(glacier_core::device::Controls::DawnPro)
            || self.controls_ui.dawn.loading
        {
            return;
        }
        if self.selected_real_device_index().is_none() {
            let snapshot = device.dawn.clone();
            self.controls_ui.dawn.loading = false;
            self.controls_ui.dawn.working = false;
            self.controls_ui.dawn.error = None;
            self.controls_ui.dawn.loaded = true;
            self.controls_ui.dawn.volume_draft = Some(snapshot.volume_step);
            self.controls_ui.dawn.snapshot = Some(snapshot);
            cx.notify();
            return;
        }
        let Some(path) = self.selected_device.clone() else {
            return;
        };
        let Some((vendor_id, product_id)) = self.selected_real_identity() else {
            return;
        };
        self.controls_ui.dawn.loading = true;
        self.controls_ui.dawn.error = None;
        cx.notify();
        let path_for_done = path.clone();
        self.spawn_background_task(
            cx,
            move || -> Result<crate::hardware::DawnSnapshot, String> {
                crate::hardware::verify_identity(&path, vendor_id, product_id)?;
                crate::hardware::dawn_state(&path)
            },
            move |this, result, window, cx| {
                if !this.connected
                    || this.selected_device.as_deref() != Some(path_for_done.as_str())
                {
                    return;
                }
                this.controls_ui.dawn.loading = false;
                match result {
                    Ok(snapshot) => {
                        let state = sim_device::DawnState {
                            filter: i32::from(snapshot.filter),
                            high_gain: snapshot.high_gain,
                            led: i32::from(snapshot.led),
                            volume_step: i32::from(snapshot.volume_step),
                            volume_raw: i32::from(snapshot.volume_raw),
                        };
                        this.controls_ui.dawn.loaded = true;
                        this.controls_ui.dawn.error = None;
                        this.controls_ui.dawn.volume_draft = Some(state.volume_step);
                        this.controls_ui.dawn.snapshot = Some(state);
                    }
                    Err(error) => {
                        let message = this.tr_args(
                            "device:dawnProControls.updateFailed",
                            &[("error", &error), ("err", &error)],
                        );
                        this.controls_ui.dawn.error = Some(message.to_string());
                        let _ = this.handle_hardware_failure(
                            "device:dawnProControls.updateFailed",
                            "device:dawnProControls.updateFailed",
                            error,
                            window,
                            cx,
                        );
                    }
                }
                this.sync_dawn_ui(window, cx);
                this.sync_sim_controls(window, cx);
                cx.notify();
            },
        );
    }

    pub(super) fn set_dawn_volume_draft(&mut self, step: i32, cx: &mut Context<Self>) {
        if self
            .selected_sim_device()
            .is_some_and(|device| device.controls == Some(glacier_core::device::Controls::DawnPro))
        {
            self.controls_ui.dawn.volume_draft = Some(step.clamp(0, 60));
            cx.notify();
        }
    }

    pub(super) fn request_dawn_control(
        &mut self,
        control: &str,
        value: i32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(device) = self.selected_sim_device().cloned() else {
            return;
        };
        if device.controls != Some(glacier_core::device::Controls::DawnPro) {
            return;
        }
        if self.hardware_busy || self.controls_ui.dawn.loading || self.controls_ui.dawn.working {
            self.sync_dawn_ui(window, cx);
            self.sync_sim_controls(window, cx);
            return;
        }
        let Some(snapshot) = self.controls_ui.dawn.snapshot.clone() else {
            return;
        };
        if control == "filter" && value == snapshot.filter
            || control == "gain" && (value == 1) == snapshot.high_gain
            || control == "led" && value == snapshot.led
            || control == "volume" && value == snapshot.volume_step
        {
            self.sync_dawn_ui(window, cx);
            return;
        }
        let mut optimistic = snapshot.clone();
        match control {
            "filter" => optimistic.filter = value.clamp(0, 4),
            "gain" => optimistic.high_gain = value == 1,
            "led" => optimistic.led = value.clamp(0, 2),
            "volume" => {
                let step = value.clamp(0, 60);
                optimistic.volume_step = step;
                optimistic.volume_raw = i32::from(dawn_volume_raw(step as u8));
            }
            _ => return,
        }
        self.controls_ui.dawn.snapshot = Some(optimistic.clone());
        self.controls_ui.dawn.volume_draft = Some(optimistic.volume_step);
        self.controls_ui.dawn.error = None;
        cx.notify();
        if self.selected_real_device_index().is_none() {
            if let Some(index) = self.selected_sim_device_index()
                && let Some(device) = self.sim_devices.get_mut(index)
            {
                match device.set_dawn_control(control, value) {
                    Ok(actual) => {
                        self.controls_ui.dawn.snapshot = Some(actual.clone());
                        self.controls_ui.dawn.volume_draft = Some(actual.volume_step);
                    }
                    Err(error) => {
                        self.controls_ui.dawn.error = Some(error);
                        self.refresh_dawn_controls(cx);
                    }
                }
            }
            self.sync_dawn_ui(window, cx);
            return;
        }
        let Some(path) = self.selected_device.clone() else {
            return;
        };
        let Some((vendor_id, product_id)) = self.selected_real_identity() else {
            return;
        };
        self.controls_ui.dawn.working = true;
        let path_for_done = path.clone();
        let control_owned = control.to_string();
        let started = self.spawn_hardware_task(
            cx,
            move || -> Result<crate::hardware::DawnSnapshot, String> {
                crate::hardware::verify_identity(&path, vendor_id, product_id)?;
                crate::hardware::set_dawn_control(&path, &control_owned, value as u8)
            },
            move |this, result, window, cx| {
                if !this.connected
                    || this.selected_device.as_deref() != Some(path_for_done.as_str())
                {
                    return;
                }
                this.controls_ui.dawn.working = false;
                match result {
                    Ok(snapshot) => {
                        let state = sim_device::DawnState {
                            filter: i32::from(snapshot.filter),
                            high_gain: snapshot.high_gain,
                            led: i32::from(snapshot.led),
                            volume_step: i32::from(snapshot.volume_step),
                            volume_raw: i32::from(snapshot.volume_raw),
                        };
                        this.controls_ui.dawn.snapshot = Some(state.clone());
                        this.controls_ui.dawn.volume_draft = Some(state.volume_step);
                        this.controls_ui.dawn.error = None;
                    }
                    Err(error) => {
                        let message = this.tr_args(
                            "device:dawnProControls.updateFailed",
                            &[("error", &error), ("err", &error)],
                        );
                        this.controls_ui.dawn.error = Some(message.to_string());
                        let _ = this.handle_hardware_failure(
                            "device:dawnProControls.updateFailed",
                            "device:dawnProControls.updateFailed",
                            error,
                            window,
                            cx,
                        );
                        if this.connected {
                            this.refresh_dawn_controls(cx);
                        }
                    }
                }
                this.sync_dawn_ui(window, cx);
                this.sync_sim_controls(window, cx);
                cx.notify();
            },
        );
        if !started {
            self.controls_ui.dawn.working = false;
        }
    }

    pub(super) fn sync_dawn_ui(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .selected_sim_device()
            .and_then(|device| device.controls)
            != Some(glacier_core::device::Controls::DawnPro)
        {
            return;
        }
        let filters = dawn_filter_items(&self.translator);
        let filter_label = self
            .controls_ui
            .dawn
            .snapshot
            .as_ref()
            .and_then(|state| filters.get(state.filter as usize).cloned())
            .unwrap_or_default();
        self.dawn_filter_select.update(cx, |select, cx| {
            select.set_items(filters, window, cx);
            select.set_selected_value(&filter_label, window, cx);
        });
        let leds = dawn_led_items(&self.translator);
        let led_label = self
            .controls_ui
            .dawn
            .snapshot
            .as_ref()
            .and_then(|state| leds.get(state.led as usize).cloned())
            .unwrap_or_default();
        self.dawn_led_select.update(cx, |select, cx| {
            select.set_items(leds, window, cx);
            select.set_selected_value(&led_label, window, cx);
        });
        let step = self
            .controls_ui
            .dawn
            .volume_draft
            .or_else(|| {
                self.controls_ui
                    .dawn
                    .snapshot
                    .as_ref()
                    .map(|state| state.volume_step)
            })
            .unwrap_or(45) as f32;
        self.dawn_volume_slider.update(cx, |slider, cx| {
            slider.set_value(step, window, cx);
        });
    }

    // ── JA11 ──────────────────────────────────────────────────────────────

    pub(super) fn ja11_field(&self, key: &str) -> ControlField {
        self.controls_ui.ja11.get(key).cloned().unwrap_or_default()
    }

    pub(super) fn refresh_ja11_controls(&mut self, cx: &mut Context<Self>) {
        let Some(device) = self.selected_sim_device().cloned() else {
            return;
        };
        if device.controls != Some(glacier_core::device::Controls::Ja11)
            || self.controls_ui.ja11_loading
        {
            return;
        }
        if self.selected_real_device_index().is_none() {
            let mut fields = BTreeMap::new();
            for (key, value) in [
                ("microphone", device.ja11.microphone),
                ("uac", device.ja11.uac),
                ("volume", device.ja11.volume),
            ] {
                fields.insert(
                    key.to_string(),
                    ControlField {
                        value: Some(value),
                        draft: Some(value),
                        error: None,
                    },
                );
            }
            self.controls_ui.ja11 = fields;
            self.controls_ui.ja11_loading = false;
            self.controls_ui.ja11_error = None;
            cx.notify();
            return;
        }
        let Some(path) = self.selected_device.clone() else {
            return;
        };
        let Some((vendor_id, product_id)) = self.selected_real_identity() else {
            return;
        };
        self.controls_ui.ja11_loading = true;
        self.controls_ui.ja11_error = None;
        let mut cleared = BTreeMap::new();
        for key in JA11_KEYS {
            cleared.insert(key.to_string(), ControlField::default());
        }
        self.controls_ui.ja11 = cleared;
        cx.notify();
        let path_for_done = path.clone();
        self.spawn_background_task(
            cx,
            move || -> Result<crate::hardware::Ja11ReadResults, String> {
                crate::hardware::verify_identity(&path, vendor_id, product_id)?;
                crate::hardware::ja11_read_all(&path)
            },
            move |this, result, window, cx| {
                if !this.connected
                    || this.selected_device.as_deref() != Some(path_for_done.as_str())
                {
                    return;
                }
                this.controls_ui.ja11_loading = false;
                match result {
                    Ok(results) => {
                        let mut disconnection = None;
                        for (key, result) in results {
                            match result {
                                Ok(value) => {
                                    let value = i32::from(value);
                                    this.controls_ui.ja11.insert(
                                        key,
                                        ControlField {
                                            value: Some(value),
                                            draft: Some(value),
                                            error: None,
                                        },
                                    );
                                }
                                Err(error) => {
                                    if disconnection.is_none()
                                        && glacier_core::error::is_disconnection(&error)
                                    {
                                        disconnection = Some(error.clone());
                                    }
                                    this.controls_ui.ja11.insert(
                                        key,
                                        ControlField {
                                            value: None,
                                            draft: None,
                                            error: Some(error),
                                        },
                                    );
                                }
                            }
                        }
                        if let Some(error) = disconnection {
                            let _ = this.handle_hardware_failure(
                                "device:ja11Controls.verificationFailed",
                                "device:useDeviceSession.disconnectedFromDevice",
                                error,
                                window,
                                cx,
                            );
                        }
                    }
                    Err(error) => {
                        let message = this.tr_args(
                            "device:ja11Controls.verificationFailed",
                            &[
                                ("key", this.t("device:ja11Controls.outputVolume").as_ref()),
                                ("error", &error),
                            ],
                        );
                        this.controls_ui.ja11_error = Some(message.to_string());
                        let _ = this.handle_hardware_failure(
                            "device:ja11Controls.verificationFailed",
                            "device:useDeviceSession.disconnectedFromDevice",
                            error,
                            window,
                            cx,
                        );
                    }
                }
                this.sync_ja11_ui(window, cx);
                cx.notify();
            },
        );
    }

    pub(super) fn set_ja11_draft(&mut self, key: &str, value: i32, cx: &mut Context<Self>) {
        if let Some(field) = self.controls_ui.ja11.get_mut(key) {
            field.draft = Some(value);
            cx.notify();
        }
    }

    pub(super) fn request_ja11_change(
        &mut self,
        key: &str,
        target: i32,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        let field = self.ja11_field(key);
        if self.hardware_busy
            || self.controls_ui.ja11_loading
            || self.controls_ui.ja11_working
            || field.value.is_none()
        {
            if let Some(window) = window {
                self.sync_ja11_ui(window, cx);
            }
            return;
        }
        let Some(current) = field.value else {
            return;
        };
        if target == current {
            if let Some(window) = window {
                self.sync_ja11_ui(window, cx);
            }
            return;
        }
        let max = if key == "volume" { 60 } else { 1 };
        if !(0..=max).contains(&target) {
            return;
        }
        if key == "volume" && target > current + 10 {
            if let Some(window) = window {
                if let Some(field) = self.controls_ui.ja11.get_mut(key) {
                    field.draft = Some(current);
                }
                self.sync_ja11_ui(window, cx);
            }
            let value = current.to_string();
            let target_text = target.to_string();
            let message = self.tr_args(
                "device:ja11Controls.increaseVolumeConfirmation",
                &[("value", &value), ("target", &target_text)],
            );
            self.open_confirm(
                ConfirmState {
                    title: self.t("device:ja11Controls.increaseOutputVolume"),
                    message,
                    confirm_label: self.t("device:ja11Controls.increaseVolume"),
                    cancel_label: self.t("shell:actions.cancel"),
                    danger: false,
                    action: ConfirmAction::Ja11Control {
                        key: key.to_string(),
                        target,
                    },
                },
                cx,
            );
            return;
        }
        self.apply_ja11_control(key, target, cx);
    }

    pub(super) fn apply_ja11_control(&mut self, key: &str, target: i32, cx: &mut Context<Self>) {
        if self.hardware_busy || self.controls_ui.ja11_working {
            return;
        }
        if let Some(field) = self.controls_ui.ja11.get_mut(key) {
            field.draft = Some(target);
            field.error = None;
        }
        self.controls_ui.ja11_working = true;
        self.controls_ui.ja11_error = None;
        cx.notify();
        if self.selected_real_device_index().is_none() {
            let Some(index) = self.selected_sim_device_index() else {
                self.controls_ui.ja11_working = false;
                return;
            };
            let result = self.sim_devices.get_mut(index).map_or_else(
                || Err("Simulated device is no longer available".to_string()),
                |device| device.set_ja11(key, Some(target)),
            );
            self.controls_ui.ja11_working = false;
            match result {
                Ok(actual) => {
                    self.controls_ui.ja11.insert(
                        key.to_string(),
                        ControlField {
                            value: Some(actual),
                            draft: Some(actual),
                            error: None,
                        },
                    );
                }
                Err(error) => {
                    let message = self.tr_args(
                        "device:ja11Controls.unknownOutcome",
                        &[("target", &target.to_string()), ("error", &error)],
                    );
                    self.controls_ui.ja11.insert(
                        key.to_string(),
                        ControlField {
                            value: None,
                            draft: Some(target),
                            error: Some(message.to_string()),
                        },
                    );
                }
            }
            cx.notify();
            return;
        }
        let Some(path) = self.selected_device.clone() else {
            self.controls_ui.ja11_working = false;
            return;
        };
        let Some((vendor_id, product_id)) = self.selected_real_identity() else {
            self.controls_ui.ja11_working = false;
            return;
        };
        let key_owned = key.to_string();
        let key_for_done = key.to_string();
        let path_for_done = path.clone();
        let started = self.spawn_hardware_task(
            cx,
            move || -> Result<Option<u8>, String> {
                crate::hardware::verify_identity(&path, vendor_id, product_id)?;
                crate::hardware::ja11_control(&path, &key_owned, Some(target as u8))
            },
            move |this, result, window, cx| {
                if !this.connected
                    || this.selected_device.as_deref() != Some(path_for_done.as_str())
                {
                    return;
                }
                this.controls_ui.ja11_working = false;
                let key = key_for_done.as_str();
                match result {
                    Ok(Some(actual)) => {
                        let actual = i32::from(actual);
                        this.controls_ui.ja11.insert(
                            key.to_string(),
                            ControlField {
                                value: Some(actual),
                                draft: Some(actual),
                                error: None,
                            },
                        );
                    }
                    Ok(None) => {
                        let target_text = target.to_string();
                        let message = this.tr_args(
                            "device:ja11Controls.unverifiedWrite",
                            &[("target", &target_text)],
                        );
                        this.controls_ui.ja11.insert(
                            key.to_string(),
                            ControlField {
                                value: None,
                                draft: Some(target),
                                error: Some(message.to_string()),
                            },
                        );
                        let label = this.ja11_control_label(key);
                        let status = this.tr_args(
                            "device:ja11Controls.controlStatus",
                            &[("key", label.as_ref()), ("message", message.as_ref())],
                        );
                        this.show_toast(status, ToastKind::Error, cx);
                    }
                    Err(error) => {
                        let target_text = target.to_string();
                        let message = this.tr_args(
                            "device:ja11Controls.unknownOutcome",
                            &[("target", &target_text), ("error", &error)],
                        );
                        this.controls_ui.ja11.insert(
                            key.to_string(),
                            ControlField {
                                value: None,
                                draft: Some(target),
                                error: Some(message.to_string()),
                            },
                        );
                        let handled = this.handle_hardware_failure(
                            "device:ja11Controls.verificationFailed",
                            "device:useDeviceSession.disconnectedFromDevice",
                            error.clone(),
                            window,
                            cx,
                        );
                        if !handled && this.connected {
                            let label = this.ja11_control_label(key);
                            let status = this.tr_args(
                                "device:ja11Controls.verificationFailed",
                                &[("key", label.as_ref()), ("error", &error)],
                            );
                            this.show_toast(status, ToastKind::Error, cx);
                        }
                    }
                }
                this.sync_ja11_ui(window, cx);
                cx.notify();
            },
        );
        if !started {
            self.controls_ui.ja11_working = false;
        }
    }

    fn ja11_control_label(&self, key: &str) -> SharedString {
        match key {
            "microphone" => self.t("device:ja11Controls.inlineMicrophone"),
            "uac" => self.t("device:ja11Controls.usbAudioMode"),
            _ => self.t("device:ja11Controls.outputVolume"),
        }
    }

    pub(super) fn sync_ja11_ui(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .selected_sim_device()
            .and_then(|device| device.controls)
            != Some(glacier_core::device::Controls::Ja11)
        {
            return;
        }
        let volume = self.ja11_field("volume").draft.unwrap_or(0) as f32;
        self.ja11_volume_slider.update(cx, |slider, cx| {
            slider.set_value(volume, window, cx);
        });
    }

    // ── Cayin RU3 ─────────────────────────────────────────────────────────

    pub(super) fn cayin_field(&self, key: &str) -> ControlField {
        self.controls_ui.cayin.get(key).cloned().unwrap_or_default()
    }

    pub(super) fn refresh_cayin_controls(&mut self, cx: &mut Context<Self>) {
        let Some(device) = self.selected_sim_device().cloned() else {
            return;
        };
        if device.controls != Some(glacier_core::device::Controls::Cayin)
            || self.controls_ui.cayin_loading
        {
            return;
        }
        let previous_work_mode = self.controls_ui.cayin.get("work_mode").cloned();
        if self.selected_real_device_index().is_none() {
            let mut fields = BTreeMap::new();
            for key in CAYIN_READABLE {
                let value = cayin_sim_value(&device.cayin, key);
                fields.insert(
                    key.to_string(),
                    ControlField {
                        value: Some(value),
                        draft: Some(value),
                        error: None,
                    },
                );
            }
            if let Some(work_mode) = previous_work_mode {
                fields.insert("work_mode".to_string(), work_mode);
            }
            self.controls_ui.cayin = fields;
            self.controls_ui.cayin_loading = false;
            self.controls_ui.cayin_error = None;
            cx.notify();
            return;
        }
        let Some(path) = self.selected_device.clone() else {
            return;
        };
        let Some((vendor_id, product_id)) = self.selected_real_identity() else {
            return;
        };
        self.controls_ui.cayin_loading = true;
        self.controls_ui.cayin_error = None;
        let mut cleared = BTreeMap::new();
        for key in CAYIN_READABLE {
            cleared.insert(key.to_string(), ControlField::default());
        }
        if let Some(work_mode) = previous_work_mode {
            cleared.insert("work_mode".to_string(), work_mode);
        }
        self.controls_ui.cayin = cleared;
        cx.notify();
        let path_for_done = path.clone();
        self.spawn_background_task(
            cx,
            move || -> Result<crate::hardware::CayinReadResults, String> {
                crate::hardware::verify_identity(&path, vendor_id, product_id)?;
                crate::hardware::cayin_read_all(&path)
            },
            move |this, result, window, cx| {
                if !this.connected
                    || this.selected_device.as_deref() != Some(path_for_done.as_str())
                {
                    return;
                }
                this.controls_ui.cayin_loading = false;
                match result {
                    Ok(results) => {
                        let mut disconnection = None;
                        for (key, result) in results {
                            match result {
                                Ok(value) => {
                                    let value = i32::from(value);
                                    this.controls_ui.cayin.insert(
                                        key,
                                        ControlField {
                                            value: Some(value),
                                            draft: Some(value),
                                            error: None,
                                        },
                                    );
                                }
                                Err(error) => {
                                    if disconnection.is_none()
                                        && glacier_core::error::is_disconnection(&error)
                                    {
                                        disconnection = Some(error.clone());
                                    }
                                    this.controls_ui.cayin.insert(
                                        key,
                                        ControlField {
                                            value: None,
                                            draft: None,
                                            error: Some(error),
                                        },
                                    );
                                }
                            }
                        }
                        if let Some(error) = disconnection {
                            let _ = this.handle_hardware_failure(
                                "device:useDeviceSession.disconnectedFromDevice",
                                "device:useDeviceSession.disconnectedFromDevice",
                                error,
                                window,
                                cx,
                            );
                        }
                    }
                    Err(error) => {
                        let message = this
                            .tr_args("device:cayinControls.unknownOutcome", &[("error", &error)]);
                        this.controls_ui.cayin_error = Some(message.to_string());
                        let _ = this.handle_hardware_failure(
                            "device:useDeviceSession.disconnectedFromDevice",
                            "device:useDeviceSession.disconnectedFromDevice",
                            error,
                            window,
                            cx,
                        );
                    }
                }
                this.sync_cayin_ui(window, cx);
                cx.notify();
            },
        );
    }

    pub(super) fn set_cayin_draft(&mut self, control: &str, value: i32, cx: &mut Context<Self>) {
        if let Some(field) = self.controls_ui.cayin.get_mut(control) {
            field.draft = Some(value);
            cx.notify();
        }
    }

    pub(super) fn request_cayin_change(
        &mut self,
        control: &str,
        target: i32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let field = self.cayin_field(control);
        if self.hardware_busy || self.controls_ui.cayin_loading || self.controls_ui.cayin_working {
            self.sync_cayin_ui(window, cx);
            return;
        }
        if control != "work_mode" && field.value.is_none() {
            self.sync_cayin_ui(window, cx);
            return;
        }
        if field.value == Some(target) {
            self.sync_cayin_ui(window, cx);
            return;
        }
        if control == "theme" && target == 1 {
            self.sync_cayin_ui(window, cx);
            return;
        }
        let confirmation =
            if control == "volume" && field.value.is_some_and(|value| target > value + 10) {
                let value = field.value.unwrap_or(0).to_string();
                let target_text = target.to_string();
                Some((
                    "device:cayinControls.volumeConfirmTitle",
                    self.tr_args(
                        "device:cayinControls.volumeConfirm",
                        &[("value", &value), ("target", &target_text)],
                    ),
                ))
            } else if control == "output_mode" {
                Some((
                    "device:cayinControls.outputModeConfirmTitle",
                    self.t("device:cayinControls.outputModeConfirm"),
                ))
            } else if control == "uac" {
                Some((
                    "device:cayinControls.uacConfirmTitle",
                    self.t("device:cayinControls.uacConfirm"),
                ))
            } else {
                None
            };
        if let Some((title_key, message)) = confirmation {
            if let Some(field) = self.controls_ui.cayin.get_mut(control) {
                field.draft = field.value;
            }
            self.sync_cayin_ui(window, cx);
            self.open_confirm(
                ConfirmState {
                    title: self.t(title_key),
                    message,
                    confirm_label: self.t("device:cayinControls.apply"),
                    cancel_label: self.t("shell:actions.cancel"),
                    danger: false,
                    action: ConfirmAction::CayinControl {
                        control: control.to_string(),
                        target,
                    },
                },
                cx,
            );
            return;
        }
        self.apply_cayin_control(control, target, window, cx);
    }

    pub(super) fn apply_cayin_control(
        &mut self,
        control: &str,
        target: i32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.hardware_busy || self.controls_ui.cayin_working {
            return;
        }
        if control != "work_mode" && self.cayin_field(control).value.is_none() {
            self.sync_cayin_ui(window, cx);
            return;
        }
        if let Some(field) = self.controls_ui.cayin.get_mut(control) {
            field.draft = Some(target);
            field.error = None;
        }
        self.controls_ui.cayin_working = true;
        self.controls_ui.cayin_error = None;
        cx.notify();
        if self.selected_real_device_index().is_none() {
            let result = self.selected_sim_device_index().map_or_else(
                || Err("Simulated device is no longer available".to_string()),
                |index| {
                    self.sim_devices
                        .get_mut(index)
                        .ok_or_else(|| "Simulated device is no longer available".to_string())
                        .and_then(|device| device.cayin_control(control, Some(target)))
                },
            );
            self.controls_ui.cayin_working = false;
            match result {
                Ok(Some(actual)) => {
                    self.controls_ui.cayin.insert(
                        control.to_string(),
                        ControlField {
                            value: Some(actual),
                            draft: Some(actual),
                            error: None,
                        },
                    );
                }
                Ok(None) if control == "work_mode" || control == "uac" => {
                    self.controls_ui.cayin.insert(
                        control.to_string(),
                        ControlField {
                            value: Some(target),
                            draft: Some(target),
                            error: None,
                        },
                    );
                }
                Ok(None) => {
                    let message = self.tr_args(
                        "device:cayinControls.unverified",
                        &[("target", &target.to_string())],
                    );
                    self.controls_ui.cayin.insert(
                        control.to_string(),
                        ControlField {
                            value: None,
                            draft: Some(target),
                            error: Some(message.to_string()),
                        },
                    );
                    self.show_toast(message, ToastKind::Error, cx);
                }
                Err(error) => {
                    let message =
                        self.tr_args("device:cayinControls.unknownOutcome", &[("error", &error)]);
                    self.controls_ui.cayin.insert(
                        control.to_string(),
                        ControlField {
                            value: None,
                            draft: Some(target),
                            error: Some(message.to_string()),
                        },
                    );
                    self.show_toast(message, ToastKind::Error, cx);
                }
            }
            self.sync_cayin_ui(window, cx);
            cx.notify();
            return;
        }
        let Some(path) = self.selected_device.clone() else {
            self.controls_ui.cayin_working = false;
            return;
        };
        let Some((vendor_id, product_id)) = self.selected_real_identity() else {
            self.controls_ui.cayin_working = false;
            return;
        };
        let control_owned = control.to_string();
        let control_for_done = control.to_string();
        let path_for_done = path.clone();
        let started = self.spawn_hardware_task(
            cx,
            move || -> Result<Option<i16>, String> {
                crate::hardware::verify_identity(&path, vendor_id, product_id)?;
                crate::hardware::cayin_control(&path, &control_owned, Some(target as i16))
            },
            move |this, result, window, cx| {
                if !this.connected
                    || this.selected_device.as_deref() != Some(path_for_done.as_str())
                {
                    return;
                }
                this.controls_ui.cayin_working = false;
                let control = control_for_done.as_str();
                match result {
                    Ok(Some(actual)) => {
                        let actual = i32::from(actual);
                        this.controls_ui.cayin.insert(
                            control.to_string(),
                            ControlField {
                                value: Some(actual),
                                draft: Some(actual),
                                error: None,
                            },
                        );
                    }
                    Ok(None) if control == "work_mode" || control == "uac" => {
                        this.controls_ui.cayin.insert(
                            control.to_string(),
                            ControlField {
                                value: Some(target),
                                draft: Some(target),
                                error: None,
                            },
                        );
                        if control == "uac" {
                            this.disconnect_simulated(window, cx);
                            return;
                        }
                    }
                    Ok(None) => {
                        let message = this.tr_args(
                            "device:cayinControls.unverified",
                            &[("target", &target.to_string())],
                        );
                        this.controls_ui.cayin.insert(
                            control.to_string(),
                            ControlField {
                                value: None,
                                draft: Some(target),
                                error: Some(message.to_string()),
                            },
                        );
                        this.show_toast(message, ToastKind::Error, cx);
                    }
                    Err(error) => {
                        let handled = this.handle_hardware_failure(
                            "device:cayinControls.unknownOutcome",
                            "device:useDeviceSession.disconnectedFromDevice",
                            error.clone(),
                            window,
                            cx,
                        );
                        if !handled {
                            let message = this.tr_args(
                                "device:cayinControls.unknownOutcome",
                                &[("error", &error)],
                            );
                            this.controls_ui.cayin.insert(
                                control.to_string(),
                                ControlField {
                                    value: None,
                                    draft: Some(target),
                                    error: Some(message.to_string()),
                                },
                            );
                            this.show_toast(message, ToastKind::Error, cx);
                        }
                    }
                }
                if this.connected {
                    this.sync_cayin_ui(window, cx);
                }
                cx.notify();
            },
        );
        if !started {
            self.controls_ui.cayin_working = false;
        }
    }

    pub(super) fn sync_cayin_ui(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .selected_sim_device()
            .and_then(|device| device.controls)
            != Some(glacier_core::device::Controls::Cayin)
        {
            return;
        }
        let not_loaded = self.t("device:cayinControls.notLoaded");
        let eq_base = cayin_eq_mode_items(&self.translator);
        let mut eq_items = vec![not_loaded.clone()];
        eq_items.extend(eq_base.iter().cloned());
        let eq_selected = self
            .cayin_field("eq_mode")
            .draft
            .and_then(|value| eq_base.get(value as usize).cloned())
            .unwrap_or_else(|| not_loaded.clone());
        self.cayin_eq_mode_select.update(cx, |select, cx| {
            select.set_items(eq_items, window, cx);
            select.set_selected_value(&eq_selected, window, cx);
        });
        let filter_base = cayin_filter_items(&self.translator);
        let mut filter_items = vec![not_loaded.clone()];
        filter_items.extend(filter_base.iter().cloned());
        let filter_selected = self
            .cayin_field("filter")
            .draft
            .and_then(|value| filter_base.get(value as usize).cloned())
            .unwrap_or_else(|| not_loaded.clone());
        self.cayin_filter_select.update(cx, |select, cx| {
            select.set_items(filter_items, window, cx);
            select.set_selected_value(&filter_selected, window, cx);
        });
        let auto_base = cayin_auto_off_items(&self.translator);
        let mut auto_items = vec![not_loaded.clone()];
        auto_items.extend(auto_base.iter().cloned());
        let auto_selected = self
            .cayin_field("auto_off")
            .draft
            .and_then(|value| auto_base.get(value as usize).cloned())
            .unwrap_or(not_loaded);
        self.cayin_auto_off_select.update(cx, |select, cx| {
            select.set_items(auto_items, window, cx);
            select.set_selected_value(&auto_selected, window, cx);
        });
        let volume = self.cayin_field("volume");
        self.cayin_volume_slider.update(cx, |slider, cx| {
            slider.set_value(
                volume.draft.or(volume.value).unwrap_or(0) as f32,
                window,
                cx,
            );
        });
        let balance = self.cayin_field("balance");
        self.cayin_balance_slider.update(cx, |slider, cx| {
            slider.set_value(
                balance.draft.or(balance.value).unwrap_or(0) as f32,
                window,
                cx,
            );
        });
        let brightness = self.cayin_field("brightness");
        self.cayin_brightness_slider.update(cx, |slider, cx| {
            slider.set_value(
                brightness.draft.or(brightness.value).unwrap_or(1) as f32,
                window,
                cx,
            );
        });
    }

    // ── Melody ────────────────────────────────────────────────────────────

    pub(super) fn sync_melody_ui(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .selected_sim_device()
            .and_then(|device| device.controls)
            != Some(glacier_core::device::Controls::Melody)
        {
            return;
        }
        let unknown = self.t("device:melodyControls.unknownPreset");
        let mut items = vec![unknown.clone()];
        items.extend(melody_preset_items(&self.translator));
        let selected = self
            .melody_ui
            .preset
            .and_then(|preset| {
                MELODY_PRESETS
                    .iter()
                    .position(|value| *value == i32::from(preset))
                    .and_then(|index| items.get(index + 1).cloned())
            })
            .unwrap_or(unknown);
        self.melody_preset_select.update(cx, |select, cx| {
            select.set_items(items, window, cx);
            select.set_selected_value(&selected, window, cx);
        });
    }

    // ── Shared rendering helpers ──────────────────────────────────────────

    fn device_card(children: Vec<AnyElement>) -> Div {
        let mut card = v_flex()
            .w_full()
            .flex_col()
            .rounded(px(10.))
            .border_1()
            .border_color(design::border())
            .bg(design::card())
            .overflow_hidden();
        for child in children {
            card = card.child(child);
        }
        card
    }

    fn device_info_block(title: SharedString, desc: SharedString, error: bool) -> Div {
        let desc_color = if error {
            design::destructive_foreground()
        } else {
            design::muted()
        };
        v_flex()
            .flex_1()
            .min_w(px(0.))
            .gap(px(4.))
            .child(
                div()
                    .text_size(px(TYPE_LABEL))
                    .font_medium()
                    .text_color(design::text())
                    .child(title),
            )
            .child(
                div()
                    .text_size(px(TYPE_SMALL))
                    .line_height(relative(1.5))
                    .text_color(desc_color)
                    .child(desc),
            )
    }

    #[allow(clippy::too_many_arguments)]
    fn device_select_row(
        &self,
        title: SharedString,
        desc: SharedString,
        desc_error: bool,
        state: &Entity<SelectState<Vec<SharedString>>>,
        width: f32,
        bordered: bool,
        disabled: bool,
    ) -> Div {
        let mut row = h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap(px(16.))
            .px(px(16.))
            .py(px(16.))
            .child(Self::device_info_block(title.clone(), desc, desc_error))
            .child(
                div().w(px(width)).flex_none().child(
                    Select::new(state)
                        .disabled(disabled)
                        .accessibility_label(title)
                        .w_full()
                        .h(px(36.))
                        .px(px(10.))
                        .rounded(px(6.))
                        .bg(design::field())
                        .border_color(design::input_border())
                        .text_color(design::text())
                        .text_size(px(TYPE_LABEL)),
                ),
            );
        if bordered {
            row = row.border_b_1().border_color(design::border_subtle());
        }
        row
    }

    #[allow(clippy::too_many_arguments)]
    fn device_slider_row(
        &self,
        title: SharedString,
        desc: SharedString,
        desc_error: bool,
        value: SharedString,
        slider: &Entity<SliderState>,
        bordered: bool,
        disabled: bool,
    ) -> Div {
        let mut row = v_flex()
            .w_full()
            .gap(px(10.))
            .px(px(16.))
            .py(px(14.))
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(Self::device_info_block(title.clone(), desc, desc_error))
                    .child(
                        div()
                            .text_size(px(TYPE_LABEL))
                            .text_color(design::text())
                            .child(value),
                    ),
            )
            .child(
                Slider::new(slider)
                    .disabled(disabled)
                    .accessibility_label(title),
            );
        if bordered {
            row = row.border_b_1().border_color(design::border_subtle());
        }
        row
    }

    #[allow(clippy::too_many_arguments)]
    fn device_segmented_row(
        &self,
        id_prefix: &'static str,
        title: SharedString,
        desc: SharedString,
        desc_error: bool,
        options: Vec<(&'static str, SharedString)>,
        current: &'static str,
        disabled: bool,
        cx: &mut Context<Self>,
        on_change: fn(&mut Self, &'static str, &mut Window, &mut Context<Self>),
    ) -> Div {
        let muted = design::muted();
        let foreground = design::text();
        let mut group = h_flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .p(px(2.))
            .rounded(px(6.))
            .bg(design::accent());
        for (index, (value, label)) in options.into_iter().enumerate() {
            let active = value == current;
            let mut button = Button::new((id_prefix, index))
                .h(px(32.))
                .px(px(10.))
                .rounded(px(4.))
                .disabled(disabled)
                .selected(active)
                .accessibility_label(label.clone())
                .on_click(
                    cx.listener(move |this, _, window, cx| on_change(this, value, window, cx)),
                )
                .child(
                    div()
                        .text_size(px(TYPE_SMALL))
                        .text_color(if active { foreground } else { muted })
                        .child(label),
                );
            button = if active {
                button.secondary()
            } else {
                button.ghost()
            };
            group = group.child(button);
        }
        h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap(px(16.))
            .px(px(16.))
            .py(px(16.))
            .border_b_1()
            .border_color(design::border_subtle())
            .child(Self::device_info_block(title, desc, desc_error))
            .child(group)
    }

    fn note_refresh_row(
        &self,
        note: SharedString,
        refresh_label: SharedString,
        disabled: bool,
        id: &'static str,
        on_refresh: fn(&mut Self, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) -> Div {
        h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .px(px(4.))
            .child(
                div()
                    .flex_1()
                    .text_size(px(TYPE_SMALL))
                    .line_height(relative(1.5))
                    .text_color(design::muted())
                    .child(note),
            )
            .child(
                Button::new(id)
                    .ghost()
                    .disabled(disabled)
                    .h(px(28.))
                    .w(px(28.))
                    .p(px(0.))
                    .rounded(px(6.))
                    .accessibility_label(refresh_label)
                    .on_click(cx.listener(move |this, _, _, cx| on_refresh(this, cx)))
                    .child(
                        Icon::new(AssetIcon::RotateCw)
                            .with_size(px(16.))
                            .text_color(design::muted()),
                    ),
            )
    }

    // ── Dawn Pro rendering ────────────────────────────────────────────────

    pub(super) fn render_dawn_controls(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(device) = self.selected_sim_device() else {
            return div().into_any_element();
        };
        if device.controls != Some(glacier_core::device::Controls::DawnPro) {
            return div().into_any_element();
        }
        let muted = design::muted();
        let ui = &self.controls_ui.dawn;
        let busy = self.hardware_busy || ui.loading || ui.working;
        let note = if ui.loading {
            self.t("device:dawnProControls.readingSettings")
        } else {
            self.t("device:dawnProControls.changesApplyImmediately")
        };
        let refresh_label = self.t("device:dawnProControls.refreshSettings");
        let header = self.note_refresh_row(
            note,
            refresh_label,
            busy,
            "dawn-refresh",
            |this, cx| this.refresh_dawn_controls(cx),
            cx,
        );
        let mut content = v_flex().w_full().flex_col().gap(px(12.)).child(header);
        if let Some(error) = &ui.error {
            content = content.child(
                div()
                    .w_full()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(design::destructive_foreground().opacity(0.4))
                    .px(px(12.))
                    .py(px(10.))
                    .text_size(px(TYPE_SMALL))
                    .text_color(design::destructive_foreground())
                    .child(self.tr_args(
                        "device:dawnProControls.updateFailed",
                        &[("error", error), ("err", error)],
                    )),
            );
        }
        let Some(state) = ui.snapshot.clone() else {
            if let Some(error) = &ui.error {
                return content
                    .child(
                        v_flex()
                            .w_full()
                            .rounded(px(10.))
                            .border_1()
                            .border_color(design::destructive_foreground().opacity(0.4))
                            .p(px(16.))
                            .gap(px(6.))
                            .child(
                                div()
                                    .text_size(px(TYPE_LABEL))
                                    .font_medium()
                                    .text_color(design::text())
                                    .child(
                                        self.t(
                                            "device:dawnProControls.couldNotLoadDawnProControls",
                                        ),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(TYPE_SMALL))
                                    .text_color(design::destructive_foreground())
                                    .child(error.clone()),
                            ),
                    )
                    .into_any_element();
            }
            return content
                .child(
                    v_flex()
                        .w_full()
                        .items_center()
                        .gap(px(8.))
                        .rounded(px(10.))
                        .border_1()
                        .border_color(design::border())
                        .bg(design::card())
                        .p(px(24.))
                        .child(
                            div()
                                .text_size(px(TYPE_BODY))
                                .font_semibold()
                                .text_color(design::text())
                                .child(self.t("device:dawnProControls.readingDawnProSettings")),
                        )
                        .child(
                            div()
                                .text_size(px(TYPE_SMALL))
                                .text_color(muted)
                                .child(self.t("device:dawnProControls.loadingDescription")),
                        ),
                )
                .into_any_element();
        };
        let filter_title = self.t("device:dawnProControls.reconstructionFilter");
        let filter_desc = self.t("device:dawnProControls.filterDescription");
        let gain_title = self.t("device:dawnProControls.gain");
        let gain_desc = self.t("device:dawnProControls.gainDescription");
        let low = self.t("device:dawnProControls.low");
        let high = self.t("device:dawnProControls.high");
        let volume_title = self.t("device:dawnProControls.dacVolume");
        let volume_desc = self.t("device:dawnProControls.volumeDescription");
        let step = ui.volume_draft.unwrap_or(state.volume_step);
        let volume_value = SharedString::from(format!("{step}/60"));
        let raw = dawn_volume_raw(step as u8);
        let code = SharedString::from(format!("{raw:02X}"));
        let attenuation = self.tr_args(
            "device:dawnProControls.attenuationCode",
            &[("code", code.as_ref())],
        );
        let led_title = self.t("device:dawnProControls.indicatorLed");
        let led_desc = self.t("device:dawnProControls.ledDescription");
        let filter_row = self.device_select_row(
            filter_title,
            filter_desc,
            false,
            &self.dawn_filter_select,
            240.0,
            true,
            busy,
        );
        let gain_row = self.device_segmented_row(
            "dawn-gain",
            gain_title,
            gain_desc,
            false,
            vec![("low", low), ("high", high)],
            if state.high_gain { "high" } else { "low" },
            busy,
            cx,
            |this, value, window, cx| {
                this.request_dawn_control("gain", i32::from(value == "high"), window, cx);
            },
        );
        let volume_row = self
            .device_slider_row(
                volume_title,
                volume_desc,
                false,
                volume_value,
                &self.dawn_volume_slider,
                true,
                busy,
            )
            .child(
                div()
                    .px(px(16.))
                    .pb(px(14.))
                    .text_size(px(TYPE_SMALL))
                    .text_color(muted)
                    .child(attenuation),
            );
        let led_row = self.device_select_row(
            led_title,
            led_desc,
            false,
            &self.dawn_led_select,
            240.0,
            false,
            busy,
        );
        content
            .child(Self::device_card(vec![
                filter_row.into_any_element(),
                self.render_filter_response_section(
                    match state.filter {
                        0 => "FAST-LL",
                        1 => "FAST-PC",
                        2 => "Slow-LL",
                        3 => "Slow-PC",
                        _ => "NON-OS",
                    },
                    cx,
                )
                .into_any_element(),
                gain_row.into_any_element(),
                volume_row.into_any_element(),
                led_row.into_any_element(),
            ]))
            .into_any_element()
    }

    // ── JA11 rendering ────────────────────────────────────────────────────

    pub(super) fn render_ja11_controls(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(device) = self.selected_sim_device() else {
            return div().into_any_element();
        };
        if device.controls != Some(glacier_core::device::Controls::Ja11) {
            return div().into_any_element();
        }
        let muted = design::muted();
        let loading = self.controls_ui.ja11_loading;
        let working = self.controls_ui.ja11_working;
        let busy = self.hardware_busy || loading || working;
        let note = if self.is_simulated_selected() {
            self.t("device:ja11Controls.simulationDescription")
        } else {
            self.t("device:ja11Controls.changesApplyImmediately")
        };
        let refresh_label = self.t("device:ja11Controls.refreshSettings");
        let header = self.note_refresh_row(
            note,
            refresh_label,
            busy,
            "ja11-refresh",
            |this, cx| this.refresh_ja11_controls(cx),
            cx,
        );
        let mic_title = self.t("device:ja11Controls.inlineMicrophone");
        let mic_field = self.ja11_field("microphone");
        let mic_unknown = mic_field.value.is_none();
        let mic_pending = !mic_unknown && mic_field.draft != mic_field.value;
        let mic_disabled = busy || mic_unknown;
        let mic_desc = if let Some(error) = &mic_field.error {
            self.tr_args(
                "device:ja11Controls.verificationFailed",
                &[("key", mic_title.as_ref()), ("error", error)],
            )
        } else if mic_unknown {
            self.t("device:ja11Controls.notLoaded")
        } else if mic_pending {
            self.t("device:ja11Controls.applying")
        } else {
            self.t("device:ja11Controls.mayBrieflyDisconnect")
        };
        let weak = cx.entity().downgrade();
        let mic_switch = Switch::new("ja11-microphone")
            .with_size(Size::Large)
            .checked(mic_field.draft == Some(1))
            .disabled(mic_disabled)
            .accessibility_label(mic_title.clone())
            .on_change(move |next, _window, cx| {
                let value = if *next { 1 } else { 0 };
                let _ = weak.update(cx, |this, cx| {
                    this.request_ja11_change("microphone", value, None, cx);
                });
            });
        let mic_row = h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap(px(16.))
            .px(px(16.))
            .py(px(16.))
            .border_b_1()
            .border_color(design::border_subtle())
            .child(Self::device_info_block(
                mic_title,
                mic_desc,
                mic_field.error.is_some(),
            ))
            .child(mic_switch);
        let uac_title = self.t("device:ja11Controls.usbAudioMode");
        let uac = self.ja11_field("uac");
        let uac_desc = if let Some(error) = &uac.error {
            SharedString::from(
                self.tr_args(
                    "device:ja11Controls.verificationFailed",
                    &[("key", uac_title.as_ref()), ("error", error)],
                )
                .to_string(),
            )
        } else if uac.value.is_none() {
            self.t("device:ja11Controls.notLoaded")
        } else if uac.draft != uac.value {
            self.t("device:ja11Controls.applying")
        } else {
            self.t("device:ja11Controls.mayBrieflyDisconnect")
        };
        let uac_current = match uac.draft {
            Some(0) => "0",
            Some(1) => "1",
            _ => "",
        };
        let uac_row = self.device_segmented_row(
            "ja11-uac",
            uac_title,
            uac_desc,
            uac.error.is_some(),
            vec![
                ("0", SharedString::from("UAC 1.0")),
                ("1", SharedString::from("UAC 2.0")),
            ],
            uac_current,
            busy || uac.value.is_none(),
            cx,
            |this, value, window, cx| {
                this.request_ja11_change("uac", i32::from(value == "1"), Some(window), cx);
            },
        );
        let volume_title = self.t("device:ja11Controls.outputVolume");
        let volume = self.ja11_field("volume");
        let volume_unknown = volume.value.is_none();
        let volume_pending = !volume_unknown && volume.draft != volume.value;
        let volume_desc = if let Some(error) = &volume.error {
            SharedString::from(
                self.tr_args(
                    "device:ja11Controls.verificationFailed",
                    &[("key", volume_title.as_ref()), ("error", error)],
                )
                .to_string(),
            )
        } else if volume_unknown {
            self.t("device:ja11Controls.notLoaded")
        } else if volume_pending {
            self.t("device:ja11Controls.applying")
        } else {
            self.t("device:ja11Controls.deviceOutputLevel")
        };
        let volume_value = match volume.draft {
            Some(value) => SharedString::from(format!("{value} / 60")),
            None => self.t("device:ja11Controls.notLoaded"),
        };
        let volume_row = self.device_slider_row(
            volume_title,
            volume_desc,
            volume.error.is_some(),
            volume_value,
            &self.ja11_volume_slider,
            false,
            busy || volume_unknown,
        );
        let mut content = v_flex().w_full().flex_col().gap(px(12.)).child(header);
        if let Some(error) = &self.controls_ui.ja11_error {
            content = content.child(
                div()
                    .w_full()
                    .text_size(px(TYPE_SMALL))
                    .text_color(design::destructive_foreground())
                    .child(error.clone()),
            );
        }
        let _ = muted;
        content
            .child(Self::device_card(vec![
                mic_row.into_any_element(),
                uac_row.into_any_element(),
                volume_row.into_any_element(),
            ]))
            .into_any_element()
    }

    // ── Cayin rendering ───────────────────────────────────────────────────

    pub(super) fn render_cayin_controls(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(device) = self.selected_sim_device() else {
            return div().into_any_element();
        };
        if device.controls != Some(glacier_core::device::Controls::Cayin) {
            return div().into_any_element();
        }
        let loading = self.controls_ui.cayin_loading;
        let working = self.controls_ui.cayin_working;
        let busy = self.hardware_busy || loading || working;
        let note = self.t("device:cayinControls.changesApplyImmediately");
        let refresh_label = self.t("device:cayinControls.refresh");
        let header = self.note_refresh_row(
            note,
            refresh_label,
            busy,
            "cayin-refresh",
            |this, cx| this.refresh_cayin_controls(cx),
            cx,
        );
        let desc = |key: &str, fallback: Option<SharedString>| -> (SharedString, bool) {
            let field = self.cayin_field(key);
            if let Some(error) = field.error {
                return (SharedString::from(error), true);
            }
            if key != "work_mode" && field.value.is_none() {
                return (self.t("device:cayinControls.notLoaded"), false);
            }
            (fallback.unwrap_or_default(), false)
        };
        let (eq_desc, eq_err) = desc(
            "eq_mode",
            Some(self.t("device:cayinControls.eqModeDescription")),
        );
        let eq_mode = self.device_select_row(
            self.t("device:cayinControls.eqMode"),
            eq_desc,
            eq_err,
            &self.cayin_eq_mode_select,
            240.0,
            true,
            busy || self.cayin_field("eq_mode").value.is_none(),
        );
        let (volume_desc, volume_err) = desc("volume", None);
        let volume = self.cayin_field("volume");
        let volume_text = volume.draft.map_or_else(
            || self.t("device:cayinControls.notLoaded"),
            |v| SharedString::from(v.to_string()),
        );
        let volume_row = self.device_slider_row(
            self.t("device:cayinControls.volume"),
            volume_desc,
            volume_err,
            volume_text,
            &self.cayin_volume_slider,
            true,
            busy || volume.value.is_none(),
        );
        let (work_desc, work_err) = desc(
            "work_mode",
            Some(self.t("device:cayinControls.workModeDescription")),
        );
        let work_field = self.cayin_field("work_mode");
        let work_current = match work_field.draft {
            Some(0) => "0",
            Some(1) => "1",
            _ => "",
        };
        let work_mode = self.device_segmented_row(
            "cayin-work",
            self.t("device:cayinControls.workMode"),
            work_desc,
            work_err,
            vec![
                ("0", self.t("device:cayinControls.std")),
                ("1", self.t("device:cayinControls.hyp")),
            ],
            work_current,
            busy,
            cx,
            |this, value, window, cx| {
                this.request_cayin_change("work_mode", i32::from(value == "1"), window, cx);
            },
        );
        let (output_desc, output_err) = desc(
            "output_mode",
            Some(self.t("device:cayinControls.outputModeDescription")),
        );
        let output = self.cayin_field("output_mode");
        let output_current = match output.draft {
            Some(0) => "0",
            Some(1) => "1",
            _ => "",
        };
        let output_mode = self.device_segmented_row(
            "cayin-output",
            self.t("device:cayinControls.outputMode"),
            output_desc,
            output_err,
            vec![
                ("0", self.t("device:cayinControls.po")),
                ("1", self.t("device:cayinControls.lo")),
            ],
            output_current,
            busy || output.value.is_none(),
            cx,
            |this, value, window, cx| {
                this.request_cayin_change("output_mode", i32::from(value == "1"), window, cx);
            },
        );
        let (gain_desc, gain_err) = desc("gain", Some(self.t("device:deviceView.gainDescription")));
        let gain_field = self.cayin_field("gain");
        let gain_current = match gain_field.draft {
            Some(0) => "0",
            Some(1) => "1",
            _ => "",
        };
        let gain = self.device_segmented_row(
            "cayin-gain",
            self.t("device:cayinControls.gain"),
            gain_desc,
            gain_err,
            vec![
                ("0", self.t("device:cayinControls.gainLow")),
                ("1", self.t("device:cayinControls.gainHigh")),
            ],
            gain_current,
            busy || gain_field.value.is_none(),
            cx,
            |this, value, window, cx| {
                this.request_cayin_change("gain", i32::from(value == "1"), window, cx);
            },
        );
        let (balance_desc, balance_err) = desc("balance", None);
        let balance_field = self.cayin_field("balance");
        let balance_text = match balance_field.draft {
            None => self.t("device:cayinControls.notLoaded"),
            Some(0) => SharedString::from("0"),
            Some(value) if value < 0 => self.tr_args(
                "device:cayinControls.balanceLeft",
                &[("value", &(-value).to_string())],
            ),
            Some(value) => self.tr_args(
                "device:cayinControls.balanceRight",
                &[("value", &value.to_string())],
            ),
        };
        let balance = self.device_slider_row(
            self.t("device:cayinControls.balance"),
            balance_desc,
            balance_err,
            balance_text,
            &self.cayin_balance_slider,
            true,
            busy || balance_field.value.is_none(),
        );
        let (filter_desc, filter_err) = desc("filter", None);
        let filter = self.device_select_row(
            self.t("device:cayinControls.filter"),
            filter_desc,
            filter_err,
            &self.cayin_filter_select,
            240.0,
            true,
            busy || self.cayin_field("filter").value.is_none(),
        );
        let (brightness_desc, brightness_err) = desc("brightness", None);
        let brightness_field = self.cayin_field("brightness");
        let brightness_text = brightness_field.draft.map_or_else(
            || self.t("device:cayinControls.notLoaded"),
            |v| SharedString::from(v.to_string()),
        );
        let brightness = self.device_slider_row(
            self.t("device:cayinControls.brightness"),
            brightness_desc,
            brightness_err,
            brightness_text,
            &self.cayin_brightness_slider,
            true,
            busy || brightness_field.value.is_none(),
        );
        let (auto_desc, auto_err) = desc("auto_off", None);
        let auto_off = self.device_select_row(
            self.t("device:cayinControls.autoOff"),
            auto_desc,
            auto_err,
            &self.cayin_auto_off_select,
            240.0,
            true,
            busy || self.cayin_field("auto_off").value.is_none(),
        );
        let (theme_desc, theme_err) = desc("theme", Some(SharedString::default()));
        let theme_field = self.cayin_field("theme");
        let theme_current = match theme_field.draft {
            Some(0) => "0",
            Some(2) => "2",
            _ => "",
        };
        let theme = self.device_segmented_row(
            "cayin-theme",
            self.t("device:cayinControls.theme"),
            theme_desc,
            theme_err,
            vec![
                ("0", self.t("device:cayinControls.theme1")),
                ("2", self.t("device:cayinControls.theme2")),
            ],
            theme_current,
            busy || theme_field.value.is_none(),
            cx,
            |this, value, window, cx| {
                this.request_cayin_change("theme", if value == "2" { 2 } else { 0 }, window, cx);
            },
        );
        let (uac_desc, uac_err) = desc(
            "uac",
            Some(self.t("device:cayinControls.usbAudioModeDescription")),
        );
        let uac_field = self.cayin_field("uac");
        let uac_current = match uac_field.draft {
            Some(0) => "0",
            Some(1) => "1",
            _ => "",
        };
        let uac = self.device_segmented_row(
            "cayin-uac",
            self.t("device:cayinControls.usbAudioMode"),
            uac_desc,
            uac_err,
            vec![
                ("0", self.t("device:cayinControls.uac1")),
                ("1", self.t("device:cayinControls.uac2")),
            ],
            uac_current,
            busy || uac_field.value.is_none(),
            cx,
            |this, value, window, cx| {
                this.request_cayin_change("uac", i32::from(value == "1"), window, cx);
            },
        );
        let mut content = v_flex().w_full().flex_col().gap(px(12.)).child(header);
        if let Some(error) = &self.controls_ui.cayin_error {
            content = content.child(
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
        content
            .child(Self::device_card(vec![
                eq_mode.into_any_element(),
                volume_row.into_any_element(),
                work_mode.into_any_element(),
                output_mode.into_any_element(),
                gain.into_any_element(),
                balance.into_any_element(),
                filter.into_any_element(),
                brightness.into_any_element(),
                auto_off.into_any_element(),
                theme.into_any_element(),
                uac.into_any_element(),
            ]))
            .into_any_element()
    }

    // ── Melody rendering ──────────────────────────────────────────────────

    pub(super) fn render_melody_controls(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(device) = self.selected_sim_device() else {
            return div().into_any_element();
        };
        if device.controls != Some(glacier_core::device::Controls::Melody) {
            return div().into_any_element();
        }
        let note = if self.is_simulated_selected() {
            self.t("device:melodyControls.simulationDescription")
        } else {
            self.t("device:melodyControls.changesApplyImmediately")
        };
        let busy = self.hardware_busy || self.melody_ui.switching;
        let title = self.t("device:melodyControls.eqPreset");
        let desc = self.t("device:melodyControls.presetDescription");
        let row = h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap(px(16.))
            .px(px(16.))
            .py(px(16.))
            .child(Self::device_info_block(title.clone(), desc, false))
            .child(
                div().w(px(240.)).flex_none().child(
                    Select::new(&self.melody_preset_select)
                        .disabled(busy)
                        .accessibility_label(title)
                        .w_full()
                        .h(px(36.))
                        .px(px(10.))
                        .rounded(px(6.))
                        .bg(design::field())
                        .border_color(design::input_border())
                        .text_color(design::text())
                        .text_size(px(TYPE_LABEL)),
                ),
            );
        let mut content = v_flex().w_full().flex_col().gap(px(12.)).child(
            div()
                .px(px(4.))
                .text_size(px(TYPE_SMALL))
                .line_height(relative(1.5))
                .text_color(design::muted())
                .child(note),
        );
        if let Some(error) = &self.melody_ui.error {
            content = content.child(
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
        content = content.child(Self::device_card(vec![row.into_any_element()]));
        if self.melody_banks_available()
            && let Some(slot) = self.melody_ui.bank
        {
            let number = self.slot_bank_number(slot).to_string();
            let label = self.tr_args("device:melodyControls.resetSlot", &[("slot", &number)]);
            content = content.child(
                Button::new("melody-reset-slot")
                    .secondary()
                    .disabled(busy || self.draft_pending())
                    .h(px(36.))
                    .px(px(12.))
                    .rounded(px(6.))
                    .accessibility_label(label.clone())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.request_sim_reset_eq(cx);
                    }))
                    .child(label),
            );
        }
        content.into_any_element()
    }
}
