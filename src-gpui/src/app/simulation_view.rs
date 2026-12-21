// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Simulated DAC connection, controls and chooser UI.

use super::*;
use glacier_app::sim::{SimDevice, normalize_to_caps};
use glacier_core::device::capabilities::{DESKTOP_DAC_CAPS, DeviceCapabilities};
use glacier_core::eq::graph::{format_db, q_to_slider_range, slider_to_q_range};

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

enum RealConnectFailure {
    Probe(String),
    Read(String),
}

struct RealConnectData {
    raw: Option<(PEQData, Vec<String>)>,
    utility: Result<crate::hardware::UtilitySnapshot, String>,
    firmware: Option<String>,
    firmware_error: bool,
}

struct ResetEqOutcome {
    restarts: bool,
    read: Option<(PEQData, Vec<String>)>,
}

struct FactoryResetOutcome {
    utility: Option<crate::hardware::UtilitySnapshot>,
    read: Result<(PEQData, Vec<String>), String>,
}

/// Hand clean file-backed pages back to the OS while the app is idle
/// (Zedless-style reclaim): read-only mappings (executable, driver libs)
/// leave RSS but stay in page cache and re-fault instantly on use.
fn reclaim_idle_pages() {
    // Return free heap top pages first; the sweep below then pages out
    // clean file-backed mappings.
    #[cfg(unix)]
    unsafe {
        libc::malloc_trim(0);
    }
    #[cfg(target_os = "linux")]
    {
        let Ok(maps) = std::fs::read_to_string("/proc/self/maps") else {
            return;
        };
        for line in maps.lines() {
            let mut parts = line.split_whitespace();
            let Some(range) = parts.next() else { continue };
            let Some(perms) = parts.next() else { continue };
            if perms.starts_with('w') {
                continue;
            }
            // File-backed mappings only: a pathname column must exist.
            if parts.nth(3).is_none() {
                continue;
            }
            let Some((start, end)) = range.split_once('-') else {
                continue;
            };
            let (Ok(start), Ok(end)) = (
                usize::from_str_radix(start, 16),
                usize::from_str_radix(end, 16),
            ) else {
                continue;
            };
            if end > start {
                // SAFETY: address range came from our own /proc/self/maps.
                unsafe {
                    libc::madvise(
                        start as *mut std::ffi::c_void,
                        end - start,
                        libc::MADV_PAGEOUT,
                    );
                }
            }
        }
    }
}

impl GlacierShell {
    pub(super) fn connection_link(&self) -> Option<glacier_app::connection::Link<'_>> {
        glacier_app::connection::resolve_link(
            self.device_panel.selected_device.as_deref(),
            &self.device_panel.sim_devices,
            &self.device_panel.real_devices,
        )
    }

    pub(super) fn selected_sim_device(&self) -> Option<&SimDevice> {
        self.connection_link().map(|link| link.device())
    }

    pub(super) fn selected_sim_device_index(&self) -> Option<usize> {
        let path = self.device_panel.selected_device.as_deref()?;
        self.device_panel
            .sim_devices
            .iter()
            .position(|device| device.path == path)
    }

    pub(super) fn selected_real_device_index(&self) -> Option<usize> {
        let path = self.device_panel.selected_device.as_deref()?;
        self.device_panel
            .real_devices
            .iter()
            .position(|device| device.path == path)
    }

    pub(super) fn selected_real_identity(&self) -> Option<crate::hardware::DeviceIdentity> {
        let index = self.selected_real_device_index()?;
        self.device_panel
            .real_devices
            .get(index)
            .map(crate::hardware::DeviceIdentity::from)
    }

    pub(super) fn is_current_real(
        &self,
        identity: &crate::hardware::DeviceIdentity,
        generation: u64,
    ) -> bool {
        self.connection.connected
            && self.connection.generation == generation
            && self.selected_real_identity().as_ref() == Some(identity)
    }

    fn sim_device_index(&self, path: &str) -> Option<usize> {
        self.device_panel
            .sim_devices
            .iter()
            .position(|device| device.path == path)
    }

    pub(super) fn device_record_by_path(&self, path: &str) -> Option<&SimDevice> {
        self.device_panel
            .real_devices
            .iter()
            .find(|device| device.path == path)
            .or_else(|| {
                self.device_panel
                    .sim_devices
                    .iter()
                    .find(|device| device.path == path)
            })
    }

    pub(super) fn is_simulated_selected(&self) -> bool {
        self.device_panel
            .selected_device
            .as_deref()
            .is_some_and(SimDevice::is_dev_dummy_path)
    }

    pub(super) fn sim_hardware_eq(&self) -> bool {
        self.selected_sim_device()
            .is_none_or(|device| device.hardware_eq)
    }

    fn ensure_device_in_list(&mut self, path: &str) {
        if !self
            .device_panel
            .device_paths
            .iter()
            .any(|item| item == path)
        {
            self.device_panel.device_paths.push(path.to_string());
        }
    }

    pub(super) fn connection_status(&self, muted: Hsla) -> (Hsla, SharedString) {
        if self.connection.reconnecting.is_some() {
            return (
                design::yellow(),
                self.t("device:useDevicePolling.reconnecting"),
            );
        }
        if self.connection.connected {
            if self.is_simulated_selected() {
                (design::yellow(), self.t("shell:header.simulation"))
            } else if !self.sim_hardware_eq() {
                (muted, self.t("shell:header.noHardwareExport"))
            } else {
                let matches = self
                    .device_panel
                    .last_pushed_peq
                    .as_ref()
                    .is_some_and(|pushed| self.normalize_active_peq(pushed) == self.document.peq);
                if matches {
                    (design::green(), self.t("shell:header.matches"))
                } else if self.device_panel.last_pushed_peq.is_some() {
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
        if self.connection.connected
            && let Some(device) = self.selected_sim_device()
        {
            device.capabilities.clone()
        } else {
            DESKTOP_DAC_CAPS.clone()
        }
    }

    pub(super) fn active_response_model(&self) -> EqResponseModel {
        if self.connection.connected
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

    pub(super) fn retarget_editor_to_active_caps(&mut self, cx: &mut Context<Self>) -> bool {
        let caps = self.active_caps();
        let constrained = normalize_to_caps(self.document.peq.clone(), &caps);
        let clean = normalize_to_caps(self.document.clean_peq.clone(), &caps);
        let changed = constrained != self.document.peq;
        if changed {
            self.push_undo_snapshot();
            self.document.peq = constrained;
            self.clear_edit_gestures();
        }
        self.document.clean_peq = clean;
        self.document.active_band = self
            .document
            .active_band
            .min(self.document.peq.filters.len().saturating_sub(1));
        if changed {
            self.recompute(cx);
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
            .document
            .peq
            .filters
            .get(self.document.active_band)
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
        let peq_gain = self.document.peq.global_gain;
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
        self.editor_inputs.filter_select.update(cx, |select, cx| {
            select.set_items(type_options, window, cx);
            select.set_selected_value(&type_label, window, cx);
        });
        self.editor_inputs.freq_slider = freq_slider.clone();
        self.editor_inputs.gain_slider = gain_slider.clone();
        self.editor_inputs.q_slider = q_slider.clone();
        self.editor_inputs.preamp_slider = preamp_slider.clone();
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
            self.device_panel
                .sim_devices
                .iter()
                .skip(1)
                .map(|device| SharedString::from(device.profile_name.clone())),
        );
        let selected_index = self.selected_sim_device_index().unwrap_or(0);
        let preview_label = if selected_index == 0 {
            self.t("device:devProtocolPreview.walkplayDefaultDummyDac")
        } else {
            self.device_panel
                .sim_devices
                .get(selected_index)
                .map(|device| SharedString::from(device.profile_name.clone()))
                .unwrap_or_default()
        };
        self.device_panel.preview_select.update(cx, |select, cx| {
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
        self.device_panel
            .utility_filter_select
            .update(cx, |select, cx| {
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
        self.device_panel.balance_slider.update(cx, |slider, cx| {
            slider.set_value(balance, window, cx);
        });
        self.device_panel.mic_slider.update(cx, |slider, cx| {
            slider.set_value(mic, window, cx);
        });
        self.sync_dawn_ui(window, cx);
        self.sync_ja11_ui(window, cx);
        self.sync_cayin_ui(window, cx);
        self.sync_melody_ui(window, cx);
    }

    pub(super) fn rebuild_sim_selects(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_sim_controls(window, cx);
    }

    pub(super) fn open_device_chooser(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.device_panel.chooser_open {
            return;
        }
        self.device_panel.chooser_open = true;
        self.device_panel.choice = self.device_panel.selected_device.clone();
        let title = self.t("shell:actions.connect");
        let weak = cx.entity().downgrade();
        let weak_for_close = weak.clone();
        {
            let app = cx.borrow_mut();
            window.open_dialog(app, move |dialog, _, cx| {
                let body = weak
                    .update(cx, |this, cx| this.render_device_chooser_body(cx))
                    .unwrap_or_else(|_| div().into_any_element());
                let weak_close = weak_for_close.clone();
                dialog
                    .title(title.clone())
                    .centered()
                    .w(px(480.))
                    .child(body)
                    .on_close(move |_, _, cx| {
                        let _ = weak_close.update(cx, |this, cx| {
                            this.close_device_chooser(cx);
                        });
                    })
            });
        }
        cx.notify();
    }

    pub(super) fn cancel_device_chooser(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.device_panel.chooser_open {
            window.close_dialog(cx.borrow_mut());
            self.close_device_chooser(cx);
        }
    }

    fn close_device_chooser(&mut self, cx: &mut Context<Self>) {
        self.device_panel.chooser_open = false;
        self.device_panel.choice = None;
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
            |this, result, window, cx| match result {
                Ok(scanned) => this.apply_scan_result(scanned, false, window, cx),
                Err(error) => {
                    crate::diagnostics::record(
                        crate::diagnostics::Level::Error,
                        "device",
                        format!("Initial device scan failed: {error}"),
                    );
                }
            },
        );
    }

    pub(super) fn scan_sim_devices(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Browsers only show the WebHID chooser during the click itself.
        #[cfg(target_family = "wasm")]
        crate::hardware::request_web_hid_devices();
        self.run_background_task(
            window,
            cx,
            crate::hardware::scan_devices,
            |this, result, window, cx| match result {
                Ok(scanned) => this.apply_scan_result(scanned, true, window, cx),
                Err(error) => {
                    let message =
                        this.tr_args("device:scanDevices.scanFailed", &[("error", &error)]);
                    this.show_toast(message, ToastKind::Error, cx);
                }
            },
        );
    }

    /// Tolerance-aware match of a pulled EQ against saved profiles (shared
    /// core matcher; exact equality missed DAC quantization differences).
    fn matching_pulled_profile_name(&self, peq: &PEQData) -> Option<String> {
        let caps = self.active_caps();
        let protocol = self
            .selected_real_identity()
            .and_then(|identity| {
                glacier_core::device::get_supported_device_with_name(
                    identity.vendor_id,
                    identity.product_id,
                    Some(&identity.profile_name),
                )
            })
            .map(|profile| profile.protocol)
            .unwrap_or(&glacier_core::device::protocol::UNKNOWN);
        glacier_core::profile_match::matching_profile_name(
            peq,
            self.profiles_panel
                .profiles
                .iter()
                .filter(|profile| profile.modified.is_some())
                .map(|profile| glacier_core::profile_match::ProfileCandidate {
                    name: &profile.name,
                    data: &profile.data,
                }),
            &caps,
            protocol,
        )
    }

    pub(super) fn start_idle_reclaim(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(1_000))
                    .await;
                let Ok(should_reclaim) = this.read_with(cx, |this, _| {
                    !this.idle_reclaimed && this.last_activity.elapsed() >= Duration::from_secs(5)
                }) else {
                    break;
                };
                if should_reclaim {
                    let _ = this.update(cx, |this, _cx| {
                        if !this.idle_reclaimed
                            && this.last_activity.elapsed() >= Duration::from_secs(5)
                        {
                            this.idle_reclaimed = true;
                            reclaim_idle_pages();
                        }
                    });
                }
            }
        })
        .detach();
    }

    pub(super) fn start_device_poll(&mut self, cx: &mut Context<Self>) {
        let handle = self.window_handle;
        cx.spawn(async move |this, cx| {
            let mut last_scan_mtime: Option<std::time::SystemTime> = None;
            loop {
                // Adaptive cadence: fast only while a restart reconnect is
                // pending; while connected elsewhere a cheap path-existence
                // check replaces the full HID enumeration; disconnected
                // idle scans back off to 4s (explicit Connect scans anyway).
                let Ok((reconnecting, identity, tab)) = this.read_with(cx, |this, _| {
                    (
                        this.connection.reconnecting.is_some(),
                        this.selected_real_identity(),
                        this.active_tab,
                    )
                }) else {
                    break;
                };
                if !reconnecting
                    && tab != ActiveTab::Device
                    && let Some(identity) = &identity
                    && std::path::Path::new(&identity.path).exists()
                {
                    cx.background_executor()
                        .timer(Duration::from_millis(3000))
                        .await;
                    continue;
                }
                if !reconnecting && identity.is_none() {
                    // Disconnected idle: skip the full HID enumeration
                    // unless the hidraw device directory changed (device
                    // plugged/unplugged). One stat per wakeup instead of
                    // dozens of syscalls. Platforms without hidraw always
                    // fall through to scanning.
                    let mtime = std::fs::metadata("/sys/class/hidraw")
                        .and_then(|meta| meta.modified())
                        .ok();
                    if mtime.is_some() && mtime == last_scan_mtime {
                        cx.background_executor()
                            .timer(Duration::from_millis(4000))
                            .await;
                        continue;
                    }
                    last_scan_mtime = mtime;
                }
                let interval_ms = if reconnecting {
                    750
                } else if identity.is_some() {
                    3000
                } else {
                    4000
                };
                cx.background_executor()
                    .timer(Duration::from_millis(interval_ms))
                    .await;
                let scan = cx
                    .background_executor()
                    .spawn(async move { crate::hardware::scan_devices() })
                    .await;
                let alive = cx.update(|app| {
                    let mut alive = true;
                    let updated = app.update_window(handle, |_, window, cx| {
                        if this
                            .update(cx, |this, cx| {
                                this.on_device_poll_result(scan, window, cx);
                            })
                            .is_err()
                        {
                            alive = false;
                        }
                    });
                    if updated.is_err() {
                        alive = false;
                    }
                    alive
                });
                if !alive {
                    break;
                }
            }
        })
        .detach();
    }

    fn on_device_poll_result(
        &mut self,
        scanned: Result<Vec<SimDevice>, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(target) = self.connection.reconnecting.clone() {
            if Instant::now() >= target.deadline {
                self.connection.reconnecting = None;
                let message = self.t("device:useDevicePolling.chooseAMatchingDacToReconnect");
                self.show_toast(message, ToastKind::Error, cx);
                cx.notify();
                return;
            }
            let Ok(scanned) = scanned else {
                return;
            };
            let candidate =
                glacier_app::connection::reconnect_candidate(&scanned, &target.identity);
            if candidate == glacier_app::connection::ReconnectCandidate::Ambiguous {
                self.connection.reconnecting = None;
                let message = self.t("device:useDevicePolling.chooseAMatchingDacToReconnect");
                self.show_toast(message, ToastKind::Error, cx);
                cx.notify();
                return;
            }
            let chosen = if candidate == glacier_app::connection::ReconnectCandidate::Missing {
                None
            } else {
                scanned
                    .iter()
                    .find(|device| device.path == target.identity.path)
                    .or_else(|| {
                        scanned.iter().find(|device| {
                            device.vendor_id == target.identity.vendor_id
                                && device.product_id == target.identity.product_id
                                && device.profile_name == target.identity.profile_name
                        })
                    })
                    .cloned()
            };
            if let Some(device) = chosen {
                if self.hardware_busy {
                    return;
                }
                let path = device.path;
                self.apply_scan_result(scanned, false, window, cx);
                self.device_panel.selected_device = Some(path.clone());
                self.connect_real(&path, window, cx);
            }
            return;
        }
        let Ok(scanned) = scanned else {
            return;
        };
        if self.hardware_busy || self.device_panel.chooser_open {
            return;
        }
        let same_devices = scanned.len() == self.device_panel.real_devices.len()
            && scanned
                .iter()
                .zip(self.device_panel.real_devices.iter())
                .all(|(fresh, current)| {
                    fresh.path == current.path
                        && fresh.vendor_id == current.vendor_id
                        && fresh.product_id == current.product_id
                        && fresh.profile_name == current.profile_name
                        && fresh.product_string == current.product_string
                });
        if !same_devices {
            self.apply_scan_result(scanned, false, window, cx);
        }
    }

    pub(super) fn expect_restart(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(identity) = self.selected_real_identity() else {
            self.disconnect_session(true, window, cx);
            return;
        };
        let deadline = Instant::now() + Duration::from_secs(15);
        let expected_revision = self.document.revision;
        self.disconnect_session(false, window, cx);
        self.connection.reconnecting = Some(ReconnectTarget {
            identity,
            deadline,
            expected_revision,
        });
        cx.notify();
    }

    fn apply_scan_result(
        &mut self,
        scanned: Vec<SimDevice>,
        announce: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let count = scanned.len() + usize::from(cfg!(debug_assertions));
        let old_real = std::mem::take(&mut self.device_panel.real_devices);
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
                if self.connection.connected
                    && self.device_panel.selected_device.as_deref() == Some(device.path.as_str())
                {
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
        self.device_panel.real_devices = next;
        let mut paths: Vec<String> = self
            .device_panel
            .real_devices
            .iter()
            .map(|device| device.path.clone())
            .collect();
        if cfg!(debug_assertions)
            && let Some(dummy) = self.device_panel.sim_devices.first()
            && !paths.contains(&dummy.path)
        {
            paths.push(dummy.path.clone());
        }
        if let Some(selected) = self.device_panel.selected_device.clone()
            && selected.starts_with("glacier-dev://")
            && self
                .device_panel
                .sim_devices
                .iter()
                .any(|device| device.path == selected)
            && !paths.contains(&selected)
        {
            paths.push(selected);
        }
        self.device_panel.device_paths = paths;
        if identity_changed {
            if self.connection.connected {
                self.disconnect_simulated(window, cx);
            }
            if let Some(selected) = self.device_panel.selected_device.clone()
                && !self.device_panel.device_paths.contains(&selected)
            {
                self.device_panel.selected_device = self.device_panel.device_paths.first().cloned();
            }
        }
        if self.device_panel.selected_device.is_none()
            || !self
                .device_panel
                .device_paths
                .contains(self.device_panel.selected_device.as_ref().unwrap())
        {
            if self.connection.connected {
                self.disconnect_simulated(window, cx);
            }
            self.device_panel.selected_device = self.device_panel.device_paths.first().cloned();
        } else if !self.connection.connected
            && self.device_panel.selected_device.as_deref()
                == Some(glacier_app::sim::DEV_DUMMY_DEVICE_PATH)
            && cfg!(debug_assertions)
            && let Some(first_real) = self.device_panel.real_devices.first()
        {
            self.device_panel.selected_device = Some(first_real.path.clone());
        }
        match &self.device_panel.choice {
            Some(choice) if self.device_panel.device_paths.contains(choice) => {}
            _ => self.device_panel.choice = self.device_panel.device_paths.first().cloned(),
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
        let Some(device) = self.device_panel.sim_devices.get(index).cloned() else {
            return;
        };
        if self.connection.reconnecting.is_some() {
            self.connection.reconnecting = None;
            self.connection.generation = self.connection.generation.wrapping_add(1);
        }
        let path = device.path.clone();
        if self.connection.connected
            && self.device_panel.selected_device.as_deref() != Some(path.as_str())
        {
            self.request_connect_preview(&path, window, cx);
            return;
        }
        self.ensure_device_in_list(&path);
        self.device_panel.selected_device = Some(path);
        if self.connection.connected
            && let Some(index) = self.selected_sim_device_index()
            && let Some(device) = self.device_panel.sim_devices.get_mut(index)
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
            && (!self.connection.connected
                || self
                    .selected_sim_device()
                    .is_none_or(|current| current.read_eq() != self.document.peq));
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
        if self.connection.connected || self.draft_pending() {
            return;
        }
        let Some(path) = self
            .device_panel
            .selected_device
            .clone()
            .filter(|path| SimDevice::is_dev_dummy_path(path))
            .or_else(|| {
                self.device_panel
                    .sim_devices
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
            .device_panel
            .real_devices
            .iter()
            .position(|device| device.path == path)
        else {
            return;
        };
        let hardware_eq = self.device_panel.real_devices[index].hardware_eq;
        let identity =
            crate::hardware::DeviceIdentity::from(&self.device_panel.real_devices[index]);
        if self.connection.reconnecting.as_ref().is_some_and(|target| {
            !glacier_app::connection::same_physical_identity(&target.identity, &identity)
        }) {
            self.connection.reconnecting = None;
        }
        let auto_pull = self.settings.auto_pull_on_connect;
        let expected_revision = self
            .connection
            .reconnecting
            .as_ref()
            .filter(|target| {
                glacier_app::connection::same_physical_identity(&target.identity, &identity)
            })
            .map_or(self.document.revision, |target| target.expected_revision);
        let identity_for_done = identity.clone();
        let op_progress = self.begin_op_progress(cx);
        let op_progress_done = op_progress.clone();
        self.run_hardware_task(
            window,
            cx,
            move || async move {
                crate::hardware::probe(&identity)
                    .await
                    .map_err(RealConnectFailure::Probe)?;
                let raw = if hardware_eq && auto_pull {
                    Some(
                        crate::hardware::read_eq(&identity, Some(op_progress.clone()))
                            .await
                            .map_err(RealConnectFailure::Read)?,
                    )
                } else {
                    None
                };
                let utility = crate::hardware::utility_status(&identity).await;
                let (firmware, firmware_error) =
                    match crate::hardware::firmware_version(&identity).await {
                        Ok(version) => (version, false),
                        Err(_) => (None, true),
                    };
                Ok(RealConnectData {
                    raw,
                    utility,
                    firmware,
                    firmware_error,
                })
            },
            move |this, result, window, cx| {
                this.end_op_progress(&op_progress_done, cx);
                this.finish_real_connect(&identity_for_done, expected_revision, result, window, cx);
            },
        );
    }

    fn finish_real_connect(
        &mut self,
        identity: &crate::hardware::DeviceIdentity,
        expected_revision: u64,
        result: Result<RealConnectData, RealConnectFailure>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = identity.path.as_str();
        let waiting_for_restart = self.connection.reconnecting.as_ref().is_some_and(|target| {
            glacier_app::connection::same_physical_identity(&target.identity, identity)
        });
        let data = match result {
            Ok(data) => data,
            Err(RealConnectFailure::Probe(error)) => {
                if waiting_for_restart {
                    crate::diagnostics::record(
                        crate::diagnostics::Level::Warn,
                        "device",
                        format!("Reconnect attempt failed: {error}"),
                    );
                } else {
                    self.handle_hardware_failure_for(
                        Some(identity),
                        "device:useDeviceSession.couldNotConnect",
                        "device:useDeviceSession.couldNotConnectDisconnected",
                        format!("Failed to open DAC {path}: {error}"),
                        window,
                        cx,
                    );
                }
                return;
            }
            Err(RealConnectFailure::Read(error)) => {
                if waiting_for_restart {
                    crate::diagnostics::record(
                        crate::diagnostics::Level::Warn,
                        "device",
                        format!("Reconnect read failed: {error}"),
                    );
                } else {
                    self.handle_hardware_failure_for(
                        Some(identity),
                        "device:pullEq.readFailed",
                        "device:pullEq.readDisconnected",
                        format!("Failed to read EQ from DAC {path}: {error}"),
                        window,
                        cx,
                    );
                }
                return;
            }
        };
        let Some(index) = self
            .device_panel
            .real_devices
            .iter()
            .position(|device| device.path == path)
        else {
            return;
        };
        let (name, caps) = {
            let record = &self.device_panel.real_devices[index];
            (record.profile_name.clone(), record.capabilities.clone())
        };
        let mut utility_warning = None;
        match data.utility {
            Ok(utility) => {
                Self::apply_utility_from_ref(&mut self.device_panel.real_devices, index, &utility)
            }
            Err(error) => {
                crate::diagnostics::record(
                    crate::diagnostics::Level::Error,
                    "device",
                    format!("Failed to read controls from DAC {path}: {error}"),
                );
                self.device_panel.real_devices[index].utility.supported = false;
                utility_warning = Some(());
            }
        }
        self.ensure_device_in_list(path);
        self.device_panel.selected_device = Some(path.to_string());
        self.connection.connected = true;
        self.connection.generation = self.connection.generation.wrapping_add(1);
        self.connection.reconnecting = None;
        self.stop_live_apply();
        self.device_panel.last_pushed_peq = None;
        self.device_panel.firmware_version = data.firmware;
        if data.firmware_error {
            // TS reports a failed firmware query; silence looked like "no firmware".
            let message = self.t("device:deviceView.firmwareReadFailed");
            self.show_toast(message, ToastKind::Error, cx);
        }
        let chooser_was_open = self.device_panel.chooser_open;
        self.device_panel.chooser_open = false;
        self.device_panel.choice = None;
        if chooser_was_open {
            window.close_dialog(cx.borrow_mut());
        }
        self.initialize_controls_for_connection(true, window, cx);
        self.apply_tuning_caps(window, cx);
        let warnings = if let Some((raw, warnings)) = data.raw {
            let normalized = normalize_to_caps(raw, &caps);
            self.device_panel.last_pushed_peq = Some(normalized.clone());
            if self.debug_auto_discard || self.document.revision == expected_revision {
                self.push_undo_snapshot();
                self.document.peq = normalized.clone();
                let key = normalized.clone();
                let matched = self
                    .matching_pulled_profile_name(&key)
                    .unwrap_or_else(|| PULLED_PROFILE_NAME.to_string());
                self.profiles_panel.selected_preset = matched;
                self.document.clean_peq = normalized;
                self.document.active_band = self
                    .document
                    .peq
                    .filters
                    .iter()
                    .position(|filter| filter.enabled)
                    .unwrap_or(0);
                self.profiles_panel.save_as_open = false;
                self.clear_profile_inputs(window, cx);
                self.clear_edit_gestures();
            }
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
        self.recompute(cx);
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
        self.device_panel.selected_device = Some(path.to_string());
        let Some(device) = self.device_panel.sim_devices.get_mut(index) else {
            return;
        };
        device.reconnect();
        let hardware_eq = device.hardware_eq;
        let (name, caps, raw_peq) = (
            device.profile_name.clone(),
            device.capabilities.clone(),
            device.read_eq(),
        );
        self.connection.connected = true;
        self.connection.generation = self.connection.generation.wrapping_add(1);
        self.connection.reconnecting = None;
        self.stop_live_apply();
        self.device_panel.last_pushed_peq = None;
        self.device_panel.firmware_version = Some("DEV".to_string());
        let chooser_was_open = self.device_panel.chooser_open;
        self.device_panel.chooser_open = false;
        self.device_panel.choice = None;
        if chooser_was_open {
            window.close_dialog(cx.borrow_mut());
        }
        self.initialize_controls_for_connection(false, window, cx);
        if hardware_eq && !self.draft_pending() {
            let normalized = normalize_to_caps(raw_peq, &caps);
            self.push_undo_snapshot();
            self.document.peq = normalized.clone();
            let key = normalized.clone();
            let matched = self
                .matching_pulled_profile_name(&key)
                .unwrap_or_else(|| PULLED_PROFILE_NAME.to_string());
            self.profiles_panel.selected_preset = matched;
            self.document.clean_peq = normalized.clone();
            self.device_panel.last_pushed_peq = Some(normalized);
            self.document.active_band = self
                .document
                .peq
                .filters
                .iter()
                .position(|filter| filter.enabled)
                .unwrap_or(0);
            self.profiles_panel.save_as_open = false;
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
        self.recompute(cx);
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

    pub(super) fn handle_hardware_failure(
        &mut self,
        message_key: &str,
        disconnected_key: &str,
        error: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let current = self.selected_real_identity();
        self.handle_hardware_failure_for(
            current.as_ref(),
            message_key,
            disconnected_key,
            error,
            window,
            cx,
        )
    }

    pub(super) fn handle_hardware_failure_for(
        &mut self,
        failed_identity: Option<&crate::hardware::DeviceIdentity>,
        message_key: &str,
        disconnected_key: &str,
        error: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let lower = error.to_lowercase();
        let permission = lower.contains("permission denied") || lower.contains("os error 13");
        let same_session = failed_identity
            .is_none_or(|identity| self.selected_real_identity().as_ref() == Some(identity));
        if self.connection.connected
            && same_session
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
        self.disconnect_session(true, window, cx);
    }

    fn disconnect_session(&mut self, announce: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.connection.connected {
            return;
        }
        self.connection.connected = false;
        self.connection.generation = self.connection.generation.wrapping_add(1);
        self.connection.reconnecting = None;
        let had_confirm = self.confirm_dialog.is_some();
        if self
            .confirm_dialog
            .as_ref()
            .is_some_and(|state| Self::confirm_needs_device(&state.action))
        {
            self.confirm_dialog = None;
            self.confirm_binding = None;
            self.confirm_dialog_shown = false;
        }
        let had_chooser = self.melody_ui.chooser.is_some();
        self.melody_ui.chooser = None;
        if had_confirm {
            window.close_dialog(cx.borrow_mut());
        }
        if had_chooser {
            window.close_dialog(cx.borrow_mut());
        }
        if self.compare_held.take().is_some() {
            self.hardware_busy = false;
        }
        self.compare_starting = false;
        self.compare_pending_end = false;
        self.stop_live_apply();
        self.reset_controls_ui();
        self.device_panel.last_pushed_peq = None;
        self.device_panel.firmware_version = None;
        self.device_panel.section = DeviceSection::Overview;
        if !self.draft_pending() {
            self.retarget_editor_to_active_caps(cx);
        }
        self.apply_tuning_caps(window, cx);
        self.rebuild_editor_sliders(window, cx);
        self.sync_controls_to_active(window, cx);
        self.sync_preamp_controls(window, cx);
        self.recompute(cx);
        self.sync_sim_controls(window, cx);
        if announce {
            let message = if self.is_simulated_selected() {
                self.t("device:useDeviceSession.disconnected")
            } else {
                self.t("device:useDeviceSession.disconnectedFromDevice")
            };
            self.show_toast(message, ToastKind::Success, cx);
        }
        cx.notify();
    }

    pub(super) fn request_sim_pull_from_header(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.connection.connected || !self.sim_hardware_eq() {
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
        if !self.connection.connected {
            return;
        }
        if self.hardware_busy {
            return;
        }
        self.pause_live_apply_for_operation();
        let Some(device) = self.selected_sim_device().cloned() else {
            return;
        };
        let expected_revision = self.document.revision;
        let real = self.selected_real_device_index().is_some();
        if real {
            let identity = crate::hardware::DeviceIdentity::from(&device);
            let identity_done = identity.clone();
            let generation = self.connection.generation;
            let op_progress = self.begin_op_progress(cx);
            let op_progress_done = op_progress.clone();
            self.run_hardware_task(
                window,
                cx,
                move || async move {
                    crate::hardware::read_eq(&identity, Some(op_progress.clone())).await
                },
                move |this, result, window, cx| {
                    this.end_op_progress(&op_progress_done, cx);
                    if !this.is_current_real(&identity_done, generation) {
                        return;
                    }
                    match result {
                        Ok((raw, warnings)) => {
                            this.finish_pull(raw, warnings, true, expected_revision, window, cx);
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
        self.finish_pull(raw, Vec::new(), false, expected_revision, window, cx);
    }

    fn finish_pull(
        &mut self,
        raw: PEQData,
        warnings: Vec<String>,
        real: bool,
        expected_revision: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let caps = self.active_caps();
        let normalized = normalize_to_caps(raw, &caps);
        if self.document.revision != expected_revision {
            self.device_panel.last_pushed_peq = Some(normalized);
            self.live_apply.diverged = false;
            self.schedule_live_apply(cx);
            cx.notify();
            return;
        }
        let matched = self
            .matching_pulled_profile_name(&normalized)
            .unwrap_or_else(|| PULLED_PROFILE_NAME.to_string());
        self.push_undo_snapshot();
        self.document.peq = normalized.clone();
        self.document.clean_peq = normalized.clone();
        self.device_panel.last_pushed_peq = Some(normalized);
        self.live_apply.diverged = false;
        self.profiles_panel.selected_preset = matched;
        self.document.active_band = self
            .document
            .peq
            .filters
            .iter()
            .position(|filter| filter.enabled)
            .unwrap_or(0);
        self.profiles_panel.save_as_open = false;
        self.clear_profile_inputs(window, cx);
        self.drag = None;
        self.input_edit = None;
        self.slider_gesture = None;
        self.sync_controls_to_active(window, cx);
        self.sync_preamp_controls(window, cx);
        self.recompute(cx);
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

    pub(super) fn request_sim_push(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.connection.connected
            || !self.sim_hardware_eq()
            || self.draft_pending()
            || self.hardware_busy
        {
            return;
        }
        let snapshot = self.document.peq.clone();
        let active = snapshot
            .filters
            .iter()
            .filter(|filter| filter.enabled)
            .count()
            .to_string();
        let preamp = format_db(snapshot.global_gain);
        if self.melody_banks_available() {
            let is_melody = self.is_melody_control();
            if let Some(slot) = self.melody_ui.bank {
                let number = self.slot_bank_number(slot).to_string();
                let title =
                    self.tr_args("device:pushEq.writeMelodyBankTitle", &[("bank", &number)]);
                let message = self.tr_args(
                    "device:pushEq.confirmWriteToMelodyBank",
                    &[("bank", &number), ("count", &active), ("preamp", &preamp)],
                );
                let confirm_label =
                    self.tr_args("device:pushEq.writeMelodyBankAction", &[("bank", &number)]);
                self.open_confirm(
                    ConfirmState {
                        title,
                        message,
                        confirm_label,
                        cancel_label: self.t("shell:actions.cancel"),
                        danger: true,
                        action: ConfirmAction::PushToBank {
                            slot,
                            melody: is_melody,
                        },
                    },
                    cx,
                );
            } else {
                self.open_bank_chooser(snapshot, window, cx);
            }
            return;
        }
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
        let snapshot = self.document.peq.clone();
        self.apply_push_selected(snapshot, None, false, window, cx);
    }

    pub(super) fn apply_push_to_bank(
        &mut self,
        peq: PEQData,
        slot: u8,
        melody: bool,
        mark_bank_saved: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.apply_push_selected(peq, Some((slot, melody)), mark_bank_saved, window, cx);
    }

    fn apply_push_selected(
        &mut self,
        snapshot: PEQData,
        bank: Option<(u8, bool)>,
        mark_bank_saved: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.hardware_busy || !self.connection.connected || self.draft_pending() {
            return;
        }
        self.pause_live_apply_for_operation();
        let expected_revision = self.document.revision;
        let real = self.selected_real_device_index().is_some();
        if real {
            let Some(identity) = self.selected_real_identity() else {
                return;
            };
            let identity_done = identity.clone();
            let generation = self.connection.generation;
            let skip_verification = self.settings.skip_push_verification;
            let melody_slot = bank.and_then(|(slot, melody)| melody.then_some(slot));
            let fiio_slot = bank.and_then(|(slot, melody)| (!melody).then_some(slot));
            let op_progress = self.begin_op_progress(cx);
            let op_progress_done = op_progress.clone();
            self.run_hardware_task(
                window,
                cx,
                move || async move {
                    crate::hardware::persistent_push(
                        &identity,
                        snapshot,
                        skip_verification,
                        melody_slot,
                        fiio_slot,
                        Some(op_progress.clone()),
                    )
                    .await
                },
                move |this, result, window, cx| {
                    this.end_op_progress(&op_progress_done, cx);
                    if !this.is_current_real(&identity_done, generation) {
                        return;
                    }
                    match result {
                        Ok(outcome) => this.finish_push_bank(
                            outcome.committed,
                            outcome.warnings,
                            outcome.restarts,
                            bank,
                            mark_bank_saved,
                            true,
                            expected_revision,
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
        let destination_slot = bank.map(|(slot, _)| slot);
        let committed = {
            let Some(device) = self.device_panel.sim_devices.get_mut(index) else {
                return;
            };
            match device.write_eq(&snapshot, true, destination_slot) {
                Ok(committed) => committed,
                Err(error) => {
                    let message = self.tr_args("device:pushEq.writeFailed", &[("error", &error)]);
                    self.show_toast(message, ToastKind::Error, cx);
                    return;
                }
            }
        };
        self.finish_push_bank(
            committed,
            Vec::new(),
            false,
            bank,
            mark_bank_saved,
            false,
            expected_revision,
            window,
            cx,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_push_bank(
        &mut self,
        committed: PEQData,
        warnings: Vec<String>,
        restarts: bool,
        bank: Option<(u8, bool)>,
        mark_bank_saved: bool,
        real: bool,
        expected_revision: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let normalized = self.normalize_active_peq(&committed);
        if self.document.revision == expected_revision && normalized != self.document.peq {
            self.push_undo_snapshot();
            self.document.peq = normalized.clone();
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
        if !warnings.is_empty() {
            crate::diagnostics::record(
                crate::diagnostics::Level::Info,
                "device",
                format!("DAC EQ write warnings: {}", warnings.join("; ")),
            );
        }
        self.device_panel.last_pushed_peq = Some(normalized.clone());
        self.live_apply.diverged = false;
        if let Some((slot, melody)) = bank {
            if mark_bank_saved || self.melody_ui.bank.is_some() {
                self.melody_ui.bank = Some(slot);
            }
            if melody {
                self.melody_ui.preset = Some(slot);
            }
            if mark_bank_saved {
                self.document.clean_peq = normalized;
                self.profiles_panel.selected_preset = self.melody_editor_name(slot).to_string();
            }
        }
        if restarts {
            self.expect_restart(window, cx);
            let base = self.t("device:pushEq.savedRestarting");
            let message = if warnings.is_empty() {
                base
            } else {
                self.tr_args(
                    "device:pushEq.completionWarnings",
                    &[
                        ("message", base.as_ref()),
                        ("warnings", &warnings.join(" · ")),
                    ],
                )
            };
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
        self.sync_sim_controls(window, cx);
        self.schedule_live_apply(cx);
        if real {
            self.note_saved_to_dac(cx);
        }
        self.show_toast(message, ToastKind::Success, cx);
        cx.notify();
    }

    pub(super) fn refresh_utility_controls(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.hardware_busy || !self.connection.connected {
            return;
        }
        let Some(identity) = self.selected_real_identity() else {
            return;
        };
        let identity_done = identity.clone();
        let generation = self.connection.generation;
        self.run_hardware_task(
            window,
            cx,
            move || async move { crate::hardware::utility_status(&identity).await },
            move |this, result, window, cx| {
                this.finish_utility_update(&identity_done, generation, result, window, cx);
            },
        );
    }

    fn finish_utility_update(
        &mut self,
        identity: &crate::hardware::DeviceIdentity,
        generation: u64,
        result: Result<crate::hardware::UtilitySnapshot, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.is_current_real(identity, generation) {
            return;
        }
        match result {
            Ok(snapshot) => {
                if let Some(index) = self.selected_real_device_index() {
                    Self::apply_utility_from_ref(
                        &mut self.device_panel.real_devices,
                        index,
                        &snapshot,
                    );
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
            let Some(identity) = self.selected_real_identity() else {
                return;
            };
            let identity_done = identity.clone();
            let generation = self.connection.generation;
            let mode = mode.to_string();
            self.run_hardware_task(
                window,
                cx,
                move || async move { crate::hardware::set_filter_mode(&identity, &mode).await },
                move |this, result, window, cx| {
                    this.finish_utility_update(&identity_done, generation, result, window, cx);
                },
            );
            return;
        }
        if let Some(index) = self.selected_sim_device_index()
            && let Some(device) = self.device_panel.sim_devices.get_mut(index)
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
            let Some(identity) = self.selected_real_identity() else {
                return;
            };
            let identity_done = identity.clone();
            let generation = self.connection.generation;
            self.run_hardware_task(
                window,
                cx,
                move || async move { crate::hardware::set_amp_mode(&identity, class_ab).await },
                move |this, result, window, cx| {
                    this.finish_utility_update(&identity_done, generation, result, window, cx);
                },
            );
            return;
        }
        if let Some(index) = self.selected_sim_device_index()
            && let Some(device) = self.device_panel.sim_devices.get_mut(index)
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
            let Some(identity) = self.selected_real_identity() else {
                return;
            };
            let identity_done = identity.clone();
            let generation = self.connection.generation;
            self.run_hardware_task(
                window,
                cx,
                move || async move { crate::hardware::set_gain_mode(&identity, high).await },
                move |this, result, window, cx| {
                    this.finish_utility_update(&identity_done, generation, result, window, cx);
                },
            );
            return;
        }
        if let Some(index) = self.selected_sim_device_index()
            && let Some(device) = self.device_panel.sim_devices.get_mut(index)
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
            let Some(identity) = self.selected_real_identity() else {
                return;
            };
            let identity_done = identity.clone();
            let generation = self.connection.generation;
            self.run_hardware_task(
                window,
                cx,
                move || async move { crate::hardware::set_balance(&identity, balance as i8).await },
                move |this, result, window, cx| {
                    this.finish_utility_update(&identity_done, generation, result, window, cx);
                },
            );
            return;
        }
        if let Some(index) = self.selected_sim_device_index()
            && let Some(device) = self.device_panel.sim_devices.get_mut(index)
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
            let Some(identity) = self.selected_real_identity() else {
                return;
            };
            let identity_done = identity.clone();
            let generation = self.connection.generation;
            self.run_hardware_task(
                window,
                cx,
                move || async move { crate::hardware::set_mic_volume(&identity, volume as i8).await },
                move |this, result, window, cx| {
                    this.finish_utility_update(&identity_done, generation, result, window, cx);
                },
            );
            return;
        }
        if let Some(index) = self.selected_sim_device_index()
            && let Some(device) = self.device_panel.sim_devices.get_mut(index)
        {
            let _ = device.set_mic_volume(volume);
        }
        cx.notify();
    }

    pub(super) fn request_sim_reset_eq(&mut self, cx: &mut Context<Self>) {
        if self.draft_pending() || self.hardware_busy {
            return;
        }
        let mut message = self.t("device:resetDeviceEq.confirmation");
        if self.melody_banks_available() {
            let Some(slot) = self.melody_ui.bank else {
                self.show_toast(
                    self.t("device:melodyBanks.chooseFirst"),
                    ToastKind::Error,
                    cx,
                );
                return;
            };
            let number = self.slot_bank_number(slot).to_string();
            let bands = self.active_caps().num_bands.to_string();
            message = self.tr_args(
                "device:melodyControls.resetConfirmation",
                &[("slot", &number), ("bands", &bands)],
            );
        }
        self.open_confirm(
            ConfirmState {
                title: self.t("device:resetDeviceEq.resetDeviceEq"),
                message,
                confirm_label: self.t("device:resetDeviceEq.reset"),
                cancel_label: self.t("shell:actions.cancel"),
                danger: true,
                action: ConfirmAction::SimResetEq,
            },
            cx,
        );
    }

    pub(super) fn request_sim_reset_controls(&mut self, cx: &mut Context<Self>) {
        let cayin = self
            .selected_sim_device()
            .is_some_and(|device| device.controls == Some(glacier_core::device::Controls::Cayin));
        self.open_confirm(
            ConfirmState {
                title: self.t("device:deviceView.resetControlsTitle"),
                message: self.t(if cayin {
                    "device:cayinControls.resetControlsConfirmation"
                } else {
                    "device:deviceView.resetControlsConfirmation"
                }),
                confirm_label: self.t("device:deviceView.resetControls"),
                cancel_label: self.t("shell:actions.cancel"),
                danger: true,
                action: ConfirmAction::SimResetControls,
            },
            cx,
        );
    }

    pub(super) fn request_sim_factory_reset(&mut self, cx: &mut Context<Self>) {
        let cayin = self
            .selected_sim_device()
            .is_some_and(|device| device.controls == Some(glacier_core::device::Controls::Cayin));
        self.open_confirm(
            ConfirmState {
                title: self.t("device:deviceView.factoryResetTitle"),
                message: self.t(if cayin {
                    "device:cayinControls.factoryResetConfirmation"
                } else {
                    "device:deviceView.factoryResetConfirmation"
                }),
                confirm_label: self.t("device:deviceView.factoryReset"),
                cancel_label: self.t("shell:actions.cancel"),
                danger: true,
                action: ConfirmAction::SimFactoryReset,
            },
            cx,
        );
    }

    pub(super) fn apply_sim_reset_eq(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.connection.connected {
            return;
        }
        if self.hardware_busy || self.draft_pending() {
            return;
        }
        self.pause_live_apply_for_operation();
        let expected_revision = self.document.revision;
        let is_melody = self.is_melody_control();
        let bank = self.melody_ui.bank;
        let melody_slot = if is_melody { bank } else { None };
        let fiio_slot = if is_melody { None } else { bank };
        if self.selected_real_device_index().is_some() {
            let Some(identity) = self.selected_real_identity() else {
                return;
            };
            let identity_done = identity.clone();
            let generation = self.connection.generation;
            self.run_hardware_task(
                window,
                cx,
                move || async move {
                    let restarts =
                        crate::hardware::reset_eq(&identity, melody_slot, fiio_slot).await?;
                    if restarts {
                        return Ok::<ResetEqOutcome, String>(ResetEqOutcome {
                            restarts: true,
                            read: None,
                        });
                    }
                    let read = crate::hardware::read_eq(&identity, None).await.ok();
                    Ok::<ResetEqOutcome, String>(ResetEqOutcome {
                        restarts: false,
                        read,
                    })
                },
                move |this, result, window, cx| {
                    if !this.is_current_real(&identity_done, generation) {
                        return;
                    }
                    match result {
                        Ok(outcome) => {
                            if outcome.restarts {
                                this.expect_restart(window, cx);
                                let message = this.t("device:deviceOperations.resetRestarting");
                                this.show_toast(message, ToastKind::Success, cx);
                            } else {
                                this.reload_controls_after_reset(false, cx);
                                if let Some((raw, warnings)) = outcome.read {
                                    this.finish_pull(
                                        raw,
                                        warnings,
                                        true,
                                        expected_revision,
                                        window,
                                        cx,
                                    );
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
        let Some(index) = self.selected_sim_device_index() else {
            return;
        };
        let raw = if let Some(device) = self.device_panel.sim_devices.get_mut(index) {
            if let Err(error) = device.reset_eq_with_slots(melody_slot, fiio_slot) {
                let message =
                    self.tr_args("device:resetDeviceEq.resetFailed", &[("error", &error)]);
                self.show_toast(message, ToastKind::Error, cx);
                return;
            }
            device.read_eq()
        } else {
            return;
        };
        self.reload_controls_after_reset(false, cx);
        self.finish_pull(raw, Vec::new(), false, expected_revision, window, cx);
        self.show_toast(
            self.t("device:deviceOperations.resetComplete"),
            ToastKind::Success,
            cx,
        );
        cx.notify();
    }

    pub(super) fn apply_sim_reset_controls(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.connection.connected {
            return;
        }
        if self.hardware_busy {
            return;
        }
        if self.selected_real_device_index().is_some() {
            let Some(identity) = self.selected_real_identity() else {
                return;
            };
            let identity_done = identity.clone();
            let generation = self.connection.generation;
            self.run_hardware_task(
                window,
                cx,
                move || async move { crate::hardware::reset_controls(&identity).await },
                move |this, result, window, cx| {
                    if !this.is_current_real(&identity_done, generation) {
                        return;
                    }
                    match result {
                        Ok(snapshot) => {
                            if let Some(index) = this.selected_real_device_index() {
                                Self::apply_utility_from_ref(
                                    &mut this.device_panel.real_devices,
                                    index,
                                    &snapshot,
                                );
                            }
                            this.reload_controls_after_reset(true, cx);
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
            && let Some(device) = self.device_panel.sim_devices.get_mut(index)
        {
            device.reset_controls();
        }
        self.reload_controls_after_reset(true, cx);
        self.sync_sim_controls(window, cx);
        self.show_toast(
            self.t("device:deviceView.controlsReset"),
            ToastKind::Success,
            cx,
        );
        cx.notify();
    }

    pub(super) fn apply_sim_factory_reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.connection.connected {
            return;
        }
        if self.hardware_busy {
            return;
        }
        if self.selected_real_device_index().is_some() {
            let expected_revision = self.document.revision;
            let Some(identity) = self.selected_real_identity() else {
                return;
            };
            let identity_done = identity.clone();
            let generation = self.connection.generation;
            self.run_hardware_task(
                window,
                cx,
                move || async move {
                    crate::hardware::factory_reset(&identity).await?;
                    let utility = crate::hardware::utility_status(&identity).await.ok();
                    let read = crate::hardware::read_eq(&identity, None).await;
                    Ok::<FactoryResetOutcome, String>(FactoryResetOutcome { utility, read })
                },
                move |this, result, window, cx| {
                    if !this.is_current_real(&identity_done, generation) {
                        return;
                    }
                    match result {
                        Ok(outcome) => {
                            if let Some(snapshot) = outcome.utility
                                && let Some(index) = this.selected_real_device_index()
                            {
                                Self::apply_utility_from_ref(
                                    &mut this.device_panel.real_devices,
                                    index,
                                    &snapshot,
                                );
                                this.sync_sim_controls(window, cx);
                            }
                            this.reload_controls_after_reset(true, cx);
                            match outcome.read {
                                Ok((raw, warnings)) => {
                                    this.finish_pull(
                                        raw,
                                        warnings,
                                        true,
                                        expected_revision,
                                        window,
                                        cx,
                                    );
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
        let expected_revision = self.document.revision;
        let raw = if let Some(index) = self.selected_sim_device_index()
            && let Some(device) = self.device_panel.sim_devices.get_mut(index)
        {
            if let Err(error) = device.factory_reset() {
                let message =
                    self.tr_args("device:deviceView.factoryResetFailed", &[("error", &error)]);
                self.show_toast(message, ToastKind::Error, cx);
                return;
            }
            Some(device.read_eq())
        } else {
            None
        };
        self.reload_controls_after_reset(true, cx);
        if let Some(raw) = raw {
            self.finish_pull(raw, Vec::new(), false, expected_revision, window, cx);
        }
        self.sync_sim_controls(window, cx);
        self.show_toast(
            self.t("device:deviceView.factoryResetComplete"),
            ToastKind::Success,
            cx,
        );
        cx.notify();
    }

    pub(super) fn render_device_chooser_body(&self, cx: &mut Context<Self>) -> AnyElement {
        if !self.device_panel.chooser_open {
            return div().into_any_element();
        }
        let muted = design::muted();
        let foreground = design::text();
        let chosen = self
            .device_panel
            .choice
            .clone()
            .or_else(|| self.device_panel.selected_device.clone());
        let connected = self.connection.connected;
        let mut list = v_flex().w_full().flex_col().gap(px(8.));
        if self.device_panel.device_paths.is_empty() {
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
            for (choice_index, path) in self.device_panel.device_paths.iter().enumerate() {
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
                        .min_w(px(0.))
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
                            this.device_panel.choice = Some(path_for_click.clone());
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
        let count = self.device_panel.device_paths.len().to_string();
        let help_label = self.t("device:deviceChooser.connectionHelp");
        let reconnect_help = self.t("device:deviceChooser.reconnectHelp");
        let linux_help = self.t("device:deviceChooser.linuxSettingsHelp");

        v_flex()
            .w_full()
            .flex_col()
            .max_h(px(560.))
            .child(
                design::v_scroll("device-chooser-scroll")
                    .w_full()
                    .flex_1()
                    .min_h(px(0.))
                    .pt(px(12.))
                    .pb(px(24.))
                    .px(px(24.))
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
                                    .id("device-chooser-intro")
                                    .test_support()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .text_size(px(TYPE_BODY))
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
                                let Some(path) = this.device_panel.choice.clone() else {
                                    return;
                                };
                                this.request_connect_preview(&path, window, cx);
                            }))
                            .child(connect_label),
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
                            Select::new(&self.device_panel.preview_select)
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
            let mut card = v_flex()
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
                );
            if !simulated {
                let retry_label = self.t("device:deviceView.retry");
                card = card.child(
                    Button::new("utility-controls-retry")
                        .secondary()
                        .disabled(self.hardware_busy)
                        .h(px(36.))
                        .px(px(12.))
                        .rounded(px(6.))
                        .accessibility_label(retry_label.clone())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.refresh_utility_controls(window, cx);
                        }))
                        .child(retry_label),
                );
            }
            return card.into_any_element();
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
                    Select::new(&self.device_panel.utility_filter_select)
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
            .child(
                Slider::new(&self.device_panel.balance_slider).accessibility_label(balance_title),
            );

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
            .child(Slider::new(&self.device_panel.mic_slider).accessibility_label(mic_title));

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

    pub(super) fn render_filter_response_section(&self, mode: &str, cx: &mut Context<Self>) -> Div {
        let muted = design::muted();
        let foreground = design::text();
        let meta = dac_filter::filter_mode_meta(mode);
        let title = self.t("device:dacFilterVisual.filterResponse");
        let open = self.device_panel.filter_response_open;
        let summary = Button::new("filter-response-toggle")
            .ghost()
            .w_full()
            .h(px(44.))
            .px(px(16.))
            .rounded(px(0.))
            .accessibility_label(title.clone())
            .on_click(cx.listener(|this, _, _, cx| {
                this.device_panel.filter_response_open = !this.device_panel.filter_response_open;
                this.device_panel.filter_response_hover = None;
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
                            .text_color(foreground)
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
        let show_freq = self.device_panel.filter_response_freq;
        let is_time = !show_freq;
        let mode_name = self.t(meta.name_key);
        let impulse_label = self.t("device:dacFilterVisual.impulse");
        let rolloff_label = self.t("device:dacFilterVisual.rollOff");
        let domain_group_label = self.t("device:dacFilterVisual.graphDomain");
        let impulse_aria = self.t("device:dacFilterVisual.impulseTime");
        let rolloff_aria = self.t("device:dacFilterVisual.rollOffFrequency");
        let impulse_title = self.t("device:dacFilterVisual.impulseResponseOverTime");
        let rolloff_title = self.t("device:dacFilterVisual.rollOffAcrossFrequency");
        let time_button = Button::new("filter-domain-time")
            .ghost()
            .selected(is_time)
            .h(px(32.))
            .min_w(px(80.))
            .px(px(12.))
            .rounded(px(4.))
            .accessibility_label(impulse_aria)
            .tooltip(impulse_title)
            .on_click(cx.listener(|this, _, _, cx| {
                this.device_panel.filter_response_freq = false;
                this.device_panel.filter_response_hover = None;
                cx.notify();
            }))
            .child(
                div()
                    .text_size(px(TYPE_LABEL))
                    .font_weight(FontWeight(500.))
                    .text_color(if is_time { foreground } else { muted })
                    .child(impulse_label),
            );
        let freq_button = Button::new("filter-domain-freq")
            .ghost()
            .selected(show_freq)
            .h(px(32.))
            .min_w(px(80.))
            .px(px(12.))
            .rounded(px(4.))
            .accessibility_label(rolloff_aria)
            .tooltip(rolloff_title)
            .on_click(cx.listener(|this, _, _, cx| {
                this.device_panel.filter_response_freq = true;
                this.device_panel.filter_response_hover = None;
                cx.notify();
            }))
            .child(
                div()
                    .text_size(px(TYPE_LABEL))
                    .font_weight(FontWeight(500.))
                    .text_color(if show_freq { foreground } else { muted })
                    .child(rolloff_label),
            );
        let domain_toggle = h_flex()
            .id("filter-domain-group")
            .role(Role::Group)
            .aria_label(domain_group_label)
            .items_center()
            .gap(px(2.))
            .p(px(3.))
            .rounded(px(6.))
            .border_1()
            .border_color(design::border())
            .bg(design::accent())
            .child(time_button)
            .child(freq_button);

        const HEIGHT: f32 = 136.0;
        const PAD_LEFT: f32 = 40.0;
        const PAD_RIGHT: f32 = 14.0;
        const PAD_TOP: f32 = 14.0;
        const PAD_BOTTOM: f32 = 22.0;
        let plot_h = HEIGHT - PAD_TOP - PAD_BOTTOM;
        let curve = if is_time {
            dac_filter::time_curve(mode, dac_filter::DEFAULT_POINTS)
        } else {
            dac_filter::freq_curve(mode, dac_filter::DEFAULT_POINTS)
        };
        let (y_min, y_max) = if is_time {
            dac_filter::TIME_Y
        } else {
            dac_filter::FREQ_Y
        };
        let (x_min, x_max) = if is_time {
            dac_filter::TIME_RANGE_MS
        } else {
            dac_filter::FREQ_RANGE_KHZ
        };
        let hover_info = self.device_panel.filter_response_hover.map(|fraction| {
            let fraction = fraction.clamp(0.0, 1.0);
            let last = curve.len().saturating_sub(1);
            let index = ((fraction * last as f32).round() as usize).min(last);
            let value = curve.get(index).copied().unwrap_or(0.0);
            let position = x_min + fraction * (x_max - x_min);
            if is_time {
                (
                    format!(
                        "{}{:.2} ms",
                        if position > 0.0 { "+" } else { "" },
                        position
                    ),
                    format!("{}{:.2}", if value > 0.0 { "+" } else { "" }, value),
                )
            } else {
                (format!("{:.1} kHz", position), format!("{:.1} dB", value))
            }
        });
        let paint_curve = curve.clone();
        let hover = self.device_panel.filter_response_hover;
        let mono_font = cx.theme().mono_font_family.clone();
        let chart_bounds = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let chart_bounds_paint = chart_bounds.clone();
        let chart_bounds_move = chart_bounds.clone();
        let grid_color = design::canvas_grid();
        let line_soft = design::border_subtle();
        let cyan = design::cyan();
        let panel_color = design::bg_dark();
        let chart_canvas = canvas(
            move |bounds, _, _| {
                chart_bounds_paint.set(bounds);
            },
            move |bounds, _, window, cx| {
                let plot_left = bounds.origin.x + px(PAD_LEFT);
                let plot_top = bounds.origin.y + px(PAD_TOP);
                let plot_w = bounds.size.width - px(PAD_LEFT + PAD_RIGHT);
                let plot_height = px(plot_h);
                if plot_w < px(4.0) || plot_height < px(4.0) {
                    return;
                }
                let val_to_y = |value: f32| -> Pixels {
                    plot_top + plot_height * (1.0 - (value - y_min) / (y_max - y_min))
                };
                let x_at = |fraction: f32| -> Pixels { plot_left + plot_w * fraction };
                let tick_x = |value: f32| -> Pixels { x_at((value - x_min) / (x_max - x_min)) };
                let y_ticks: &[f32] = if is_time {
                    &dac_filter::TIME_Y_TICKS
                } else {
                    &dac_filter::FREQ_Y_TICKS
                };
                let x_ticks: &[f32] = if is_time {
                    &dac_filter::TIME_X_TICKS
                } else {
                    &dac_filter::FREQ_X_TICKS
                };
                let label_font = Font {
                    family: mono_font.clone(),
                    weight: FontWeight(500.0),
                    ..Default::default()
                };
                let label_size = px(10.0);
                let label_color = muted;
                let shape = |text: &str, window: &Window| -> ShapedLine {
                    let run = TextRun {
                        len: text.len(),
                        font: label_font.clone(),
                        color: label_color,
                        ..TextRun::default()
                    };
                    window.text_system().shape_line(
                        SharedString::from(text.to_string()),
                        label_size,
                        &[run],
                        None,
                    )
                };
                for tick in y_ticks {
                    let y = val_to_y(*tick);
                    window.paint_quad(quad(
                        Bounds {
                            origin: point(plot_left, y),
                            size: size(plot_w, px(1.0)),
                        },
                        px(0.0),
                        if *tick == 0.0 { line_soft } else { grid_color },
                        px(0.0),
                        transparent_black(),
                        Default::default(),
                    ));
                    let text = if is_time {
                        format!("{}{:.1}", if *tick > 0.0 { "+" } else { "" }, tick)
                    } else {
                        format!("{}dB", *tick as i32)
                    };
                    let shaped = shape(&text, window);
                    let origin = point(plot_left - px(6.0) - shaped.width(), y - px(10.0) / 2.0);
                    let _ = shaped.paint(origin, px(10.0), TextAlign::Left, None, window, cx);
                }
                for tick in x_ticks {
                    let x = tick_x(*tick);
                    window.paint_quad(quad(
                        Bounds {
                            origin: point(x, plot_top),
                            size: size(px(1.0), plot_height),
                        },
                        px(0.0),
                        if is_time && *tick == 0.0 {
                            line_soft
                        } else {
                            grid_color
                        },
                        px(0.0),
                        transparent_black(),
                        Default::default(),
                    ));
                    let text = if is_time {
                        format!("{}{:.1}ms", if *tick > 0.0 { "+" } else { "" }, tick)
                    } else {
                        format!("{}k", *tick as i32)
                    };
                    let shaped = shape(&text, window);
                    let origin = point(
                        x - shaped.width() / 2.0,
                        plot_top + plot_height + px(12.0) - px(10.0),
                    );
                    let _ = shaped.paint(origin, px(10.0), TextAlign::Left, None, window, cx);
                }
                let last = paint_curve.len().saturating_sub(1).max(1) as f32;
                let base_y = val_to_y(if is_time { 0.0 } else { -60.0 });
                if paint_curve.len() >= 2 {
                    // Densify to per-pixel points: stroking the sparse
                    // 181-point curve directly leaves gaps at segment
                    // joints on wide plots.
                    let point_count = (plot_w.as_f32().ceil() as usize).max(2);
                    let dense = dac_filter::densify(&paint_curve, point_count);
                    let dense_last = (dense.len() - 1).max(1) as f32;
                    let mut line = PathBuilder::stroke(px(1.75));
                    let mut area = PathBuilder::fill();
                    area.move_to(point(x_at(0.0), base_y));
                    for (index, value) in dense.iter().enumerate() {
                        let x = x_at(index as f32 / dense_last);
                        let y = val_to_y(*value);
                        if index == 0 {
                            line.move_to(point(x, y));
                            area.line_to(point(x, y));
                        } else {
                            line.line_to(point(x, y));
                            area.line_to(point(x, y));
                        }
                    }
                    area.line_to(point(x_at(1.0), base_y));
                    area.close();
                    if let Ok(path) = area.build() {
                        window.paint_path(path, cyan.opacity(0.1));
                    }
                    if let Ok(path) = line.build() {
                        window.paint_path(path, cyan);
                    }
                    if is_time {
                        let mid_value = paint_curve[paint_curve.len() / 2];
                        let radius = px(3.5);
                        window.paint_quad(quad(
                            Bounds {
                                origin: point(x_at(0.5) - radius, val_to_y(mid_value) - radius),
                                size: size(radius * 2.0, radius * 2.0),
                            },
                            radius,
                            cyan,
                            px(1.5),
                            panel_color,
                            Default::default(),
                        ));
                    }
                }
                if let Some(fraction) = hover {
                    let fraction = fraction.clamp(0.0, 1.0);
                    let index = ((fraction * last).round() as usize)
                        .min(paint_curve.len().saturating_sub(1));
                    let value = paint_curve.get(index).copied().unwrap_or(0.0);
                    let x = x_at(fraction);
                    window.paint_quad(quad(
                        Bounds {
                            origin: point(x, plot_top),
                            size: size(px(1.0), plot_height),
                        },
                        px(0.0),
                        muted.opacity(0.55),
                        px(0.0),
                        transparent_black(),
                        Default::default(),
                    ));
                    let radius = px(3.0);
                    window.paint_quad(quad(
                        Bounds {
                            origin: point(x - radius, val_to_y(value) - radius),
                            size: size(radius * 2.0, radius * 2.0),
                        },
                        radius,
                        cyan,
                        px(0.0),
                        transparent_black(),
                        Default::default(),
                    ));
                }
            },
        )
        .size_full();
        let chart = div()
            .id("dac-filter-chart")
            .relative()
            .w_full()
            .h(px(HEIGHT))
            .overflow_hidden()
            .rounded(px(6.0))
            .border_1()
            .border_color(design::border_subtle())
            .bg(panel_color)
            .child(chart_canvas)
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                let bounds = chart_bounds_move.get();
                let width = bounds.size.width.as_f32() - (PAD_LEFT + PAD_RIGHT);
                if width <= 0.0 {
                    return;
                }
                let x = (event.position.x - bounds.left()).as_f32();
                let fraction = ((x - PAD_LEFT) / width).clamp(0.0, 1.0);
                if this.device_panel.filter_response_hover != Some(fraction) {
                    this.device_panel.filter_response_hover = Some(fraction);
                    cx.notify();
                }
            }))
            .on_hover(cx.listener(|this, hovered: &bool, _window, cx| {
                if !*hovered && this.device_panel.filter_response_hover.is_some() {
                    this.device_panel.filter_response_hover = None;
                    cx.notify();
                }
            }));
        let hover_overlay = hover_info.map(|(x_text, y_text)| {
            div()
                .absolute()
                .top(px(6.0))
                .right(px(8.0))
                .flex()
                .items_center()
                .gap(px(6.0))
                .rounded(px(2.0))
                .border_1()
                .border_color(design::border_subtle())
                .bg(panel_color)
                .px(px(6.0))
                .py(px(2.0))
                .font_family(cx.theme().mono_font_family.clone())
                .text_size(px(10.0))
                .text_color(muted)
                .child(x_text)
                .child(
                    div()
                        .font_semibold()
                        .text_color(design::cyan())
                        .child(y_text),
                )
        });
        let mut chart_with_hover = div().w_full().relative().child(chart);
        if let Some(overlay) = hover_overlay {
            chart_with_hover = chart_with_hover.child(overlay);
        }
        let sound = self.t(meta.sound_key);
        let badge = self.t(meta.badge_key);
        let description = self.t(meta.description_key);
        let chart_aria = self.tr_args(
            if is_time {
                "device:dacFilterVisual.impulseLabel"
            } else {
                "device:dacFilterVisual.rollOffLabel"
            },
            &[("name", mode_name.as_ref())],
        );
        let panel = v_flex()
            .id("filter-visual-panel")
            .role(Role::Group)
            .aria_label(self.tr_args("device:dacFilterVisual.filterMode", &[("mode", mode)]))
            .w_full()
            .flex_col()
            .gap(px(10.0))
            .mx(px(16.0))
            .my(px(12.0))
            .p(px(10.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(design::border_subtle())
            .bg(panel_color)
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_size(px(TYPE_SMALL))
                            .font_semibold()
                            .text_color(foreground)
                            .child(mode_name),
                    )
                    .child(domain_toggle),
            )
            .child(
                div().w_full().relative().child(
                    div()
                        .id("filter-chart-aria")
                        .role(Role::Image)
                        .aria_label(chart_aria)
                        .w_full()
                        .child(chart_with_hover),
                ),
            )
            .child(
                v_flex()
                    .w_full()
                    .gap(px(3.0))
                    .child(
                        h_flex()
                            .items_baseline()
                            .flex_wrap()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_size(px(TYPE_SMALL))
                                    .font_bold()
                                    .text_color(foreground)
                                    .child(sound),
                            )
                            .child(
                                div()
                                    .font_family(cx.theme().mono_font_family.clone())
                                    .text_size(px(10.0))
                                    .font_semibold()
                                    .text_color(design::cyan())
                                    .child(format!("· {badge}")),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(TYPE_SMALL))
                            .line_height(relative(1.35))
                            .text_color(muted)
                            .child(description),
                    ),
            );
        section = section.child(panel);
        section
    }
}
