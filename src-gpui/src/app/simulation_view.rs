// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Simulated DAC connection, controls and chooser UI.

use super::*;
use crate::eq::{format_db, q_to_slider_range, slider_to_q_range};
use crate::sim_device::{SimDevice, normalize_to_caps};
use glacier_core::device::capabilities::{DESKTOP_DAC_CAPS, DeviceCapabilities};

pub(super) fn preview_index_from_label(
    label: &str,
    devices: &[SimDevice],
    translator: &Translator,
) -> Option<usize> {
    if translator.text("device:devProtocolPreview.walkplayDefaultDummyDac", &[]) == label {
        return Some(0);
    }
    devices
        .iter()
        .enumerate()
        .skip(1)
        .find(|(_, device)| device.profile_name == label)
        .map(|(index, _)| index)
}

pub(super) fn utility_filter_from_label(
    label: &str,
    translator: &Translator,
) -> Option<&'static str> {
    for (mode, key) in [
        ("FAST-LL", "device:deviceView.filterFastLowLatency"),
        ("FAST-PC", "device:deviceView.filterFastPhaseCompensated"),
        ("Slow-LL", "device:deviceView.filterSlowLowLatency"),
        ("Slow-PC", "device:deviceView.filterSlowPhaseCompensated"),
        ("NON-OS", "device:deviceView.filterNonOversampling"),
    ] {
        if translator.text(key, &[]) == label {
            return Some(mode);
        }
    }
    None
}

fn utility_filter_label(mode: &str, translator: &Translator) -> SharedString {
    let key = match mode {
        "FAST-PC" => "device:deviceView.filterFastPhaseCompensated",
        "Slow-LL" => "device:deviceView.filterSlowLowLatency",
        "Slow-PC" => "device:deviceView.filterSlowPhaseCompensated",
        "NON-OS" => "device:deviceView.filterNonOversampling",
        _ => "device:deviceView.filterFastLowLatency",
    };
    translator.t(key)
}

pub(super) const MELODY_PRESETS: [i32; 11] = [0, 1, 2, 3, 4, 5, 6, 160, 161, 162, 240];

pub(super) fn dawn_filter_items(translator: &Translator) -> Vec<SharedString> {
    vec![
        translator.t("device:dawnProControls.fastRollOffLowLatency"),
        translator.t("device:dawnProControls.fastRollOffPhaseCompensated"),
        translator.t("device:dawnProControls.slowRollOffLowLatency"),
        translator.t("device:dawnProControls.slowRollOffPhaseCompensated"),
        translator.t("device:dawnProControls.nonOversampling"),
    ]
}

pub(super) fn dawn_led_items(translator: &Translator) -> Vec<SharedString> {
    vec![
        translator.t("device:dawnProControls.on"),
        translator.t("device:dawnProControls.temporarilyOff"),
        translator.t("device:dawnProControls.off"),
    ]
}

pub(super) fn melody_preset_items(translator: &Translator) -> Vec<SharedString> {
    [
        "jazz", "pop", "rock", "dance", "rb", "classic", "hiphop", "user1", "user2", "user3", "off",
    ]
    .into_iter()
    .map(|key| translator.t(&format!("device:melodyControls.presets.{key}")))
    .collect()
}

pub(super) fn cayin_eq_mode_items(translator: &Translator) -> Vec<SharedString> {
    [
        "off",
        "jazz",
        "pop",
        "rock",
        "dance",
        "rnb",
        "classical",
        "hiphop",
        "geq",
        "peq",
    ]
    .into_iter()
    .map(|key| translator.t(&format!("device:cayinControls.eqModes.{key}")))
    .collect()
}

pub(super) fn cayin_filter_items(translator: &Translator) -> Vec<SharedString> {
    [
        "minPhase",
        "linApodizingFast",
        "linFast",
        "linFastLowRipple",
        "linSlow",
        "minFast",
        "minSlow",
        "minLowDispersion",
    ]
    .into_iter()
    .map(|key| translator.t(&format!("device:cayinControls.filters.{key}")))
    .collect()
}

pub(super) fn cayin_auto_off_items(translator: &Translator) -> Vec<SharedString> {
    let mut items: Vec<SharedString> = [10, 20, 30, 40, 50, 60]
        .into_iter()
        .map(|seconds| {
            SharedString::from(translator.text(
                "device:cayinControls.seconds",
                &[("seconds", &seconds.to_string())],
            ))
        })
        .collect();
    items.push(translator.t("device:cayinControls.never"));
    items
}

pub(super) fn selected_label(items: Vec<SharedString>, index: usize) -> SharedString {
    items.get(index).cloned().unwrap_or_default()
}

enum RealConnectFailure {
    Probe(String),
    Read(String),
}

struct RealConnectData {
    raw: Option<(PEQData, Vec<String>)>,
    utility: Result<crate::hardware::UtilitySnapshot, String>,
    firmware: Option<String>,
}

struct ResetEqOutcome {
    restarts: bool,
    read: Option<(PEQData, Vec<String>)>,
}

struct FactoryResetOutcome {
    utility: Option<crate::hardware::UtilitySnapshot>,
    read: Result<(PEQData, Vec<String>), String>,
}

impl GlacierApp {
    pub(super) fn selected_sim_device(&self) -> Option<&SimDevice> {
        let path = self.selected_device.as_deref()?;
        self.real_devices
            .iter()
            .find(|device| device.path == path)
            .or_else(|| self.sim_devices.iter().find(|device| device.path == path))
    }

    fn selected_sim_device_index(&self) -> Option<usize> {
        let path = self.selected_device.as_deref()?;
        self.sim_devices
            .iter()
            .position(|device| device.path == path)
    }

    pub(super) fn selected_real_device_index(&self) -> Option<usize> {
        let path = self.selected_device.as_deref()?;
        self.real_devices
            .iter()
            .position(|device| device.path == path)
    }

    fn selected_real_identity(&self) -> Option<(u16, u16)> {
        let index = self.selected_real_device_index()?;
        self.real_devices
            .get(index)
            .map(|device| (device.vendor_id, device.product_id))
    }

    fn sim_device_index(&self, path: &str) -> Option<usize> {
        self.sim_devices
            .iter()
            .position(|device| device.path == path)
    }

    fn device_record_by_path(&self, path: &str) -> Option<&SimDevice> {
        self.real_devices
            .iter()
            .find(|device| device.path == path)
            .or_else(|| self.sim_devices.iter().find(|device| device.path == path))
    }

    pub(super) fn is_simulated_selected(&self) -> bool {
        self.selected_device
            .as_deref()
            .is_some_and(SimDevice::is_dev_dummy_path)
    }

    pub(super) fn sim_hardware_eq(&self) -> bool {
        self.selected_sim_device()
            .is_none_or(|device| device.hardware_eq)
    }

    fn ensure_device_in_list(&mut self, path: &str) {
        if !self.device_paths.iter().any(|item| item == path) {
            self.device_paths.push(path.to_string());
        }
    }

    pub(super) fn connection_status(&self, muted: Hsla) -> (Hsla, SharedString) {
        if self.connected {
            if self.is_simulated_selected() {
                (design::yellow(), self.t("shell:header.simulation"))
            } else if !self.sim_hardware_eq() {
                (muted, self.t("shell:header.noHardwareExport"))
            } else {
                let matches = self
                    .last_pushed_peq
                    .as_ref()
                    .is_some_and(|pushed| self.normalize_active_peq(pushed) == self.peq);
                if matches {
                    (design::green(), self.t("shell:header.matches"))
                } else if self.last_pushed_peq.is_some() {
                    (design::yellow(), self.t("shell:header.unwritten"))
                } else {
                    (muted, self.t("shell:header.unknown"))
                }
            }
        } else {
            (muted, self.t("shell:header.offline"))
        }
    }

    pub(super) fn active_caps(&self) -> DeviceCapabilities {
        if self.connected
            && let Some(device) = self.selected_sim_device()
        {
            device.capabilities.clone()
        } else {
            DESKTOP_DAC_CAPS.clone()
        }
    }

    pub(super) fn active_response_model(&self) -> EqResponseModel {
        if self.connected
            && let Some(device) = self.selected_sim_device()
        {
            device.response_model
        } else {
            EqResponseModel::CanonicalQ
        }
    }

    pub(super) fn band_gain_range(&self) -> (f64, f64) {
        self.active_caps().band_gain_range
    }

    pub(super) fn q_range(&self) -> (f64, f64) {
        self.active_caps().q_range
    }

    pub(super) fn preamp_range(&self) -> (f64, f64) {
        let caps = self.active_caps();
        (
            f64::from(caps.global_gain_range.0),
            f64::from(caps.global_gain_range.1),
        )
    }

    pub(super) fn clamp_gain_active(&self, gain: f64) -> f64 {
        let (min, max) = self.band_gain_range();
        gain.clamp(min, max)
    }

    pub(super) fn clamp_q_active(&self, q: f64) -> f64 {
        let (min, max) = self.q_range();
        q.clamp(min, max)
    }

    pub(super) fn clamp_preamp_active(&self, gain: f64) -> f64 {
        let (min, max) = self.preamp_range();
        gain.clamp(min, max)
    }

    pub(super) fn q_to_slider_active(&self, q: f64) -> f32 {
        let (min, max) = self.q_range();
        q_to_slider_range(q, min, max)
    }

    pub(super) fn slider_to_q_active(&self, value: f32) -> f64 {
        let (min, max) = self.q_range();
        slider_to_q_range(value, min, max)
    }

    pub(super) fn normalize_active_peq(&self, peq: &PEQData) -> PEQData {
        normalize_to_caps(peq.clone(), &self.active_caps())
    }

    pub(super) fn retarget_editor_to_active_caps(&mut self, _cx: &mut Context<Self>) -> bool {
        let caps = self.active_caps();
        let constrained = normalize_to_caps(self.peq.clone(), &caps);
        let clean = normalize_to_caps(self.editor_clean_peq.clone(), &caps);
        let changed = constrained != self.peq;
        if changed {
            self.push_undo_snapshot();
            self.peq = constrained;
            self.clear_edit_gestures();
        }
        self.editor_clean_peq = clean;
        self.active_band = self
            .active_band
            .min(self.peq.filters.len().saturating_sub(1));
        if changed {
            self.recompute();
        }
        changed
    }

    pub(super) fn rebuild_editor_sliders(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let caps = self.active_caps();
        let (gain_min, gain_max) = caps.band_gain_range;
        let (q_min, q_max) = caps.q_range;
        let preamp_min = f64::from(caps.global_gain_range.0);
        let preamp_max = f64::from(caps.global_gain_range.1);
        let active = self
            .peq
            .filters
            .get(self.active_band)
            .cloned()
            .unwrap_or(Filter {
                index: 0,
                enabled: false,
                filter_type: FilterType::Peak,
                freq: 1000,
                gain: 0.0,
                q: 1.0,
            });
        let freq_slider = cx.new(|_| {
            SliderState::new()
                .min(0.0)
                .max(FREQ_SLIDER_STEPS)
                .step(1.0)
                .default_value(freq_to_slider(active.freq))
        });
        let gain_slider = cx.new(|_| {
            SliderState::new()
                .min(gain_min as f32)
                .max(gain_max as f32)
                .step(0.1)
                .default_value(active.gain.clamp(gain_min, gain_max) as f32)
        });
        let q_slider = cx.new(|_| {
            SliderState::new()
                .min(0.0)
                .max(Q_SLIDER_STEPS)
                .step(1.0)
                .default_value(q_to_slider_range(
                    active.q.clamp(q_min, q_max),
                    q_min,
                    q_max,
                ))
        });
        let peq_gain = self.peq.global_gain;
        let preamp_slider = cx.new(move |_| {
            SliderState::new()
                .min(preamp_min as f32)
                .max(preamp_max as f32)
                .step(0.05)
                .default_value(peq_gain.clamp(preamp_min, preamp_max) as f32)
        });
        let type_options: Vec<SharedString> = caps
            .supported_filter_types
            .iter()
            .map(|kind| self.translator.t(filter_type_key(*kind)))
            .collect();
        let type_label = self.translator.t(filter_type_key(active.filter_type));
        self.filter_select.update(cx, |select, cx| {
            select.set_items(type_options, window, cx);
            select.set_selected_value(&type_label, window, cx);
        });
        self.freq_slider = freq_slider.clone();
        self.gain_slider = gain_slider.clone();
        self.q_slider = q_slider.clone();
        self.preamp_slider = preamp_slider.clone();
        let mut slider_subscriptions = Vec::with_capacity(4);
        for (field, slider) in [
            (NumField::Frequency, freq_slider),
            (NumField::Gain, gain_slider),
            (NumField::Q, q_slider),
            (NumField::Preamp, preamp_slider),
        ] {
            let subscription = cx.subscribe_in(
                &slider,
                window,
                move |this, _, event: &SliderEvent, window, cx| {
                    this.on_slider_event(field, event, window, cx);
                },
            );
            slider_subscriptions.push(subscription);
        }
        self._slider_subscriptions = slider_subscriptions;
    }

    pub(super) fn sync_sim_controls(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut preview_items = vec![self.t("device:devProtocolPreview.walkplayDefaultDummyDac")];
        preview_items.extend(
            self.sim_devices
                .iter()
                .skip(1)
                .map(|device| SharedString::from(device.profile_name.clone())),
        );
        let selected_index = self.selected_sim_device_index().unwrap_or(0);
        let preview_label = if selected_index == 0 {
            self.t("device:devProtocolPreview.walkplayDefaultDummyDac")
        } else {
            self.sim_devices
                .get(selected_index)
                .map(|device| SharedString::from(device.profile_name.clone()))
                .unwrap_or_default()
        };
        self.preview_select.update(cx, |select, cx| {
            select.set_items(preview_items, window, cx);
            select.set_selected_value(&preview_label, window, cx);
        });
        let utility_filter_items = vec![
            self.t("device:deviceView.filterFastLowLatency"),
            self.t("device:deviceView.filterFastPhaseCompensated"),
            self.t("device:deviceView.filterSlowLowLatency"),
            self.t("device:deviceView.filterSlowPhaseCompensated"),
            self.t("device:deviceView.filterNonOversampling"),
        ];
        let mode_label = self
            .selected_sim_device()
            .map(|device| utility_filter_label(&device.utility.filter_mode, &self.translator))
            .unwrap_or_else(|| self.t("device:deviceView.filterFastLowLatency"));
        self.utility_filter_select.update(cx, |select, cx| {
            select.set_items(utility_filter_items, window, cx);
            select.set_selected_value(&mode_label, window, cx);
        });
        let (balance, mic) = self
            .selected_sim_device()
            .map(|device| {
                (
                    device.utility.channel_balance as f32,
                    device.utility.mic_volume_db as f32,
                )
            })
            .unwrap_or((0.0, 0.0));
        self.device_balance_slider.update(cx, |slider, cx| {
            slider.set_value(balance, window, cx);
        });
        self.device_mic_slider.update(cx, |slider, cx| {
            slider.set_value(mic, window, cx);
        });
        let device = self.selected_sim_device().cloned();
        let dawn = device.as_ref().map(|d| d.dawn.clone());
        let ja11 = device.as_ref().map(|d| d.ja11.clone());
        let melody = device.as_ref().map(|d| d.melody.clone());
        let cayin = device.as_ref().map(|d| d.cayin.clone());
        let dawn_filters = dawn_filter_items(&self.translator);
        let dawn_filter_label = selected_label(
            dawn_filters.clone(),
            dawn.as_ref().map_or(2, |d| d.filter as usize),
        );
        self.dawn_filter_select.update(cx, |select, cx| {
            select.set_items(dawn_filters, window, cx);
            select.set_selected_value(&dawn_filter_label, window, cx);
        });
        let dawn_leds = dawn_led_items(&self.translator);
        let dawn_led_label = selected_label(
            dawn_leds.clone(),
            dawn.as_ref().map_or(0, |d| d.led as usize),
        );
        self.dawn_led_select.update(cx, |select, cx| {
            select.set_items(dawn_leds, window, cx);
            select.set_selected_value(&dawn_led_label, window, cx);
        });
        let dawn_volume = dawn.as_ref().map_or(45, |d| d.volume_step) as f32;
        self.dawn_volume_slider.update(cx, |slider, cx| {
            slider.set_value(dawn_volume, window, cx);
        });
        let ja11_volume = ja11.as_ref().map_or(30, |d| d.volume) as f32;
        self.ja11_volume_slider.update(cx, |slider, cx| {
            slider.set_value(ja11_volume, window, cx);
        });
        let melody_items = melody_preset_items(&self.translator);
        let melody_value = melody.as_ref().map_or(160, |m| i32::from(m.preset));
        let melody_label = selected_label(
            melody_items.clone(),
            MELODY_PRESETS
                .iter()
                .position(|v| *v == melody_value)
                .unwrap_or(7),
        );
        self.melody_preset_select.update(cx, |select, cx| {
            select.set_items(melody_items, window, cx);
            select.set_selected_value(&melody_label, window, cx);
        });
        let eq_items = cayin_eq_mode_items(&self.translator);
        let eq_label = selected_label(
            eq_items.clone(),
            cayin.as_ref().map_or(9, |c| c.eq_mode as usize),
        );
        self.cayin_eq_mode_select.update(cx, |select, cx| {
            select.set_items(eq_items, window, cx);
            select.set_selected_value(&eq_label, window, cx);
        });
        let filter_items = cayin_filter_items(&self.translator);
        let filter_label = selected_label(
            filter_items.clone(),
            cayin.as_ref().map_or(0, |c| c.filter as usize),
        );
        self.cayin_filter_select.update(cx, |select, cx| {
            select.set_items(filter_items, window, cx);
            select.set_selected_value(&filter_label, window, cx);
        });
        let auto_off_items = cayin_auto_off_items(&self.translator);
        let auto_off_label = selected_label(
            auto_off_items.clone(),
            cayin.as_ref().map_or(2, |c| c.auto_off as usize),
        );
        self.cayin_auto_off_select.update(cx, |select, cx| {
            select.set_items(auto_off_items, window, cx);
            select.set_selected_value(&auto_off_label, window, cx);
        });
        let cayin_volume = cayin.as_ref().map_or(50, |c| c.volume) as f32;
        self.cayin_volume_slider.update(cx, |slider, cx| {
            slider.set_value(cayin_volume, window, cx);
        });
        let cayin_balance = cayin.as_ref().map_or(0, |c| c.balance) as f32;
        self.cayin_balance_slider.update(cx, |slider, cx| {
            slider.set_value(cayin_balance, window, cx);
        });
        let cayin_brightness = cayin.as_ref().map_or(5, |c| c.brightness) as f32;
        self.cayin_brightness_slider.update(cx, |slider, cx| {
            slider.set_value(cayin_brightness, window, cx);
        });
    }

    pub(super) fn rebuild_sim_selects(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_sim_controls(window, cx);
    }

    pub(super) fn open_device_chooser(&mut self, cx: &mut Context<Self>) {
        self.device_chooser_open = true;
        self.device_choice = self.selected_device.clone();
        cx.notify();
    }

    fn close_device_chooser(&mut self, cx: &mut Context<Self>) {
        self.device_chooser_open = false;
        self.device_choice = None;
        cx.notify();
    }

    pub(super) fn start_initial_device_scan(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.run_background_task(
            window,
            cx,
            crate::hardware::scan_devices,
            |this, scanned, window, cx| {
                this.apply_scan_result(scanned, false, window, cx);
            },
        );
    }

    pub(super) fn scan_sim_devices(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.run_background_task(
            window,
            cx,
            crate::hardware::scan_devices,
            |this, scanned, window, cx| {
                this.apply_scan_result(scanned, true, window, cx);
            },
        );
    }

    fn apply_scan_result(
        &mut self,
        scanned: Vec<SimDevice>,
        announce: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let count = scanned.len() + usize::from(cfg!(debug_assertions));
        let old_real = std::mem::take(&mut self.real_devices);
        let mut next = scanned;
        let mut identity_changed = false;
        for device in &mut next {
            let Some(previous) = old_real.iter().find(|item| item.path == device.path) else {
                continue;
            };
            if previous.vendor_id != device.vendor_id
                || previous.product_id != device.product_id
                || previous.profile_name != device.profile_name
            {
                if self.connected && self.selected_device.as_deref() == Some(device.path.as_str()) {
                    identity_changed = true;
                }
                continue;
            }
            device.peq = previous.peq.clone();
            device.saved_peq = previous.saved_peq.clone();
            device.utility = previous.utility.clone();
            device.ja11 = previous.ja11.clone();
            device.cayin = previous.cayin.clone();
            device.melody = previous.melody.clone();
            device.dawn = previous.dawn.clone();
        }
        self.real_devices = next;
        let mut paths: Vec<String> = self
            .real_devices
            .iter()
            .map(|device| device.path.clone())
            .collect();
        if cfg!(debug_assertions)
            && let Some(dummy) = self.sim_devices.first()
            && !paths.contains(&dummy.path)
        {
            paths.push(dummy.path.clone());
        }
        if let Some(selected) = self.selected_device.clone()
            && selected.starts_with("glacier-dev://")
            && self
                .sim_devices
                .iter()
                .any(|device| device.path == selected)
            && !paths.contains(&selected)
        {
            paths.push(selected);
        }
        self.device_paths = paths;
        if identity_changed {
            if self.connected {
                self.disconnect_simulated(window, cx);
            }
            if let Some(selected) = self.selected_device.clone()
                && !self.device_paths.contains(&selected)
            {
                self.selected_device = self.device_paths.first().cloned();
            }
        }
        if self.selected_device.is_none()
            || !self
                .device_paths
                .contains(self.selected_device.as_ref().unwrap())
        {
            if self.connected {
                self.disconnect_simulated(window, cx);
            }
            self.selected_device = self.device_paths.first().cloned();
        } else if !self.connected
            && self.selected_device.as_deref() == Some(crate::sim_device::DEV_DUMMY_DEVICE_PATH)
            && cfg!(debug_assertions)
            && let Some(first_real) = self.real_devices.first()
        {
            self.selected_device = Some(first_real.path.clone());
        }
        self.sync_sim_controls(window, cx);
        if announce {
            let count = count.to_string();
            let message = self.tr_args("device:scanDevices.foundDevices", &[("count", &count)]);
            self.show_toast(message, ToastKind::Success, cx);
        }
        cx.notify();
    }

    pub(super) fn select_preview(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(device) = self.sim_devices.get(index).cloned() else {
            return;
        };
        let path = device.path.clone();
        if self.connected && self.selected_device.as_deref() != Some(path.as_str()) {
            self.request_connect_preview(&path, window, cx);
            return;
        }
        self.ensure_device_in_list(&path);
        self.selected_device = Some(path);
        if self.connected
            && let Some(index) = self.selected_sim_device_index()
            && let Some(device) = self.sim_devices.get_mut(index)
        {
            device.reconnect();
        }
        self.sync_sim_controls(window, cx);
        cx.notify();
    }

    pub(super) fn request_connect_preview(
        &mut self,
        path: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !SimDevice::is_dev_dummy_path(path) {
            self.request_connect_real(path, window, cx);
            return;
        }
        if self.draft_pending() {
            return;
        }
        let dirty_replace = self.is_dirty()
            && (!self.connected
                || self
                    .selected_sim_device()
                    .is_none_or(|current| current.read_eq() != self.peq));
        if dirty_replace {
            self.open_confirm(
                ConfirmState {
                    title: self.t("device:useDeviceSession.switchDacPreview"),
                    message: self.t("device:useDeviceSession.switchPreviewConfirmation"),
                    confirm_label: self.t("device:useDeviceSession.switchPreview"),
                    cancel_label: self.t("shell:actions.cancel"),
                    danger: false,
                    action: ConfirmAction::SwitchPreview(path.to_string()),
                },
                cx,
            );
            return;
        }
        self.connect_preview(path, window, cx);
    }

    pub(super) fn connect_simulated_selected(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.connected || self.draft_pending() {
            return;
        }
        let Some(path) = self
            .selected_device
            .clone()
            .filter(|path| SimDevice::is_dev_dummy_path(path))
            .or_else(|| {
                self.sim_devices
                    .iter()
                    .find(|device| device.is_dummy)
                    .map(|device| device.path.clone())
            })
        else {
            return;
        };
        self.request_connect_preview(&path, window, cx);
    }

    fn request_connect_real(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.draft_pending() {
            return;
        }
        if self.is_dirty() {
            self.open_confirm(
                ConfirmState {
                    title: self.t("device:pullEq.discardChanges"),
                    message: self.t("device:pullEq.discardConfirmation"),
                    confirm_label: self.t("device:pullEq.discardAndRead"),
                    cancel_label: self.t("shell:actions.cancel"),
                    danger: false,
                    action: ConfirmAction::ConnectReal(path.to_string()),
                },
                cx,
            );
            return;
        }
        self.connect_real(path, window, cx);
    }

    pub(super) fn connect_real(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.draft_pending() || self.hardware_busy {
            return;
        }
        let Some(index) = self
            .real_devices
            .iter()
            .position(|device| device.path == path)
        else {
            return;
        };
        let hardware_eq = self.real_devices[index].hardware_eq;
        let (vendor_id, product_id) = (
            self.real_devices[index].vendor_id,
            self.real_devices[index].product_id,
        );
        let auto_pull = self.settings.auto_pull_on_connect;
        let path_owned = path.to_string();
        let path_for_done = path_owned.clone();
        self.run_hardware_task(
            window,
            cx,
            move || -> Result<RealConnectData, RealConnectFailure> {
                crate::hardware::verify_identity(&path_owned, vendor_id, product_id)
                    .map_err(RealConnectFailure::Probe)?;
                crate::hardware::probe(&path_owned).map_err(RealConnectFailure::Probe)?;
                let raw = if hardware_eq && auto_pull {
                    Some(crate::hardware::read_eq(&path_owned).map_err(RealConnectFailure::Read)?)
                } else {
                    None
                };
                let utility = crate::hardware::utility_status(&path_owned);
                let firmware = crate::hardware::firmware_version(&path_owned)
                    .ok()
                    .flatten();
                Ok(RealConnectData {
                    raw,
                    utility,
                    firmware,
                })
            },
            move |this, result, window, cx| {
                this.finish_real_connect(&path_for_done, result, window, cx);
            },
        );
    }

    fn finish_real_connect(
        &mut self,
        path: &str,
        result: Result<RealConnectData, RealConnectFailure>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let data = match result {
            Ok(data) => data,
            Err(RealConnectFailure::Probe(error)) => {
                self.handle_hardware_failure(
                    "device:useDeviceSession.couldNotConnect",
                    "device:useDeviceSession.couldNotConnectDisconnected",
                    format!("Failed to open DAC {path}: {error}"),
                    window,
                    cx,
                );
                return;
            }
            Err(RealConnectFailure::Read(error)) => {
                self.handle_hardware_failure(
                    "device:pullEq.readFailed",
                    "device:pullEq.readDisconnected",
                    format!("Failed to read EQ from DAC {path}: {error}"),
                    window,
                    cx,
                );
                return;
            }
        };
        let Some(index) = self
            .real_devices
            .iter()
            .position(|device| device.path == path)
        else {
            return;
        };
        let (name, caps) = {
            let record = &self.real_devices[index];
            (record.profile_name.clone(), record.capabilities.clone())
        };
        let mut utility_warning = None;
        match data.utility {
            Ok(utility) => Self::apply_utility_from_ref(&mut self.real_devices, index, &utility),
            Err(error) => {
                crate::diagnostics::record(
                    crate::diagnostics::Level::Error,
                    "device",
                    format!("Failed to read controls from DAC {path}: {error}"),
                );
                self.real_devices[index].utility.supported = false;
                utility_warning = Some(());
            }
        }
        self.ensure_device_in_list(path);
        self.selected_device = Some(path.to_string());
        self.connected = true;
        self.last_pushed_peq = None;
        self.firmware_version = data.firmware;
        self.device_chooser_open = false;
        self.device_choice = None;
        let warnings = if let Some((raw, warnings)) = data.raw {
            let normalized = normalize_to_caps(raw, &caps);
            self.push_undo_snapshot();
            self.peq = normalized.clone();
            let key = normalized.clone();
            let matched = self
                .profiles
                .iter()
                .find(|profile| {
                    profile.modified.is_some()
                        && normalize_to_caps(profile.data.clone(), &caps) == key
                })
                .map(|profile| profile.name.clone())
                .unwrap_or_else(|| PULLED_PROFILE_NAME.to_string());
            self.selected_preset = matched;
            self.editor_clean_peq = normalized.clone();
            self.last_pushed_peq = Some(normalized);
            self.active_band = self
                .peq
                .filters
                .iter()
                .position(|filter| filter.enabled)
                .unwrap_or(0);
            self.save_as_open = false;
            self.clear_profile_inputs(window, cx);
            self.clear_edit_gestures();
            warnings
        } else {
            if !self.draft_pending() {
                self.retarget_editor_to_active_caps(cx);
            }
            Vec::new()
        };
        self.rebuild_editor_sliders(window, cx);
        self.sync_controls_to_active(window, cx);
        self.sync_preamp_controls(window, cx);
        self.recompute();
        self.sync_sim_controls(window, cx);
        crate::diagnostics::record(
            crate::diagnostics::Level::Info,
            "device",
            format!("Connected to DAC: {name}"),
        );
        let message = self.tr_args(
            "device:useDeviceSession.connectedToDevice",
            &[("devName", &name)],
        );
        if let Some(()) = utility_warning {
            let warning = self.t("device:deviceView.controlsLoadFailed");
            self.show_toast(warning, ToastKind::Error, cx);
        } else if !warnings.is_empty() {
            let warning_text = warnings.join(" · ");
            let message = self.tr_args(
                "device:pullEq.completionWarnings",
                &[("message", message.as_ref()), ("warnings", &warning_text)],
            );
            self.show_toast(message, ToastKind::Success, cx);
        } else {
            self.show_toast(message, ToastKind::Success, cx);
        }
        cx.notify();
    }

    pub(super) fn connect_preview(
        &mut self,
        path: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.sim_device_index(path) else {
            return;
        };
        self.ensure_device_in_list(path);
        self.selected_device = Some(path.to_string());
        let Some(device) = self.sim_devices.get_mut(index) else {
            return;
        };
        device.reconnect();
        let hardware_eq = device.hardware_eq;
        let (name, caps, raw_peq) = (
            device.profile_name.clone(),
            device.capabilities.clone(),
            device.read_eq(),
        );
        self.connected = true;
        self.last_pushed_peq = None;
        self.firmware_version = Some("DEV".to_string());
        self.device_chooser_open = false;
        self.device_choice = None;
        if hardware_eq && !self.draft_pending() {
            let normalized = normalize_to_caps(raw_peq, &caps);
            self.push_undo_snapshot();
            self.peq = normalized.clone();
            let key = normalized.clone();
            let matched = self
                .profiles
                .iter()
                .find(|profile| {
                    profile.modified.is_some()
                        && normalize_to_caps(profile.data.clone(), &caps) == key
                })
                .map(|profile| profile.name.clone())
                .unwrap_or_else(|| PULLED_PROFILE_NAME.to_string());
            self.selected_preset = matched;
            self.editor_clean_peq = normalized.clone();
            self.last_pushed_peq = Some(normalized);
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
        } else if !self.draft_pending() {
            self.retarget_editor_to_active_caps(cx);
        }
        self.rebuild_editor_sliders(window, cx);
        self.sync_controls_to_active(window, cx);
        self.sync_preamp_controls(window, cx);
        self.recompute();
        self.sync_sim_controls(window, cx);
        crate::diagnostics::record(
            crate::diagnostics::Level::Info,
            "device",
            format!("Connected to simulated DAC preview: {name}"),
        );
        self.show_toast(
            self.t("device:useDeviceSession.connectedToSimulatedDac"),
            ToastKind::Success,
            cx,
        );
        cx.notify();
    }

    fn apply_utility_from_ref(
        devices: &mut [SimDevice],
        index: usize,
        snapshot: &crate::hardware::UtilitySnapshot,
    ) {
        if let Some(record) = devices.get_mut(index) {
            record.utility.supported = snapshot.supported;
            record.utility.filter_mode = snapshot.filter_mode.clone();
            record.utility.amp_mode_class_ab = snapshot.amp_mode_class_ab;
            record.utility.high_gain_mode = snapshot.high_gain_mode;
            record.utility.mic_volume_db = snapshot.mic_volume_db;
            record.utility.channel_balance = snapshot.channel_balance;
        }
    }

    fn handle_hardware_failure(
        &mut self,
        message_key: &str,
        disconnected_key: &str,
        error: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let lower = error.to_lowercase();
        let permission = lower.contains("permission denied") || lower.contains("os error 13");
        if self.connected
            && self.selected_real_device_index().is_some()
            && glacier_core::error::is_disconnection(&error)
        {
            crate::diagnostics::record(
                crate::diagnostics::Level::Error,
                "device",
                format!("Device disconnected during operation: {error}"),
            );
            self.disconnect_simulated(window, cx);
            let message = self.tr_args(disconnected_key, &[("error", &error), ("err", &error)]);
            self.show_toast(message, ToastKind::Error, cx);
            return true;
        }
        crate::diagnostics::record(crate::diagnostics::Level::Error, "device", error.clone());
        let message = if permission {
            self.t("device:useDeviceSession.permissionDenied")
        } else {
            self.tr_args(message_key, &[("error", &error), ("err", &error)])
        };
        self.show_toast(message, ToastKind::Error, cx);
        false
    }

    pub(super) fn disconnect_simulated(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.connected {
            return;
        }
        self.connected = false;
        self.last_pushed_peq = None;
        self.firmware_version = None;
        self.device_section = DeviceSection::Overview;
        if !self.draft_pending() {
            self.retarget_editor_to_active_caps(cx);
        }
        self.rebuild_editor_sliders(window, cx);
        self.sync_controls_to_active(window, cx);
        self.sync_preamp_controls(window, cx);
        self.recompute();
        self.sync_sim_controls(window, cx);
        let message = if self.is_simulated_selected() {
            self.t("device:useDeviceSession.disconnected")
        } else {
            self.t("device:useDeviceSession.disconnectedFromDevice")
        };
        self.show_toast(message, ToastKind::Success, cx);
        cx.notify();
    }

    pub(super) fn request_sim_pull_from_header(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.connected || !self.sim_hardware_eq() {
            return;
        }
        if self.is_dirty() {
            self.open_confirm(
                ConfirmState {
                    title: self.t("device:pullEq.discardChanges"),
                    message: self.t("device:pullEq.discardConfirmation"),
                    confirm_label: self.t("device:pullEq.discardAndRead"),
                    cancel_label: self.t("shell:actions.cancel"),
                    danger: false,
                    action: ConfirmAction::SimPull,
                },
                cx,
            );
            return;
        }
        self.apply_pull_sim(window, cx);
    }

    pub(super) fn apply_pull_sim(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.hardware_busy {
            return;
        }
        let Some(device) = self.selected_sim_device().cloned() else {
            return;
        };
        let real = self.selected_real_device_index().is_some();
        if real {
            let path = device.path.clone();
            let path_done = path.clone();
            let vendor_id = device.vendor_id;
            let product_id = device.product_id;
            self.run_hardware_task(
                window,
                cx,
                move || {
                    crate::hardware::verify_identity(&path, vendor_id, product_id)?;
                    crate::hardware::read_eq(&path)
                },
                move |this, result, window, cx| {
                    if !this.connected
                        || this.selected_device.as_deref() != Some(path_done.as_str())
                    {
                        return;
                    }
                    match result {
                        Ok((raw, warnings)) => {
                            this.finish_pull(raw, warnings, true, window, cx);
                        }
                        Err(error) => {
                            this.handle_hardware_failure(
                                "device:pullEq.readFailed",
                                "device:pullEq.readDisconnected",
                                format!("Failed to read EQ from DAC: {error}"),
                                window,
                                cx,
                            );
                        }
                    }
                },
            );
            return;
        }
        let raw = device.read_eq();
        self.finish_pull(raw, Vec::new(), false, window, cx);
    }

    fn finish_pull(
        &mut self,
        raw: PEQData,
        warnings: Vec<String>,
        real: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let caps = self.active_caps();
        let normalized = normalize_to_caps(raw, &caps);
        let matched = self
            .profiles
            .iter()
            .find(|profile| {
                profile.modified.is_some()
                    && normalize_to_caps(profile.data.clone(), &caps) == normalized
            })
            .map(|profile| profile.name.clone())
            .unwrap_or_else(|| PULLED_PROFILE_NAME.to_string());
        self.push_undo_snapshot();
        self.peq = normalized.clone();
        self.editor_clean_peq = normalized.clone();
        self.last_pushed_peq = Some(normalized);
        self.selected_preset = matched;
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
        self.recompute();
        let message = if real {
            self.t("device:pullEq.loadedEqFromDac")
        } else {
            self.t("device:pullEq.loadedSimulatedDacEq")
        };
        let message = if warnings.is_empty() {
            message
        } else {
            let warning_text = warnings.join(" · ");
            self.tr_args(
                "device:pullEq.completionWarnings",
                &[("message", message.as_ref()), ("warnings", &warning_text)],
            )
        };
        if !warnings.is_empty() {
            crate::diagnostics::record(
                crate::diagnostics::Level::Info,
                "device",
                format!("DAC EQ read warnings: {}", warnings.join("; ")),
            );
        }
        self.show_toast(message, ToastKind::Success, cx);
        cx.notify();
    }

    pub(super) fn request_sim_push(&mut self, cx: &mut Context<Self>) {
        if !self.connected || !self.sim_hardware_eq() || self.draft_pending() || self.hardware_busy
        {
            return;
        }
        let active = self
            .peq
            .filters
            .iter()
            .filter(|filter| filter.enabled)
            .count()
            .to_string();
        let preamp = format_db(self.peq.global_gain);
        let message = self.tr_args(
            "device:pushEq.confirmWrite",
            &[("count", &active), ("preamp", &preamp)],
        );
        self.open_confirm(
            ConfirmState {
                title: self.t("device:pushEq.writeTitle"),
                message,
                confirm_label: self.t("device:pushEq.writeAction"),
                cancel_label: self.t("shell:actions.cancel"),
                danger: true,
                action: ConfirmAction::SimPush,
            },
            cx,
        );
    }

    pub(super) fn apply_push_sim(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.hardware_busy {
            return;
        }
        let snapshot = self.peq.clone();
        let real = self.selected_real_device_index().is_some();
        if real {
            let Some(path) = self.selected_device.clone() else {
                return;
            };
            let path_done = path.clone();
            let skip_verification = self.settings.skip_push_verification;
            let Some((vendor_id, product_id)) = self.selected_real_identity() else {
                return;
            };
            self.run_hardware_task(
                window,
                cx,
                move || {
                    crate::hardware::verify_identity(&path, vendor_id, product_id)?;
                    crate::hardware::persistent_push(&path, snapshot, skip_verification)
                },
                move |this, result, window, cx| {
                    if !this.connected
                        || this.selected_device.as_deref() != Some(path_done.as_str())
                    {
                        return;
                    }
                    match result {
                        Ok(outcome) => this.finish_push(
                            outcome.committed,
                            outcome.warnings,
                            outcome.restarts,
                            true,
                            window,
                            cx,
                        ),
                        Err(error) => {
                            this.handle_hardware_failure(
                                "device:pushEq.writeFailed",
                                "device:pushEq.writeDisconnected",
                                format!("Failed to write EQ to DAC: {error}"),
                                window,
                                cx,
                            );
                        }
                    }
                },
            );
            return;
        }
        let Some(index) = self.selected_sim_device_index() else {
            return;
        };
        let committed = {
            let Some(device) = self.sim_devices.get_mut(index) else {
                return;
            };
            device.write_eq(&snapshot, true, None)
        };
        self.finish_push(committed, Vec::new(), false, false, window, cx);
    }

    fn finish_push(
        &mut self,
        committed: PEQData,
        warnings: Vec<String>,
        restarts: bool,
        real: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let normalized = self.normalize_active_peq(&committed);
        if normalized != self.peq {
            self.push_undo_snapshot();
            self.peq = normalized.clone();
            self.active_band = self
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
            self.recompute();
        }
        if warnings.is_empty() {
            self.last_pushed_peq = Some(normalized);
        } else {
            crate::diagnostics::record(
                crate::diagnostics::Level::Info,
                "device",
                format!("DAC EQ write warnings: {}", warnings.join("; ")),
            );
            self.last_pushed_peq = Some(normalized);
        }
        if restarts {
            self.disconnect_simulated(window, cx);
            let message = self.t("device:pushEq.savedRestarting");
            self.show_toast(message, ToastKind::Success, cx);
            cx.notify();
            return;
        }
        let message = if !warnings.is_empty() {
            self.tr_args(
                "device:pushEq.completionWarnings",
                &[
                    ("message", self.t("device:pushEq.savedEqToDac").as_ref()),
                    ("warnings", &warnings.join(" · ")),
                ],
            )
        } else if real {
            self.t("device:pushEq.savedEqToDac")
        } else {
            self.t("device:pushEq.eqWriteSimulated")
        };
        self.show_toast(message, ToastKind::Success, cx);
        cx.notify();
    }

    fn finish_utility_update(
        &mut self,
        path: &str,
        result: Result<crate::hardware::UtilitySnapshot, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.connected || self.selected_device.as_deref() != Some(path) {
            return;
        }
        match result {
            Ok(snapshot) => {
                if let Some(index) = self.selected_real_device_index() {
                    Self::apply_utility_from_ref(&mut self.real_devices, index, &snapshot);
                }
                self.sync_sim_controls(window, cx);
            }
            Err(error) => {
                self.handle_hardware_failure(
                    "device:deviceView.updateFailed",
                    "device:deviceView.updateFailed",
                    format!("Failed to update DAC control: {error}"),
                    window,
                    cx,
                );
            }
        }
    }

    pub(super) fn set_sim_filter_mode(
        &mut self,
        mode: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected_real_device_index().is_some() {
            if self.hardware_busy {
                self.sync_sim_controls(window, cx);
                return;
            }
            let Some(path) = self.selected_device.clone() else {
                return;
            };
            let path_done = path.clone();
            let mode = mode.to_string();
            let Some((vendor_id, product_id)) = self.selected_real_identity() else {
                return;
            };
            self.run_hardware_task(
                window,
                cx,
                move || {
                    crate::hardware::verify_identity(&path, vendor_id, product_id)?;
                    crate::hardware::set_filter_mode(&path, &mode)
                },
                move |this, result, window, cx| {
                    this.finish_utility_update(&path_done, result, window, cx);
                },
            );
            return;
        }
        if let Some(index) = self.selected_sim_device_index()
            && let Some(device) = self.sim_devices.get_mut(index)
        {
            let _ = device.set_filter_mode(mode);
        }
        cx.notify();
    }

    pub(super) fn set_sim_amp_mode(
        &mut self,
        class_ab: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected_real_device_index().is_some() {
            if self.hardware_busy {
                self.sync_sim_controls(window, cx);
                return;
            }
            let Some(path) = self.selected_device.clone() else {
                return;
            };
            let path_done = path.clone();
            let Some((vendor_id, product_id)) = self.selected_real_identity() else {
                return;
            };
            self.run_hardware_task(
                window,
                cx,
                move || {
                    crate::hardware::verify_identity(&path, vendor_id, product_id)?;
                    crate::hardware::set_amp_mode(&path, class_ab)
                },
                move |this, result, window, cx| {
                    this.finish_utility_update(&path_done, result, window, cx);
                },
            );
            return;
        }
        if let Some(index) = self.selected_sim_device_index()
            && let Some(device) = self.sim_devices.get_mut(index)
        {
            let _ = device.set_amp_mode(class_ab);
        }
        cx.notify();
    }

    pub(super) fn set_sim_output_gain(
        &mut self,
        high: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected_real_device_index().is_some() {
            if self.hardware_busy {
                self.sync_sim_controls(window, cx);
                return;
            }
            let Some(path) = self.selected_device.clone() else {
                return;
            };
            let path_done = path.clone();
            let Some((vendor_id, product_id)) = self.selected_real_identity() else {
                return;
            };
            self.run_hardware_task(
                window,
                cx,
                move || {
                    crate::hardware::verify_identity(&path, vendor_id, product_id)?;
                    crate::hardware::set_gain_mode(&path, high)
                },
                move |this, result, window, cx| {
                    this.finish_utility_update(&path_done, result, window, cx);
                },
            );
            return;
        }
        if let Some(index) = self.selected_sim_device_index()
            && let Some(device) = self.sim_devices.get_mut(index)
        {
            let _ = device.set_output_gain(high);
        }
        cx.notify();
    }

    pub(super) fn set_sim_balance(
        &mut self,
        balance: i32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected_real_device_index().is_some() {
            if self.hardware_busy {
                self.sync_sim_controls(window, cx);
                return;
            }
            let Some(path) = self.selected_device.clone() else {
                return;
            };
            let path_done = path.clone();
            let Some((vendor_id, product_id)) = self.selected_real_identity() else {
                return;
            };
            self.run_hardware_task(
                window,
                cx,
                move || {
                    crate::hardware::verify_identity(&path, vendor_id, product_id)?;
                    crate::hardware::set_balance(&path, balance as i8)
                },
                move |this, result, window, cx| {
                    this.finish_utility_update(&path_done, result, window, cx);
                },
            );
            return;
        }
        if let Some(index) = self.selected_sim_device_index()
            && let Some(device) = self.sim_devices.get_mut(index)
        {
            let _ = device.set_channel_balance(balance);
        }
        cx.notify();
    }

    pub(super) fn set_sim_mic_volume(
        &mut self,
        volume: i32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected_real_device_index().is_some() {
            if self.hardware_busy {
                self.sync_sim_controls(window, cx);
                return;
            }
            let Some(path) = self.selected_device.clone() else {
                return;
            };
            let path_done = path.clone();
            let Some((vendor_id, product_id)) = self.selected_real_identity() else {
                return;
            };
            self.run_hardware_task(
                window,
                cx,
                move || {
                    crate::hardware::verify_identity(&path, vendor_id, product_id)?;
                    crate::hardware::set_mic_volume(&path, volume as i8)
                },
                move |this, result, window, cx| {
                    this.finish_utility_update(&path_done, result, window, cx);
                },
            );
            return;
        }
        if let Some(index) = self.selected_sim_device_index()
            && let Some(device) = self.sim_devices.get_mut(index)
        {
            let _ = device.set_mic_volume(volume);
        }
        cx.notify();
    }

    pub(super) fn set_sim_dawn_control(
        &mut self,
        control: &str,
        value: i32,
        cx: &mut Context<Self>,
    ) {
        if let Some(index) = self.selected_sim_device_index()
            && let Some(device) = self.sim_devices.get_mut(index)
        {
            let _ = device.set_dawn_control(control, value);
        }
        cx.notify();
    }

    pub(super) fn set_sim_ja11_control(
        &mut self,
        control: &str,
        value: i32,
        cx: &mut Context<Self>,
    ) {
        if let Some(index) = self.selected_sim_device_index()
            && let Some(device) = self.sim_devices.get_mut(index)
        {
            let _ = device.set_ja11(control, Some(value));
        }
        cx.notify();
    }

    pub(super) fn set_sim_melody_preset(&mut self, preset: i32, cx: &mut Context<Self>) {
        let Some(index) = self.selected_sim_device_index() else {
            return;
        };
        if let Some(device) = self.sim_devices.get_mut(index) {
            let _ = device.melody_preset(Some(preset));
        }
        cx.notify();
    }

    pub(super) fn set_sim_cayin_control(
        &mut self,
        control: &str,
        value: i32,
        cx: &mut Context<Self>,
    ) {
        if let Some(index) = self.selected_sim_device_index()
            && let Some(device) = self.sim_devices.get_mut(index)
        {
            let _ = device.cayin_control(control, Some(value));
        }
        cx.notify();
    }

    pub(super) fn request_sim_reset_eq(&mut self, cx: &mut Context<Self>) {
        self.open_confirm(
            ConfirmState {
                title: self.t("device:resetDeviceEq.resetDeviceEq"),
                message: self.t("device:resetDeviceEq.confirmation"),
                confirm_label: self.t("device:resetDeviceEq.reset"),
                cancel_label: self.t("shell:actions.cancel"),
                danger: true,
                action: ConfirmAction::SimResetEq,
            },
            cx,
        );
    }

    pub(super) fn request_sim_reset_controls(&mut self, cx: &mut Context<Self>) {
        self.open_confirm(
            ConfirmState {
                title: self.t("device:deviceView.resetControlsTitle"),
                message: self.t("device:deviceView.resetControlsConfirmation"),
                confirm_label: self.t("device:deviceView.resetControls"),
                cancel_label: self.t("shell:actions.cancel"),
                danger: true,
                action: ConfirmAction::SimResetControls,
            },
            cx,
        );
    }

    pub(super) fn request_sim_factory_reset(&mut self, cx: &mut Context<Self>) {
        self.open_confirm(
            ConfirmState {
                title: self.t("device:deviceView.factoryResetTitle"),
                message: self.t("device:deviceView.factoryResetConfirmation"),
                confirm_label: self.t("device:deviceView.factoryReset"),
                cancel_label: self.t("shell:actions.cancel"),
                danger: true,
                action: ConfirmAction::SimFactoryReset,
            },
            cx,
        );
    }

    pub(super) fn apply_sim_reset_eq(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.hardware_busy {
            return;
        }
        if self.selected_real_device_index().is_some() {
            let Some(path) = self.selected_device.clone() else {
                return;
            };
            let path_done = path.clone();
            let Some((vendor_id, product_id)) = self.selected_real_identity() else {
                return;
            };
            self.run_hardware_task(
                window,
                cx,
                move || -> Result<ResetEqOutcome, String> {
                    crate::hardware::verify_identity(&path, vendor_id, product_id)?;
                    let restarts = crate::hardware::reset_eq(&path)?;
                    if restarts {
                        return Ok(ResetEqOutcome {
                            restarts: true,
                            read: None,
                        });
                    }
                    let read = crate::hardware::read_eq(&path).ok();
                    Ok(ResetEqOutcome {
                        restarts: false,
                        read,
                    })
                },
                move |this, result, window, cx| {
                    if !this.connected
                        || this.selected_device.as_deref() != Some(path_done.as_str())
                    {
                        return;
                    }
                    match result {
                        Ok(outcome) => {
                            if outcome.restarts {
                                this.disconnect_simulated(window, cx);
                                let message = this.t("device:deviceOperations.resetRestarting");
                                this.show_toast(message, ToastKind::Success, cx);
                            } else {
                                if let Some((raw, warnings)) = outcome.read {
                                    this.finish_pull(raw, warnings, true, window, cx);
                                    let message = this.t("device:deviceOperations.resetComplete");
                                    this.show_toast(message, ToastKind::Success, cx);
                                } else {
                                    crate::diagnostics::record(
                                        crate::diagnostics::Level::Error,
                                        "device",
                                        "Device EQ reset, but reading it back failed",
                                    );
                                    let message =
                                        this.t("device:deviceOperations.resetReadbackFailed");
                                    this.show_toast(message, ToastKind::Error, cx);
                                }
                            }
                        }
                        Err(error) => {
                            this.handle_hardware_failure(
                                "device:resetDeviceEq.resetFailed",
                                "device:resetDeviceEq.resetFailed",
                                format!("Failed to reset device EQ: {error}"),
                                window,
                                cx,
                            );
                        }
                    }
                },
            );
            return;
        }
        if let Some(index) = self.selected_sim_device_index()
            && let Some(device) = self.sim_devices.get_mut(index)
        {
            device.reset_eq();
        }
        self.show_toast(
            self.t("device:deviceOperations.resetComplete"),
            ToastKind::Success,
            cx,
        );
        cx.notify();
    }

    pub(super) fn apply_sim_reset_controls(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.hardware_busy {
            return;
        }
        if self.selected_real_device_index().is_some() {
            let Some(path) = self.selected_device.clone() else {
                return;
            };
            let path_done = path.clone();
            let Some((vendor_id, product_id)) = self.selected_real_identity() else {
                return;
            };
            self.run_hardware_task(
                window,
                cx,
                move || {
                    crate::hardware::verify_identity(&path, vendor_id, product_id)?;
                    crate::hardware::reset_controls(&path)
                },
                move |this, result, window, cx| {
                    if !this.connected
                        || this.selected_device.as_deref() != Some(path_done.as_str())
                    {
                        return;
                    }
                    match result {
                        Ok(snapshot) => {
                            if let Some(index) = this.selected_real_device_index() {
                                Self::apply_utility_from_ref(
                                    &mut this.real_devices,
                                    index,
                                    &snapshot,
                                );
                            }
                            this.sync_sim_controls(window, cx);
                            let message = this.t("device:deviceView.controlsReset");
                            this.show_toast(message, ToastKind::Success, cx);
                        }
                        Err(error) => {
                            this.handle_hardware_failure(
                                "device:deviceView.controlsResetFailed",
                                "device:deviceView.controlsResetFailed",
                                format!("Failed to reset device controls: {error}"),
                                window,
                                cx,
                            );
                        }
                    }
                },
            );
            return;
        }
        if let Some(index) = self.selected_sim_device_index()
            && let Some(device) = self.sim_devices.get_mut(index)
        {
            device.reset_controls();
        }
        self.show_toast(
            self.t("device:deviceView.controlsReset"),
            ToastKind::Success,
            cx,
        );
        cx.notify();
    }

    pub(super) fn apply_sim_factory_reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.hardware_busy {
            return;
        }
        if self.selected_real_device_index().is_some() {
            let Some(path) = self.selected_device.clone() else {
                return;
            };
            let path_done = path.clone();
            let Some((vendor_id, product_id)) = self.selected_real_identity() else {
                return;
            };
            self.run_hardware_task(
                window,
                cx,
                move || -> Result<FactoryResetOutcome, String> {
                    crate::hardware::verify_identity(&path, vendor_id, product_id)?;
                    crate::hardware::factory_reset(&path)?;
                    let utility = crate::hardware::utility_status(&path).ok();
                    let read = crate::hardware::read_eq(&path);
                    Ok(FactoryResetOutcome { utility, read })
                },
                move |this, result, window, cx| {
                    if !this.connected
                        || this.selected_device.as_deref() != Some(path_done.as_str())
                    {
                        return;
                    }
                    match result {
                        Ok(outcome) => {
                            if let Some(snapshot) = outcome.utility
                                && let Some(index) = this.selected_real_device_index()
                            {
                                Self::apply_utility_from_ref(
                                    &mut this.real_devices,
                                    index,
                                    &snapshot,
                                );
                                this.sync_sim_controls(window, cx);
                            }
                            match outcome.read {
                                Ok((raw, warnings)) => {
                                    this.finish_pull(raw, warnings, true, window, cx);
                                    let message = this.t("device:deviceView.factoryResetComplete");
                                    this.show_toast(message, ToastKind::Success, cx);
                                }
                                Err(error) => {
                                    let message = this.tr_args(
                                        "device:deviceView.factoryResetReadFailed",
                                        &[("error", &error)],
                                    );
                                    this.show_toast(message, ToastKind::Error, cx);
                                }
                            }
                        }
                        Err(error) => {
                            this.handle_hardware_failure(
                                "device:deviceView.factoryResetFailed",
                                "device:deviceView.factoryResetFailed",
                                format!("Failed to restore factory defaults: {error}"),
                                window,
                                cx,
                            );
                        }
                    }
                },
            );
            return;
        }
        if let Some(index) = self.selected_sim_device_index()
            && let Some(device) = self.sim_devices.get_mut(index)
        {
            device.factory_reset();
        }
        self.show_toast(
            self.t("device:deviceView.factoryResetComplete"),
            ToastKind::Success,
            cx,
        );
        cx.notify();
    }

    pub(super) fn render_device_chooser(&self, cx: &mut Context<Self>) -> AnyElement {
        if !self.device_chooser_open {
            return div().into_any_element();
        }
        let muted = design::muted();
        let foreground = design::text();
        let title = self.t("shell:actions.connect");
        let close_label = self.tr_args("shell:actions.close", &[("title", &title)]);
        let chosen = self
            .device_choice
            .clone()
            .or_else(|| self.selected_device.clone());
        let connected = self.connected;
        let mut list = v_flex().w_full().flex_col().gap(px(8.));
        if self.device_paths.is_empty() {
            list = list.child(
                v_flex()
                    .w_full()
                    .p(px(16.))
                    .gap(px(8.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(design::border_subtle())
                    .bg(design::bg_dark())
                    .child(
                        div()
                            .text_size(px(TYPE_LABEL))
                            .font_semibold()
                            .text_color(foreground)
                            .child(self.t("device:deviceChooser.noSupportedDacFound")),
                    )
                    .child(
                        div()
                            .text_size(px(TYPE_SMALL))
                            .line_height(relative(1.5))
                            .text_color(muted)
                            .child(self.t("device:deviceChooser.emptyDescription")),
                    ),
            );
        } else {
            for (choice_index, path) in self.device_paths.iter().enumerate() {
                let Some(device) = self.device_record_by_path(path) else {
                    continue;
                };
                let is_selected = chosen.as_deref() == Some(path.as_str());
                let name = device.profile_name.clone();
                let subtitle = if device.is_dummy {
                    self.t("device:deviceChooser.simulatedDeviceForTesting")
                } else {
                    SharedString::from(device.product_string.clone())
                };
                let vid = format!("{:04X}", device.vendor_id);
                let pid = format!("{:04X}", device.product_id);
                let mut header_row = h_flex().items_center().flex_wrap().gap(px(8.)).child(
                    div()
                        .text_size(px(TYPE_LABEL))
                        .font_semibold()
                        .text_color(foreground)
                        .child(name.clone()),
                );
                if device.is_dummy {
                    header_row = header_row.child(
                        div()
                            .rounded(px(4.))
                            .border_1()
                            .border_color(design::orange().opacity(0.45))
                            .px(px(5.))
                            .py(px(1.))
                            .text_size(px(10.))
                            .font_semibold()
                            .text_color(design::orange())
                            .child(self.t("device:deviceChooser.devBadge")),
                    );
                }
                let mut radio = div()
                    .size(px(20.))
                    .flex_none()
                    .rounded_full()
                    .border_1()
                    .border_color(if is_selected {
                        design::primary()
                    } else {
                        design::input_border()
                    })
                    .flex()
                    .items_center()
                    .justify_center();
                if is_selected {
                    radio = radio.child(div().size(px(10.)).rounded_full().bg(design::primary()));
                }
                let row_content = h_flex()
                    .w_full()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(px(0.))
                            .items_start()
                            .gap(px(4.))
                            .child(header_row)
                            .child(
                                div()
                                    .text_size(px(TYPE_SMALL))
                                    .text_color(muted)
                                    .child(subtitle),
                            )
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .font_family(cx.theme().mono_font_family.clone())
                                    .text_color(muted)
                                    .child(format!("VID {vid} · PID {pid}")),
                            ),
                    )
                    .child(radio);
                let path_for_click = path.clone();
                list = list.child(
                    Button::new(("device-choice", choice_index))
                        .ghost()
                        .w_full()
                        .min_h(px(88.))
                        .px(px(16.))
                        .py(px(12.))
                        .rounded(px(6.))
                        .border_1()
                        .border_color(if is_selected {
                            design::primary()
                        } else {
                            design::border()
                        })
                        .bg(if is_selected {
                            design::primary().opacity(0.12)
                        } else {
                            design::bg_dark()
                        })
                        .selected(is_selected)
                        .accessibility_label(name.clone())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.device_choice = Some(path_for_click.clone());
                            cx.notify();
                        }))
                        .child(row_content),
                );
            }
        }
        let can_connect = chosen.is_some();
        let connect_label = if connected {
            self.t("device:deviceChooser.switchToThisDevice")
        } else {
            self.t("device:deviceChooser.connectDac")
        };
        let scan_label = self.t("device:deviceChooser.scanForDevices");
        let intro = self.t("device:deviceChooser.introduction");
        let available = self.t("device:deviceChooser.availableDacs");
        let count = self.device_paths.len().to_string();
        let help_label = self.t("device:deviceChooser.connectionHelp");
        let reconnect_help = self.t("device:deviceChooser.reconnectHelp");
        let linux_help = self.t("device:deviceChooser.linuxSettingsHelp");

        div()
            .id("device-chooser-backdrop")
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
                cx.listener(|this, _, _, cx| this.close_device_chooser(cx)),
            )
            .child(
                v_flex()
                    .id("device-chooser-modal")
                    .role(Role::Dialog)
                    .aria_label(title.clone())
                    .w(px(480.))
                    .max_w(px(480.))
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
                                Button::new("device-chooser-close")
                                    .ghost()
                                    .h(px(36.))
                                    .w(px(36.))
                                    .p(px(0.))
                                    .rounded(px(6.))
                                    .accessibility_label(close_label)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.close_device_chooser(cx);
                                    }))
                                    .child(
                                        Icon::new(AssetIcon::X)
                                            .with_size(px(16.))
                                            .text_color(muted),
                                    ),
                            ),
                    )
                    .child(
                        v_flex()
                            .id("device-chooser-scroll")
                            .w_full()
                            .flex_1()
                            .min_h(px(0.))
                            .overflow_y_scroll()
                            .p(px(16.))
                            .gap(px(16.))
                            .child(
                                h_flex()
                                    .w_full()
                                    .items_start()
                                    .gap(px(12.))
                                    .child(
                                        Icon::new(AssetIcon::Usb)
                                            .with_size(px(22.))
                                            .text_color(muted),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .text_size(px(TYPE_LABEL))
                                            .line_height(relative(1.5))
                                            .text_color(muted)
                                            .child(intro),
                                    ),
                            )
                            .child(
                                Button::new("device-scan")
                                    .secondary()
                                    .w_full()
                                    .h(px(40.))
                                    .rounded(px(6.))
                                    .accessibility_label(scan_label.clone())
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.scan_sim_devices(window, cx);
                                    }))
                                    .child(
                                        h_flex()
                                            .items_center()
                                            .gap(px(8.))
                                            .child(Icon::new(AssetIcon::Search).with_size(px(18.)))
                                            .child(
                                                div()
                                                    .text_size(px(TYPE_LABEL))
                                                    .font_medium()
                                                    .child(scan_label),
                                            ),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .text_size(px(TYPE_BODY))
                                            .font_semibold()
                                            .text_color(foreground)
                                            .child(available),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(TYPE_SMALL))
                                            .text_color(muted)
                                            .child(count),
                                    ),
                            )
                            .child(list)
                            .child(
                                Button::new("device-browse-supported")
                                    .ghost()
                                    .h(px(36.))
                                    .px(px(4.))
                                    .rounded(px(6.))
                                    .accessibility_label(self.t("device:catalog.browse"))
                                    .on_click(|_, _, cx| {
                                        cx.open_url(
                                            "https://bukutsu.github.io/glacier-eq/#/supported-devices",
                                        );
                                    })
                                    .child(
                                        h_flex()
                                            .items_center()
                                            .gap(px(6.))
                                            .child(
                                                Icon::new(AssetIcon::ExternalLink)
                                                    .with_size(px(14.))
                                                    .text_color(design::blue()),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(TYPE_SMALL))
                                                    .text_color(design::blue())
                                                    .child(self.t("device:catalog.browse")),
                                            ),
                                    ),
                            )
                            .child(
                                v_flex()
                                    .w_full()
                                    .gap(px(4.))
                                    .pt(px(12.))
                                    .border_t_1()
                                    .border_color(design::border_subtle())
                                    .child(
                                        div()
                                            .text_size(px(TYPE_SMALL))
                                            .font_medium()
                                            .text_color(muted)
                                            .child(help_label),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(TYPE_SMALL))
                                            .line_height(relative(1.5))
                                            .text_color(muted)
                                            .child(format!("• {reconnect_help}")),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(TYPE_SMALL))
                                            .line_height(relative(1.5))
                                            .text_color(muted)
                                            .child(format!("• {linux_help}")),
                                    ),
                            ),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .p(px(12.))
                            .px(px(16.))
                            .border_t_1()
                            .border_color(design::border_subtle())
                            .bg(design::card())
                            .child(
                                Button::new("device-chooser-connect")
                                    .primary()
                                    .disabled(!can_connect)
                                    .w_full()
                                    .min_h(px(44.))
                                    .rounded(px(6.))
                                    .accessibility_label(connect_label.clone())
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        let Some(path) = this.device_choice.clone() else {
                                            return;
                                        };
                                        this.request_connect_preview(&path, window, cx);
                                    }))
                                    .child(connect_label),
                            ),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn render_protocol_preview(&self, _cx: &mut Context<Self>) -> AnyElement {
        if !cfg!(debug_assertions) || !self.is_simulated_selected() {
            return div().into_any_element();
        }
        let Some(device) = self.selected_sim_device() else {
            return div().into_any_element();
        };
        let muted = design::muted();
        let foreground = design::text();
        let title = self.t("device:devProtocolPreview.protocolModelPreview");
        let desc = self.t("device:devProtocolPreview.description");
        let status = if device.hardware_eq {
            self.tr_args(
                "device:devProtocolPreview.previewEq",
                &[
                    ("name", device.profile_name.as_str()),
                    ("count", &device.capabilities.num_bands.to_string()),
                    (
                        "rate",
                        &((device.capabilities.dsp_sample_rate / 1000.0).round() as i64)
                            .to_string(),
                    ),
                ],
            )
        } else {
            self.tr_args(
                "device:devProtocolPreview.previewNoEq",
                &[("name", device.profile_name.as_str())],
            )
        };
        v_flex()
            .w_full()
            .flex_col()
            .rounded(px(10.))
            .border_1()
            .border_color(design::border_subtle())
            .bg(design::card())
            .px(px(16.))
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap(px(16.))
                    .py(px(12.))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(px(0.))
                            .gap(px(4.))
                            .child(
                                div()
                                    .text_size(px(TYPE_LABEL))
                                    .font_medium()
                                    .text_color(foreground)
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_size(px(TYPE_SMALL))
                                    .line_height(relative(1.5))
                                    .text_color(muted)
                                    .child(desc),
                            ),
                    )
                    .child(
                        div().w(px(240.)).flex_none().child(
                            Select::new(&self.preview_select)
                                .accessibility_label(
                                    self.t("device:devProtocolPreview.protocolModelPreview"),
                                )
                                .w_full()
                                .h(px(36.))
                                .px(px(10.))
                                .rounded(px(6.))
                                .bg(design::field())
                                .border_color(design::input_border())
                                .text_color(foreground)
                                .text_size(px(TYPE_LABEL)),
                        ),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .border_t_1()
                    .border_color(design::border_subtle())
                    .py(px(12.))
                    .text_size(px(TYPE_SMALL))
                    .line_height(relative(1.5))
                    .text_color(muted)
                    .child(status),
            )
            .into_any_element()
    }

    pub(super) fn render_sim_controls(&self, cx: &mut Context<Self>) -> AnyElement {
        let muted = design::muted();
        let foreground = design::text();
        let Some(device) = self.selected_sim_device() else {
            return div().into_any_element();
        };
        if !device.utility.supported {
            let simulated = self.is_simulated_selected();
            return v_flex()
                .w_full()
                .rounded(px(10.))
                .border_1()
                .border_color(design::border())
                .bg(design::card())
                .p(px(24.))
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .text_size(px(TYPE_LABEL))
                        .font_semibold()
                        .text_color(foreground)
                        .child(if simulated {
                            self.t("device:deviceView.simulationMode")
                        } else {
                            self.t("device:deviceView.controlsUnavailable")
                        }),
                )
                .child(
                    div()
                        .text_align(TextAlign::Center)
                        .text_size(px(TYPE_SMALL))
                        .line_height(relative(1.5))
                        .text_color(muted)
                        .child(if simulated {
                            self.t("device:deviceView.unsupportedSimulationDescription")
                        } else {
                            self.t("device:deviceView.unsupportedControlsDescription")
                        }),
                )
                .into_any_element();
        }
        let utility = &device.utility;
        let filter_title = self.t("device:deviceView.reconstructionFilter");
        let filter_desc = self.t("device:deviceView.filterDescription");
        let filter_row = h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap(px(16.))
            .px(px(16.))
            .py(px(16.))
            .border_b_1()
            .border_color(design::border_subtle())
            .child(
                v_flex()
                    .flex_1()
                    .min_w(px(0.))
                    .gap(px(4.))
                    .child(
                        div()
                            .text_size(px(TYPE_LABEL))
                            .font_medium()
                            .text_color(foreground)
                            .child(filter_title),
                    )
                    .child(
                        div()
                            .text_size(px(TYPE_SMALL))
                            .line_height(relative(1.5))
                            .text_color(muted)
                            .child(filter_desc),
                    ),
            )
            .child(
                div().w(px(320.)).flex_none().child(
                    Select::new(&self.utility_filter_select)
                        .accessibility_label(self.t("device:deviceView.reconstructionFilter"))
                        .w_full()
                        .h(px(36.))
                        .px(px(10.))
                        .rounded(px(6.))
                        .bg(design::field())
                        .border_color(design::input_border())
                        .text_color(foreground)
                        .text_size(px(TYPE_LABEL)),
                ),
            );

        let amp_title = self.t("device:deviceView.amplifier");
        let amp_desc = self.t("device:deviceView.amplifierDescription");
        let class_h = self.t("device:deviceView.classH");
        let class_ab = self.t("device:deviceView.classAb");
        let amp_value = if utility.amp_mode_class_ab { "ab" } else { "h" };
        let amp_row = self.render_segmented_device_row(
            "sim-amp",
            amp_title,
            amp_desc,
            vec![("h", class_h), ("ab", class_ab)],
            amp_value,
            cx,
            |this, value, window, cx| this.set_sim_amp_mode(value == "ab", window, cx),
        );

        let gain_title = self.t("device:deviceView.gain");
        let gain_desc = self.t("device:deviceView.gainDescription");
        let low_label = self.t("device:deviceView.low");
        let high_label = self.t("device:deviceView.high");
        let gain_value = if utility.high_gain_mode {
            "high"
        } else {
            "low"
        };
        let gain_row = self.render_segmented_device_row(
            "sim-gain",
            gain_title,
            gain_desc,
            vec![("low", low_label), ("high", high_label)],
            gain_value,
            cx,
            |this, value, window, cx| this.set_sim_output_gain(value == "high", window, cx),
        );

        let balance_value = if utility.channel_balance == 0 {
            self.t("device:deviceView.balanceCenter")
        } else if utility.channel_balance > 0 {
            self.tr_args(
                "device:deviceView.balanceRight",
                &[("balance", &utility.channel_balance.to_string())],
            )
        } else {
            self.tr_args(
                "device:deviceView.balanceLeft",
                &[("balance", &(-utility.channel_balance).to_string())],
            )
        };
        let balance_title = self.t("device:deviceView.channelBalance");
        let balance_desc = self.t("device:deviceView.balanceDescription");
        let balance_row = v_flex()
            .w_full()
            .gap(px(10.))
            .px(px(16.))
            .py(px(14.))
            .border_b_1()
            .border_color(design::border_subtle())
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(px(0.))
                            .gap(px(4.))
                            .child(
                                div()
                                    .text_size(px(TYPE_LABEL))
                                    .font_medium()
                                    .text_color(foreground)
                                    .child(balance_title.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(TYPE_SMALL))
                                    .line_height(relative(1.5))
                                    .text_color(muted)
                                    .child(balance_desc),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(TYPE_LABEL))
                            .text_color(foreground)
                            .child(balance_value),
                    ),
            )
            .child(Slider::new(&self.device_balance_slider).accessibility_label(balance_title));

        let mic_value = self.t("editor:preamp.gain");
        let _ = mic_value;
        let mic_label = SharedString::from(format!("{} dB", utility.mic_volume_db));
        let mic_title = self.t("device:deviceView.microphoneSidetone");
        let mic_desc = self.t("device:deviceView.sidetoneDescription");
        let mic_row = v_flex()
            .w_full()
            .gap(px(10.))
            .px(px(16.))
            .py(px(14.))
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(px(0.))
                            .gap(px(4.))
                            .child(
                                div()
                                    .text_size(px(TYPE_LABEL))
                                    .font_medium()
                                    .text_color(foreground)
                                    .child(mic_title.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(TYPE_SMALL))
                                    .line_height(relative(1.5))
                                    .text_color(muted)
                                    .child(mic_desc),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(TYPE_LABEL))
                            .text_color(foreground)
                            .child(mic_label),
                    ),
            )
            .child(Slider::new(&self.device_mic_slider).accessibility_label(mic_title));

        v_flex()
            .w_full()
            .flex_col()
            .rounded(px(10.))
            .border_1()
            .border_color(design::border())
            .bg(design::card())
            .overflow_hidden()
            .child(filter_row)
            .child(self.render_filter_response_section(&utility.filter_mode, cx))
            .child(amp_row)
            .child(gain_row)
            .child(balance_row)
            .child(mic_row)
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_segmented_device_row(
        &self,
        id_prefix: &'static str,
        title: SharedString,
        desc: SharedString,
        options: Vec<(&'static str, SharedString)>,
        current: &'static str,
        cx: &mut Context<Self>,
        on_change: impl Fn(&mut Self, &'static str, &mut Window, &mut Context<Self>) + 'static + Copy,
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
            .child(
                v_flex()
                    .flex_1()
                    .min_w(px(0.))
                    .gap(px(4.))
                    .child(
                        div()
                            .text_size(px(TYPE_LABEL))
                            .font_medium()
                            .text_color(foreground)
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(TYPE_SMALL))
                            .line_height(relative(1.5))
                            .text_color(muted)
                            .child(desc),
                    ),
            )
            .child(group)
    }

    fn sim_info_block(&self, title: SharedString, desc: Option<SharedString>) -> Div {
        let mut info = v_flex().flex_1().min_w(px(0.)).gap(px(4.)).child(
            div()
                .text_size(px(TYPE_LABEL))
                .font_medium()
                .text_color(design::text())
                .child(title),
        );
        if let Some(desc) = desc {
            info = info.child(
                div()
                    .text_size(px(TYPE_SMALL))
                    .line_height(relative(1.5))
                    .text_color(design::muted())
                    .child(desc),
            );
        }
        info
    }

    fn sim_select_wrapper(
        &self,
        width: f32,
        state: &Entity<SelectState<Vec<SharedString>>>,
        aria: SharedString,
    ) -> Div {
        div().w(px(width)).flex_none().child(
            Select::new(state)
                .accessibility_label(aria)
                .w_full()
                .h(px(36.))
                .px(px(10.))
                .rounded(px(6.))
                .bg(design::field())
                .border_color(design::input_border())
                .text_color(design::text())
                .text_size(px(TYPE_LABEL)),
        )
    }

    fn sim_note_refresh_row(&self, note: SharedString, cx: &mut Context<Self>) -> Div {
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
                Button::new("sim-refresh-controls")
                    .ghost()
                    .h(px(28.))
                    .w(px(28.))
                    .p(px(0.))
                    .rounded(px(6.))
                    .accessibility_label(self.t("device:ja11Controls.refreshSettings"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.sync_sim_controls(window, cx);
                        cx.notify();
                    }))
                    .child(
                        Icon::new(AssetIcon::RotateCw)
                            .with_size(px(16.))
                            .text_color(design::muted()),
                    ),
            )
    }

    fn sim_select_row(
        &self,
        title: SharedString,
        desc: Option<SharedString>,
        state: &Entity<SelectState<Vec<SharedString>>>,
        width: f32,
        bordered: bool,
    ) -> Div {
        let mut row = h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap(px(16.))
            .px(px(16.))
            .py(px(16.))
            .child(self.sim_info_block(title.clone(), desc))
            .child(self.sim_select_wrapper(width, state, title));
        if bordered {
            row = row.border_b_1().border_color(design::border_subtle());
        }
        row
    }

    #[allow(clippy::too_many_arguments)]
    fn sim_slider_row(
        &self,
        title: SharedString,
        desc: Option<SharedString>,
        value: SharedString,
        slider: &Entity<SliderState>,
        bordered: bool,
    ) -> Div {
        let mut row = v_flex()
            .w_full()
            .gap(px(10.))
            .px(px(16.))
            .py(px(14.))
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(self.sim_info_block(title.clone(), desc))
                    .child(
                        div()
                            .text_size(px(TYPE_LABEL))
                            .text_color(design::text())
                            .child(value),
                    ),
            )
            .child(Slider::new(slider).accessibility_label(title));
        if bordered {
            row = row.border_b_1().border_color(design::border_subtle());
        }
        row
    }

    fn sim_card(children: Vec<AnyElement>) -> Div {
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

    pub(super) fn render_filter_response_section(&self, mode: &str, cx: &mut Context<Self>) -> Div {
        let muted = design::muted();
        let title = self.t("device:dacFilterVisual.filterResponse");
        let open = self.filter_response_open;
        let summary = Button::new("filter-response-toggle")
            .ghost()
            .w_full()
            .h(px(44.))
            .px(px(16.))
            .rounded(px(0.))
            .accessibility_label(title.clone())
            .on_click(cx.listener(|this, _, _, cx| {
                this.filter_response_open = !this.filter_response_open;
                cx.notify();
            }))
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(TYPE_LABEL))
                            .font_medium()
                            .text_color(design::text())
                            .child(title),
                    )
                    .child(
                        Icon::new(if open {
                            AssetIcon::ChevronUp
                        } else {
                            AssetIcon::ChevronDown
                        })
                        .with_size(px(16.))
                        .text_color(muted),
                    ),
            );
        let mut section = v_flex()
            .w_full()
            .flex_col()
            .border_b_1()
            .border_color(design::border_subtle())
            .child(summary);
        if !open {
            return section;
        }
        let impulse_label = self.t("device:dacFilterVisual.impulse");
        let rolloff_label = self.t("device:dacFilterVisual.rollOff");
        let show_freq = self.filter_response_freq;
        let mode_name = SharedString::from(mode.to_string());
        let domain_toggle = h_flex()
            .items_center()
            .gap(px(2.))
            .p(px(2.))
            .rounded(px(6.))
            .bg(design::accent())
            .child(
                Button::new("filter-domain-time")
                    .h(px(30.))
                    .px(px(10.))
                    .rounded(px(4.))
                    .selected(!show_freq)
                    .accessibility_label(impulse_label.clone())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.filter_response_freq = false;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .text_size(px(TYPE_SMALL))
                            .text_color(if show_freq { muted } else { design::text() })
                            .child(impulse_label),
                    ),
            )
            .child(
                Button::new("filter-domain-freq")
                    .h(px(30.))
                    .px(px(10.))
                    .rounded(px(4.))
                    .selected(show_freq)
                    .accessibility_label(rolloff_label.clone())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.filter_response_freq = true;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .text_size(px(TYPE_SMALL))
                            .text_color(if show_freq { design::text() } else { muted })
                            .child(rolloff_label),
                    ),
            );
        let slow = mode.starts_with("Slow");
        let nos = mode == "NON-OS";
        let linear = mode.ends_with("PC");
        let curve_color = design::ring();
        let grid_color = design::canvas_grid();
        let chart = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let plot_left = bounds.origin.x + px(40.);
                let plot_top = bounds.origin.y + px(14.);
                let plot_w = bounds.size.width - px(54.);
                let plot_h = bounds.size.height - px(36.);
                if plot_w < px(4.) || plot_h < px(4.) {
                    return;
                }
                for i in 0..=4 {
                    let y = plot_top + plot_h * (i as f32 / 4.0);
                    window.paint_quad(quad(
                        Bounds {
                            origin: point(plot_left, y),
                            size: size(plot_w, px(1.)),
                        },
                        px(0.),
                        grid_color,
                        px(0.),
                        transparent_black(),
                        Default::default(),
                    ));
                }
                for i in 0..=5 {
                    let x = plot_left + plot_w * (i as f32 / 5.0);
                    window.paint_quad(quad(
                        Bounds {
                            origin: point(x, plot_top),
                            size: size(px(1.), plot_h),
                        },
                        px(0.),
                        grid_color,
                        px(0.),
                        transparent_black(),
                        Default::default(),
                    ));
                }
                let mut builder = PathBuilder::stroke(px(2.0));
                let samples = 80;
                for i in 0..=samples {
                    let t = i as f32 / samples as f32;
                    let (value, y_min, y_max) = if show_freq {
                        let freq = 10.0 * 2400.0_f32.powf(t);
                        let cutoff = if slow { 15_000.0 } else { 19_000.0 };
                        let ratio = (freq / cutoff).powi(4);
                        let db = if nos {
                            -60.0 * (t * t)
                        } else {
                            -60.0 * ratio / (1.0 + ratio)
                        };
                        (db, -60.0_f32, 0.0_f32)
                    } else {
                        let ms = -0.6 + 1.2 * t;
                        let width = if slow {
                            0.26
                        } else if nos {
                            0.12
                        } else {
                            0.16
                        };
                        let envelope = (-(ms / width).powi(2)).exp();
                        let phase = if linear { 20.0 } else { 30.0 };
                        let mut value = envelope * (ms * phase).cos();
                        if !linear {
                            value *= (0.15 - ms * 2.0).clamp(0.3, 1.8);
                        }
                        (value, -0.5_f32, 1.1_f32)
                    };
                    let clamped = value.clamp(y_min, y_max);
                    let x = plot_left + plot_w * t;
                    let y = plot_top + plot_h * (1.0 - (clamped - y_min) / (y_max - y_min));
                    if i == 0 {
                        builder.move_to(point(x, y));
                    } else {
                        builder.line_to(point(x, y));
                    }
                }
                if let Ok(path) = builder.build() {
                    window.paint_path(path, curve_color);
                }
            },
        )
        .w_full()
        .h(px(136.));
        let panel = v_flex()
            .w_full()
            .flex_col()
            .gap(px(8.))
            .mx(px(16.))
            .mb(px(14.))
            .p(px(10.))
            .rounded(px(6.))
            .border_1()
            .border_color(design::border_subtle())
            .bg(design::bg_dark())
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(TYPE_SMALL))
                            .font_semibold()
                            .text_color(design::text())
                            .child(mode_name),
                    )
                    .child(domain_toggle),
            )
            .child(chart);
        section = section.child(panel);
        section
    }

    pub(super) fn render_sim_dawn_controls(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(device) = self.selected_sim_device() else {
            return div().into_any_element();
        };
        if device.controls != Some(glacier_core::device::Controls::DawnPro) {
            return div().into_any_element();
        }
        let state = device.dawn.clone();
        let note = self.t("device:dawnProControls.changesApplyImmediately");
        let filter_title = self.t("device:dawnProControls.reconstructionFilter");
        let filter_desc = self.t("device:dawnProControls.filterDescription");
        let gain_title = self.t("device:dawnProControls.gain");
        let gain_desc = self.t("device:dawnProControls.gainDescription");
        let low = self.t("device:dawnProControls.low");
        let high = self.t("device:dawnProControls.high");
        let volume_title = self.t("device:dawnProControls.dacVolume");
        let volume_desc = self.t("device:dawnProControls.volumeDescription");
        let volume_value = SharedString::from(format!("{}/60", state.volume_step));
        let code = SharedString::from(format!("{:02X}", state.volume_raw));
        let attenuation = self.tr_args(
            "device:dawnProControls.attenuationCode",
            &[("code", code.as_ref())],
        );
        let led_title = self.t("device:dawnProControls.indicatorLed");
        let led_desc = self.t("device:dawnProControls.ledDescription");
        let gain_row = self.render_segmented_device_row(
            "sim-dawn-gain",
            gain_title,
            gain_desc,
            vec![("low", low), ("high", high)],
            if state.high_gain { "high" } else { "low" },
            cx,
            |this, value, _window, cx| {
                this.set_sim_dawn_control("gain", if value == "high" { 1 } else { 0 }, cx);
            },
        );
        let volume_row = self
            .sim_slider_row(
                volume_title,
                Some(volume_desc),
                volume_value,
                &self.dawn_volume_slider,
                true,
            )
            .child(
                div()
                    .px(px(16.))
                    .pb(px(14.))
                    .text_size(px(TYPE_SMALL))
                    .text_color(design::muted())
                    .child(attenuation),
            );
        let filter_row = self.sim_select_row(
            filter_title,
            Some(filter_desc),
            &self.dawn_filter_select,
            240.0,
            true,
        );
        let led_row = self.sim_select_row(
            led_title,
            Some(led_desc),
            &self.dawn_led_select,
            240.0,
            false,
        );
        v_flex()
            .w_full()
            .flex_col()
            .gap(px(12.))
            .child(self.sim_note_refresh_row(note, cx))
            .child(Self::sim_card(vec![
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

    pub(super) fn render_sim_ja11_controls(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(device) = self.selected_sim_device() else {
            return div().into_any_element();
        };
        if device.controls != Some(glacier_core::device::Controls::Ja11) {
            return div().into_any_element();
        }
        let state = device.ja11.clone();
        let note = self.t("device:ja11Controls.simulationDescription");
        let mic_title = self.t("device:ja11Controls.inlineMicrophone");
        let mic_desc = self.t("device:ja11Controls.mayBrieflyDisconnect");
        let weak = cx.entity().downgrade();
        let mic_switch = Switch::new("sim-ja11-microphone")
            .with_size(Size::Large)
            .checked(state.microphone == 1)
            .accessibility_label(mic_title.clone())
            .on_change(move |next, _window, cx| {
                let value = if *next { 1 } else { 0 };
                let _ = weak.update(cx, |this, cx| {
                    this.set_sim_ja11_control("microphone", value, cx);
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
            .child(self.sim_info_block(mic_title, Some(mic_desc)))
            .child(mic_switch);
        let uac_title = self.t("device:ja11Controls.usbAudioMode");
        let uac_desc = self.t("device:ja11Controls.mayBrieflyDisconnect");
        let uac_row = self.render_segmented_device_row(
            "sim-ja11-uac",
            uac_title,
            uac_desc,
            vec![
                ("0", SharedString::from("UAC 1.0")),
                ("1", SharedString::from("UAC 2.0")),
            ],
            if state.uac == 1 { "1" } else { "0" },
            cx,
            |this, value, _window, cx| {
                this.set_sim_ja11_control("uac", if value == "1" { 1 } else { 0 }, cx);
            },
        );
        let volume_title = self.t("device:ja11Controls.outputVolume");
        let volume_desc = self.t("device:ja11Controls.deviceOutputLevel");
        let volume_value = SharedString::from(format!("{} / 60", state.volume));
        let volume_row = self.sim_slider_row(
            volume_title,
            Some(volume_desc),
            volume_value,
            &self.ja11_volume_slider,
            false,
        );
        v_flex()
            .w_full()
            .flex_col()
            .gap(px(12.))
            .child(self.sim_note_refresh_row(note, cx))
            .child(Self::sim_card(vec![
                mic_row.into_any_element(),
                uac_row.into_any_element(),
                volume_row.into_any_element(),
            ]))
            .into_any_element()
    }

    pub(super) fn render_sim_melody_controls(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(device) = self.selected_sim_device() else {
            return div().into_any_element();
        };
        if device.controls != Some(glacier_core::device::Controls::Melody) {
            return div().into_any_element();
        }
        let note = self.t("device:melodyControls.simulationDescription");
        let title = self.t("device:melodyControls.eqPreset");
        let desc = self.t("device:melodyControls.presetDescription");
        let row = self.sim_select_row(title, Some(desc), &self.melody_preset_select, 240.0, false);
        let mut content = v_flex()
            .w_full()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .px(px(4.))
                    .text_size(px(TYPE_SMALL))
                    .line_height(relative(1.5))
                    .text_color(design::muted())
                    .child(note),
            )
            .child(Self::sim_card(vec![row.into_any_element()]));
        if let Some(slot) = device.user_eq_slots.first().copied() {
            let label = self.tr_args(
                "device:melodyControls.resetSlot",
                &[("slot", &(slot.saturating_sub(159)).to_string())],
            );
            content = content.child(
                Button::new("sim-melody-reset")
                    .secondary()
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

    pub(super) fn render_sim_cayin_controls(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(device) = self.selected_sim_device() else {
            return div().into_any_element();
        };
        if device.controls != Some(glacier_core::device::Controls::Cayin) {
            return div().into_any_element();
        }
        let state = device.cayin.clone();
        let note = self.t("device:cayinControls.changesApplyImmediately");
        let eq_mode = self.sim_select_row(
            self.t("device:cayinControls.eqMode"),
            Some(self.t("device:cayinControls.eqModeDescription")),
            &self.cayin_eq_mode_select,
            240.0,
            true,
        );
        let volume = self.sim_slider_row(
            self.t("device:cayinControls.volume"),
            None,
            SharedString::from(state.volume.to_string()),
            &self.cayin_volume_slider,
            true,
        );
        let work_mode = self.render_segmented_device_row(
            "sim-cayin-work",
            self.t("device:cayinControls.workMode"),
            self.t("device:cayinControls.workModeDescription"),
            vec![
                ("0", self.t("device:cayinControls.std")),
                ("1", self.t("device:cayinControls.hyp")),
            ],
            if state.work_mode == 1 { "1" } else { "0" },
            cx,
            |this, value, _window, cx| {
                this.set_sim_cayin_control("work_mode", i32::from(value == "1"), cx);
            },
        );
        let output_mode = self.render_segmented_device_row(
            "sim-cayin-output",
            self.t("device:cayinControls.outputMode"),
            self.t("device:cayinControls.outputModeDescription"),
            vec![
                ("0", self.t("device:cayinControls.po")),
                ("1", self.t("device:cayinControls.lo")),
            ],
            if state.output_mode == 1 { "1" } else { "0" },
            cx,
            |this, value, _window, cx| {
                this.set_sim_cayin_control("output_mode", i32::from(value == "1"), cx);
            },
        );
        let gain = self.render_segmented_device_row(
            "sim-cayin-gain",
            self.t("device:cayinControls.gain"),
            self.t("device:deviceView.gainDescription"),
            vec![
                ("0", self.t("device:cayinControls.gainLow")),
                ("1", self.t("device:cayinControls.gainHigh")),
            ],
            if state.gain == 1 { "1" } else { "0" },
            cx,
            |this, value, _window, cx| {
                this.set_sim_cayin_control("gain", i32::from(value == "1"), cx);
            },
        );
        let balance_label = if state.balance == 0 {
            SharedString::from("0")
        } else if state.balance < 0 {
            self.tr_args(
                "device:cayinControls.balanceLeft",
                &[("value", &(-state.balance).to_string())],
            )
        } else {
            self.tr_args(
                "device:cayinControls.balanceRight",
                &[("value", &state.balance.to_string())],
            )
        };
        let balance = self.sim_slider_row(
            self.t("device:cayinControls.balance"),
            None,
            balance_label,
            &self.cayin_balance_slider,
            true,
        );
        let filter = self.sim_select_row(
            self.t("device:cayinControls.filter"),
            None,
            &self.cayin_filter_select,
            240.0,
            true,
        );
        let brightness = self.sim_slider_row(
            self.t("device:cayinControls.brightness"),
            None,
            SharedString::from(state.brightness.to_string()),
            &self.cayin_brightness_slider,
            true,
        );
        let auto_off = self.sim_select_row(
            self.t("device:cayinControls.autoOff"),
            None,
            &self.cayin_auto_off_select,
            240.0,
            true,
        );
        let theme = self.render_segmented_device_row(
            "sim-cayin-theme",
            self.t("device:cayinControls.theme"),
            SharedString::default(),
            vec![
                ("0", self.t("device:cayinControls.theme1")),
                ("2", self.t("device:cayinControls.theme2")),
            ],
            if state.theme == 2 { "2" } else { "0" },
            cx,
            |this, value, _window, cx| {
                this.set_sim_cayin_control("theme", if value == "2" { 2 } else { 0 }, cx);
            },
        );
        let uac = self.render_segmented_device_row(
            "sim-cayin-uac",
            self.t("device:cayinControls.usbAudioMode"),
            self.t("device:cayinControls.usbAudioModeDescription"),
            vec![
                ("0", self.t("device:cayinControls.uac1")),
                ("1", self.t("device:cayinControls.uac2")),
            ],
            if state.uac == 1 { "1" } else { "0" },
            cx,
            |this, value, _window, cx| {
                this.set_sim_cayin_control("uac", i32::from(value == "1"), cx);
            },
        );
        v_flex()
            .w_full()
            .flex_col()
            .gap(px(12.))
            .child(self.sim_note_refresh_row(note, cx))
            .child(Self::sim_card(vec![
                eq_mode.into_any_element(),
                volume.into_any_element(),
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
}
