// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Tuning workspace ported from TuningPanel.tsx.

use glacier_core::autoeq::{AutoEqTarget, parse_curve_text, run_autoeq_with_target};

use super::*;

const BUILTIN_TARGET_SOURCES: [(&str, &str); 11] = [
    (
        "∆ Harman MoA 2025",
        include_str!("../../../data/targets/∆ Harman MoA 2025.txt"),
    ),
    (
        "Diffuse Field",
        include_str!("../../../data/targets/Diffuse Field.txt"),
    ),
    (
        "Harman IE 2019",
        include_str!("../../../data/targets/Harman IE 2019.txt"),
    ),
    (
        "Harman OE 2018",
        include_str!("../../../data/targets/Harman OE 2018.txt"),
    ),
    (
        "HiFiEndgame",
        include_str!("../../../data/targets/HiFiEndgame.txt"),
    ),
    (
        "HiFiEndgame MKII",
        include_str!("../../../data/targets/HiFiEndgame MKII.txt"),
    ),
    (
        "HiFiEndgame MKIII",
        include_str!("../../../data/targets/HiFiEndgame MKIII.txt"),
    ),
    (
        "IEF Preference 2025",
        include_str!("../../../data/targets/IEF Preference 2025.txt"),
    ),
    (
        "PEQdB Diamond",
        include_str!("../../../data/targets/PEQdB Diamond.txt"),
    ),
    (
        "PEQdB Diamond β",
        include_str!("../../../data/targets/PEQdB Diamond β.txt"),
    ),
    (
        "PEQdB Ultra",
        include_str!("../../../data/targets/PEQdB Ultra.txt"),
    ),
];

fn builtin_target_id(name: &str) -> String {
    let normalized = name
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-");
    format!("builtin-target:{normalized}")
}

pub(super) fn load_builtin_targets() -> Vec<TraceData> {
    let mut targets = Vec::new();
    for (name, raw) in BUILTIN_TARGET_SOURCES {
        match parse_curve_text(raw) {
            Ok(points) => targets.push(TraceData {
                id: builtin_target_id(name),
                name: name.to_string(),
                points: points
                    .into_iter()
                    .map(|(freq, db)| (freq as f32, db as f32))
                    .collect(),
            }),
            Err(error) => eprintln!("glacier-eq-gpui: failed to load target {name}: {error}"),
        }
    }
    targets
}

pub(super) fn dedup_select_labels(names: Vec<String>) -> Vec<SharedString> {
    let mut emitted: std::collections::HashSet<String> = std::collections::HashSet::new();
    names
        .into_iter()
        .map(|name| {
            let mut candidate = name.clone();
            let mut suffix = 2;
            while emitted.contains(&candidate) {
                candidate = format!("{name} ({suffix})");
                suffix += 1;
            }
            emitted.insert(candidate.clone());
            SharedString::from(candidate)
        })
        .collect()
}

pub(super) fn measurement_select_items(measurements: &[TraceData]) -> Vec<SharedString> {
    dedup_select_labels(
        measurements
            .iter()
            .map(|measurement| measurement.name.clone())
            .collect(),
    )
}

pub(super) fn measurement_id_from_label(label: &str, measurements: &[TraceData]) -> Option<String> {
    let items = measurement_select_items(measurements);
    let position = items.iter().position(|item| item.as_ref() == label)?;
    measurements
        .get(position)
        .map(|measurement| measurement.id.clone())
}

/// Reference options for AutoEQ: builtin/user targets first, then other
/// measurements (the measurement being corrected is excluded).
pub(super) fn reference_options_for(
    targets: &[TraceData],
    measurements: &[TraceData],
    current_measurement_id: Option<&str>,
    translator: &Translator,
) -> Vec<(bool, String, SharedString)> {
    let mut raw: Vec<(bool, String, String)> = Vec::new();
    for target in targets {
        raw.push((false, target.id.clone(), target.name.clone()));
    }
    for measurement in measurements {
        if Some(measurement.id.as_str()) == current_measurement_id {
            continue;
        }
        let label = translator.text(
            "library:tuningPanel.measurementReference",
            &[("name", &measurement.name)],
        );
        raw.push((true, measurement.id.clone(), label));
    }
    let labels = dedup_select_labels(raw.iter().map(|(_, _, label)| label.clone()).collect());
    raw.into_iter()
        .zip(labels)
        .map(|((is_measurement, id, _), label)| (is_measurement, id, label))
        .collect()
}

pub(super) fn smooth_select_items(translator: &Translator) -> Vec<SharedString> {
    vec![
        translator.t("library:tuningPanel.inEar"),
        translator.t("library:tuningPanel.overEar"),
        translator.t("library:tuningPanel.off"),
    ]
}

pub(super) fn steps_select_items(translator: &Translator) -> Vec<SharedString> {
    vec![
        translator.t("library:tuningPanel.fastSteps"),
        translator.t("library:tuningPanel.thousandSteps"),
        translator.t("library:tuningPanel.standardSteps"),
        translator.t("library:tuningPanel.threeThousandSteps"),
        translator.t("library:tuningPanel.extendedSteps"),
    ]
}

pub(super) fn fs_select_items(translator: &Translator, caps_rate: usize) -> Vec<SharedString> {
    let mut rates = vec![44_100usize, 48_000, 96_000];
    if caps_rate > 0 && !rates.contains(&caps_rate) {
        rates.push(caps_rate);
        rates.sort_unstable();
    }
    rates
        .iter()
        .map(|rate| fs_label(*rate, translator))
        .collect()
}

pub(super) fn smooth_label(value: &str, translator: &Translator) -> SharedString {
    let key = match value {
        "OE" => "library:tuningPanel.overEar",
        "None" => "library:tuningPanel.off",
        _ => "library:tuningPanel.inEar",
    };
    translator.t(key)
}

pub(super) fn steps_label(value: usize, translator: &Translator) -> SharedString {
    let key = match value {
        500 => "library:tuningPanel.fastSteps",
        1000 => "library:tuningPanel.thousandSteps",
        3000 => "library:tuningPanel.threeThousandSteps",
        5000 => "library:tuningPanel.extendedSteps",
        _ => "library:tuningPanel.standardSteps",
    };
    translator.t(key)
}

pub(super) fn fs_label(value: usize, translator: &Translator) -> SharedString {
    match value {
        44_100 => translator.t("library:tuningPanel.sampleRate44100"),
        48_000 => translator.t("library:tuningPanel.sampleRate48000"),
        96_000 => translator.t("library:tuningPanel.sampleRate96000"),
        _ => SharedString::from(format!("{value} Hz")),
    }
}

pub(super) fn smooth_from_label(label: &str, translator: &Translator) -> Option<&'static str> {
    for (value, key) in [
        ("IE", "library:tuningPanel.inEar"),
        ("OE", "library:tuningPanel.overEar"),
        ("None", "library:tuningPanel.off"),
    ] {
        if translator.text(key, &[]) == label {
            return Some(value);
        }
    }
    None
}

pub(super) fn steps_from_label(label: &str, translator: &Translator) -> Option<usize> {
    for (value, key) in [
        (500, "library:tuningPanel.fastSteps"),
        (1000, "library:tuningPanel.thousandSteps"),
        (2000, "library:tuningPanel.standardSteps"),
        (3000, "library:tuningPanel.threeThousandSteps"),
        (5000, "library:tuningPanel.extendedSteps"),
    ] {
        if translator.text(key, &[]) == label {
            return Some(value);
        }
    }
    None
}

pub(super) fn fs_from_label(label: &str, translator: &Translator) -> Option<usize> {
    for (value, key) in [
        (44_100, "library:tuningPanel.sampleRate44100"),
        (48_000, "library:tuningPanel.sampleRate48000"),
        (96_000, "library:tuningPanel.sampleRate96000"),
    ] {
        if translator.text(key, &[]) == label {
            return Some(value);
        }
    }
    // Devices with a nonstandard DSP rate render as "{rate} Hz".
    if let Some(rate) = label.strip_suffix(" Hz")
        && let Ok(rate) = rate.parse::<usize>()
    {
        return Some(rate);
    }
    None
}

fn tuning_select(
    state: &Entity<SelectState<Vec<SharedString>>>,
    aria_label: SharedString,
    disabled: bool,
) -> impl IntoElement {
    Select::new(state)
        .disabled(disabled)
        .accessibility_label(aria_label)
        .w_full()
        .h(px(36.))
        .px(px(10.))
        .rounded(px(6.))
        .bg(design::field())
        .border_color(design::input_border())
        .text_color(design::text())
        .text_size(px(TYPE_LABEL))
}

pub(super) fn legend_swatch(color: Hsla, dashed: bool) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let y = bounds.origin.y + bounds.size.height / 2.0 - px(1.0);
            if dashed {
                for index in 0..3 {
                    let x = bounds.origin.x + px(index as f32 * 8.0);
                    window.paint_quad(quad(
                        Bounds {
                            origin: point(x, y),
                            size: size(px(4.0), px(2.0)),
                        },
                        px(0.0),
                        color,
                        px(0.0),
                        transparent_black(),
                        Default::default(),
                    ));
                }
            } else {
                window.paint_quad(quad(
                    Bounds {
                        origin: point(bounds.origin.x, y),
                        size: size(px(24.0), px(2.0)),
                    },
                    px(0.0),
                    color,
                    px(0.0),
                    transparent_black(),
                    Default::default(),
                ));
            }
        },
    )
    .w(px(24.))
    .h(px(8.))
}

fn legend_item(color: Hsla, dashed: bool, label: SharedString) -> Div {
    h_flex()
        .items_center()
        .gap(px(8.))
        .min_w(px(0.))
        .min_h(px(20.))
        .child(legend_swatch(color, dashed))
        .child(
            div()
                .min_w(px(0.))
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(TYPE_CAPTION))
                .line_height(relative(1.3))
                .text_color(design::text())
                .child(label),
        )
}

impl GlacierShell {
    /// Resolve the immutable AutoEQ target for the connected device
    /// (capabilities + protocol), falling back to desktop caps + UNKNOWN
    /// protocol offline. Mirrors the desktop command's match_target_for_connected.
    fn autoeq_target(
        &self,
    ) -> (
        glacier_core::device::DeviceCapabilities,
        &'static glacier_core::device::Protocol,
    ) {
        // Only a connected device shapes the fit; a merely enumerated
        // selection keeps desktop defaults (desktop match_target_for_connected).
        if self.connection.connected {
            let identity = self.selected_real_identity().map(|identity| {
                (
                    identity.vendor_id,
                    identity.product_id,
                    identity.profile_name,
                )
            });
            let sim_identity = self.selected_sim_device().map(|device| {
                (
                    device.vendor_id,
                    device.product_id,
                    device.profile_name.clone(),
                )
            });
            let resolved = identity.or(sim_identity);
            if let Some((vendor_id, product_id, profile_name)) = resolved
                && let Some(profile) = glacier_core::device::get_supported_device_with_name(
                    vendor_id,
                    product_id,
                    Some(&profile_name),
                )
            {
                return (profile.caps.clone(), profile.protocol);
            }
        }
        (
            glacier_core::device::capabilities::DESKTOP_DAC_CAPS.clone(),
            &glacier_core::device::protocol::UNKNOWN,
        )
    }

    /// Clamp tuning defaults to the active device's capabilities and
    /// resync the bands/sample-rate inputs. Called on connect, disconnect,
    /// and startup so Generate EQ defaults are always valid.
    pub(super) fn apply_tuning_caps(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let caps = self.active_caps();
        let mut changed = false;
        if caps.num_bands > 0 && self.tuning.bands > caps.num_bands {
            self.tuning.bands = caps.num_bands;
            let value = self.tuning.bands.to_string();
            self.tuning
                .bands_input
                .update(cx, |input, cx| input.set_value(value, window, cx));
            changed = true;
        }
        if caps.dsp_sample_rate > 0.0 && (self.tuning.fs as f64 - caps.dsp_sample_rate).abs() > 0.5
        {
            self.tuning.fs = caps.dsp_sample_rate as usize;
            changed = true;
            let rate = self.tuning.fs;
            let items = fs_select_items(&self.translator, rate);
            let label = fs_label(rate, &self.translator);
            self.tuning.fs_select.update(cx, |select, cx| {
                select.set_items(items, window, cx);
                select.set_selected_value(&label, window, cx);
            });
        }
        if changed {
            cx.notify();
        }
    }

    fn tuning_target(&self) -> Option<&TraceData> {
        self.traces
            .builtin_targets
            .iter()
            .find(|target| target.id == self.tuning.target_id)
            .or_else(|| self.traces.builtin_targets.first())
    }

    fn tuning_measurement(&self) -> Option<&TraceData> {
        let id = self.tuning.measurement_id.as_deref()?;
        self.traces
            .measurements
            .iter()
            .find(|measurement| measurement.id == id)
            .or_else(|| self.traces.measurements.first())
    }

    pub(super) fn tuning_reference_measurement(&self) -> Option<&TraceData> {
        let id = self.tuning.reference_measurement_id.as_ref()?;
        if Some(id.as_str()) == self.tuning.measurement_id.as_deref() {
            return None;
        }
        self.traces
            .measurements
            .iter()
            .find(|measurement| &measurement.id == id)
    }

    pub(super) fn tuning_reference_options(&self) -> Vec<(bool, String, SharedString)> {
        reference_options_for(
            &self.traces.builtin_targets,
            &self.traces.measurements,
            self.tuning.measurement_id.as_deref(),
            &self.translator,
        )
    }

    pub(super) fn tuning_reference_label(
        &self,
        options: &[(bool, String, SharedString)],
    ) -> SharedString {
        if let Some(reference) = self.tuning_reference_measurement()
            && let Some((_, _, label)) = options
                .iter()
                .find(|(is_measurement, id, _)| *is_measurement && id == &reference.id)
        {
            return label.clone();
        }
        options
            .iter()
            .find(|(is_measurement, id, _)| !*is_measurement && id == &self.tuning.target_id)
            .map(|(_, _, label)| label.clone())
            .unwrap_or_default()
    }

    pub(super) fn sync_tuning_target_select(&self, window: &mut Window, cx: &mut Context<Self>) {
        let options = self.tuning_reference_options();
        let items: Vec<SharedString> = options.iter().map(|(_, _, label)| label.clone()).collect();
        let selected = self.tuning_reference_label(&options);
        self.tuning.target_select.update(cx, |select, cx| {
            select.set_items(items, window, cx);
            if !selected.is_empty() {
                select.set_selected_value(&selected, window, cx);
            }
        });
    }

    pub(super) fn invalidate_tuning_request(&mut self) {
        self.tuning.request_seq = self.tuning.request_seq.wrapping_add(1);
    }

    fn step_tuning_bands(&mut self, direction: i8, window: &mut Window, cx: &mut Context<Self>) {
        let max_bands = self.active_caps().num_bands.max(1) as i32;
        let next = (self.tuning.bands as i32 + i32::from(direction)).clamp(1, max_bands) as usize;
        if next == self.tuning.bands {
            return;
        }
        self.tuning.bands = next;
        self.invalidate_tuning_request();
        let value = next.to_string();
        self.tuning.bands_input.update(cx, |input, cx| {
            input.set_value(value, window, cx);
        });
        cx.notify();
    }

    pub(super) fn open_tuning_measurement_modal(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_trace_modal(window, cx, TraceImportKind::Measurement);
    }

    pub(super) fn import_tuning_target(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let options = PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(self.t("library:tuningPanel.importTarget")),
        };
        let receiver = {
            let app: &mut App = cx.borrow_mut();
            app.prompt_for_paths(options)
        };
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = receiver.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let name = path
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Target".to_string());
            let parsed = cx
                .background_executor()
                .spawn(async move {
                    let content = glacier_platform::files::read_import_file(&path)?;
                    let raw_points: Vec<(f64, f64)> = parse_curve_text(&content)?;
                    crate::traces_persist::validate_import_points(&raw_points)
                })
                .await;
            let points = match parsed {
                Ok(points) => points,
                Err(error) => {
                    let _ = this.update_in(cx, |this, _window, cx| {
                        let message = this.tr_args(
                            "library:addTraceModal.couldNotImportFile",
                            &[("error", &error)],
                        );
                        this.tuning.error = Some(message.to_string());
                        this.show_toast(message, ToastKind::Error, cx);
                    });
                    return;
                }
            };
            let _ = this.update_in(cx, |this, window, cx| {
                let custom_count = this
                    .traces
                    .builtin_targets
                    .iter()
                    .filter(|target| !this.traces.builtin_target_ids.contains(&target.id))
                    .count();
                if custom_count >= crate::traces_persist::TRACE_LIBRARY_LIMIT {
                    let limit = crate::traces_persist::TRACE_LIBRARY_LIMIT.to_string();
                    let message =
                        this.tr_args("library:traces.collectionLimit", &[("limit", &limit)]);
                    this.show_toast(message, ToastKind::Error, cx);
                    return;
                }
                let id = this.fresh_target_id();
                this.traces.builtin_targets.push(TraceData {
                    id: id.clone(),
                    name: name.clone(),
                    points,
                });
                this.tuning.target_id = id.clone();
                this.tuning.reference_measurement_id = None;
                this.traces.active_target_ids = vec![id];
                this.sync_tuning_target_select(window, cx);
                this.persist_traces_or_toast(cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn request_generate_autoeq(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.draft_pending() || self.tuning.optimizing {
            return;
        }
        if self.is_dirty() {
            self.open_confirm(
                ConfirmState {
                    title: self.t("library:loadProfile.discardChanges"),
                    message: self.t("library:loadProfile.discardMessage"),
                    confirm_label: self.t("library:loadProfile.discardAndLoad"),
                    cancel_label: self.t("shell:actions.cancel"),
                    danger: false,
                    action: ConfirmAction::RunAutoEq,
                },
                cx,
            );
            return;
        }
        self.generate_autoeq(window, cx);
    }

    pub(super) fn generate_autoeq(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.draft_pending() || self.tuning.optimizing {
            return;
        }
        let Some(measurement) = self.tuning_measurement().cloned() else {
            return;
        };
        let (target_name, target_points): (String, Vec<(f64, f64)>) =
            if let Some(reference) = self.tuning_reference_measurement() {
                (
                    reference.name.clone(),
                    reference
                        .points
                        .iter()
                        .map(|&(freq, db)| (freq as f64, db as f64))
                        .collect(),
                )
            } else {
                let Some(target) = self.tuning_target().cloned() else {
                    return;
                };
                (
                    target.name.clone(),
                    target
                        .points
                        .iter()
                        .map(|&(freq, db)| (freq as f64, db as f64))
                        .collect(),
                )
            };
        let measurement_points: Vec<(f64, f64)> = measurement
            .points
            .iter()
            .map(|&(freq, db)| (freq as f64, db as f64))
            .collect();
        let (caps, protocol) = self.autoeq_target();
        let expected_revision = self.document.revision;
        let expected_generation = self.connection.generation;
        let request_seq = self.tuning.request_seq;
        let caps_for_task = caps.clone();
        let bands = self.tuning.bands;
        let steps = self.tuning.steps;
        let smooth = self.tuning.smooth.clone();
        let smooth_for_task = smooth.clone();
        let fs = self.tuning.fs;
        let measurement_id = self.tuning.measurement_id.clone();
        let target_id = self.tuning.target_id.clone();
        let measurement_name = measurement.name.clone();
        let reference_measurement_id = self.tuning.reference_measurement_id.clone();
        self.tuning.error = None;
        self.tuning.warnings.clear();
        self.tuning.optimizing = true;
        cx.notify();
        self.run_background_task(
            window,
            cx,
            move || {
                run_autoeq_with_target(
                    &measurement_points,
                    &target_points,
                    bands,
                    steps,
                    &smooth_for_task,
                    fs as f32,
                    AutoEqTarget::device(&caps_for_task, protocol),
                )
                .map(|mut peq| {
                    let warnings = peq.clamp_to_capabilities(&caps_for_task);
                    (peq, warnings)
                })
            },
            move |this, result, window, cx| {
                this.tuning.optimizing = false;
                if this.tuning.request_seq != request_seq
                    || this.tuning.measurement_id != measurement_id
                    || this.tuning.reference_measurement_id != reference_measurement_id
                    || this.tuning.target_id != target_id
                    || this.tuning.bands != bands
                    || this.tuning.steps != steps
                    || this.tuning.smooth != smooth
                    || this.tuning.fs != fs
                    || this.document.revision != expected_revision
                    || this.connection.generation != expected_generation
                {
                    let message = this.t("library:autoEq.inputsChanged");
                    this.tuning.error = Some(message.to_string());
                    this.show_toast(message, ToastKind::Error, cx);
                    return;
                }
                match result {
                    Ok((peq, warnings)) => {
                        let normalized = this.normalize_active_peq(&peq);
                        let warning_count = warnings.len();
                        this.tuning.warnings = warnings;
                        this.push_undo_snapshot();
                        this.document.peq = normalized;
                        let clean_name = |name: &str| {
                            let without_parens = name.split(" (").next().unwrap_or(name).trim();
                            without_parens.to_string()
                        };
                        this.profiles_panel.selected_preset = format!(
                            "{} @ {}",
                            clean_name(&measurement_name),
                            clean_name(&target_name)
                        );
                        this.document.active_band = this
                            .document
                            .peq
                            .filters
                            .iter()
                            .position(|filter| filter.enabled)
                            .unwrap_or(0);
                        this.profiles_panel.save_as_open = false;
                        this.drag = None;
                        this.input_edit = None;
                        this.slider_gesture = None;
                        this.sync_controls_to_active(window, cx);
                        this.sync_preamp_controls(window, cx);
                        // The optimizer already fitted a device-aware preamp;
                        // auto-preamp must not overwrite it.
                        this.recompute(cx);
                        let message = if warning_count > 0 {
                            let count = warning_count.to_string();
                            this.tr_args("library:autoEq.generatedWarnings", &[("count", &count)])
                        } else {
                            this.t("library:autoEq.generated")
                        };
                        this.show_toast(message, ToastKind::Success, cx);
                        cx.notify();
                    }
                    Err(error) => {
                        crate::diagnostics::record(
                            crate::diagnostics::Level::Error,
                            "autoeq",
                            format!("AutoEQ failed: {error}"),
                        );
                        let message =
                            this.tr_args("library:autoEq.couldNotGenerateEQ", &[("error", &error)]);
                        this.tuning.error = Some(message.to_string());
                        this.show_toast(message, ToastKind::Error, cx);
                    }
                }
            },
        );
    }

    fn render_tuning_stacked(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut content = design::v_scroll("tuning-compact-scroll")
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .gap(px(16.));
        if self.show_graph {
            content = content.child(
                div()
                    .w_full()
                    .h(px(220.))
                    .flex_none()
                    .child(self.render_tuning_graph_card(cx)),
            );
        }
        content.child(self.render_tuning_panel(cx, true))
    }

    fn render_tuning_side_by_side(&self, cx: &mut Context<Self>) -> Div {
        let mut content = h_flex()
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .items_start()
            .gap(px(16.));
        if self.show_graph {
            content = content.child(self.render_tuning_graph_card(cx));
        }
        content.child(self.render_tuning_panel(cx, false))
    }

    pub(super) fn render_tuning_main(&self, cx: &mut Context<Self>) -> Div {
        v_flex()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .bg(design::background())
            .pt(px(56.))
            .px(px(24.))
            .pb(px(24.))
            .gap(px(24.))
            .child(self.render_header(cx))
            .child(if self.compact || self.window_width < px(880.) {
                self.render_tuning_stacked(cx).into_any_element()
            } else {
                self.render_tuning_side_by_side(cx).into_any_element()
            })
    }

    fn render_tuning_graph_card(&self, cx: &mut Context<Self>) -> Div {
        let colors = GraphColors::from_app(cx);
        let muted = design::muted();
        let foreground = design::text();
        let target = self.tuning_target();
        let target_label = match self.tuning_reference_measurement() {
            Some(reference) => SharedString::from(reference.name.clone()),
            None => target
                .map(|target| SharedString::from(target.name.clone()))
                .unwrap_or_else(|| self.t("library:tuningPanel.addATargetToContinue")),
        };
        let graph_traces = self.editor_graph_traces();
        let legend_target = legend_item(muted, true, target_label);
        let legend_eq = legend_item(design::plot_curve(), false, self.t("editor:graph.eqCurve"));
        let curves_label = self.t("editor:curves.title");
        let curves_count = self.tr_args("editor:curves.shown", &[("count", "1")]);
        let curves_title = self.t("editor:curves.title");
        let add_curve_label = self.t("editor:curves.add");
        let toolbar = h_flex()
            .relative()
            .items_center()
            .gap(px(4.))
            .child(
                Button::new("tuning-curves")
                    .ghost()
                    .h(px(36.))
                    .px(px(10.))
                    .rounded(px(6.))
                    .accessibility_label(curves_title)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.toggle_curves_popover(window, cx);
                    }))
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                Icon::new(AssetIcon::Layers)
                                    .with_size(px(18.))
                                    .text_color(foreground),
                            )
                            .child(
                                div()
                                    .text_size(px(TYPE_LABEL))
                                    .font_medium()
                                    .text_color(foreground)
                                    .child(curves_label),
                            )
                            .child(
                                div()
                                    .h(px(20.))
                                    .min_w(px(20.))
                                    .px(px(5.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(5.))
                                    .bg(design::accent())
                                    .text_size(px(11.))
                                    .text_color(muted)
                                    .child(self.curves_visible_count().to_string()),
                            )
                            .child(
                                Icon::new(AssetIcon::ChevronDown)
                                    .with_size(px(12.))
                                    .text_color(muted),
                            ),
                    ),
            )
            .child(
                Button::new("tuning-add-curve")
                    .ghost()
                    .h(px(36.))
                    .w(px(36.))
                    .p(px(0.))
                    .rounded(px(6.))
                    .accessibility_label(add_curve_label.clone())
                    .tooltip(add_curve_label)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_trace_modal(window, cx, TraceImportKind::General);
                    }))
                    .child(
                        Icon::new(AssetIcon::Plus)
                            .with_size(px(18.))
                            .text_color(foreground.opacity(0.78)),
                    ),
            );
        let _ = curves_count;

        let legend = h_flex()
            .id("tuning-legend")
            .test_support()
            .flex_1()
            .items_center()
            .gap(px(16.))
            .min_w(px(0.))
            .child(legend_target)
            .child(legend_eq);
        let peq = self.document.peq.clone();
        let curve = self.document.curve.clone();
        let band_curves = self.document.band_curves.clone();
        let mono_font = cx.theme().mono_font_family.clone();
        let graph_bounds = self.graph_bounds.clone();
        let canvas = canvas(
            move |bounds, _, _| {
                graph_bounds.set(graph::plot_bounds(bounds));
            },
            move |bounds, _, window, cx| {
                let scene = GraphScene {
                    peq: &peq,
                    curve: &curve,
                    band_curves: &band_curves,
                    traces: &graph_traces,
                    active_band: usize::MAX,
                    show_handles: false,
                    colors,
                    mono_font: mono_font.clone(),
                };
                graph::paint_graph(bounds, scene, window, cx);
            },
        )
        .size_full();
        let mut card = v_flex()
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .h_full()
            .relative()
            .rounded(px(10.))
            .border_1()
            .border_color(design::border())
            .bg(design::card())
            .p(px(16.))
            .gap(px(8.))
            .child(
                h_flex()
                    .w_full()
                    .min_h(px(36.))
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(legend)
                    .child(toolbar),
            )
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .w_full()
                    .relative()
                    .child(canvas)
                    .child(self.graph_hover_chip(cx)),
            );
        // Painted after the canvas so the popover sits above the graph.
        if self.curves_popover_open {
            card = card.child(self.render_curves_popup(cx, px(60.), px(16.)));
        }
        card
    }

    fn render_tuning_panel(&self, cx: &mut Context<Self>, stacked: bool) -> Div {
        let muted = design::muted();
        let foreground = design::text();
        let heading = v_flex()
            .w_full()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .text_size(px(TYPE_BODY))
                    .font_semibold()
                    .line_height(relative(1.5))
                    .text_color(foreground)
                    .child(self.t("library:tuningPanel.headphoneTuning")),
            )
            .child(
                div()
                    .text_size(px(TYPE_SMALL))
                    .line_height(relative(1.5))
                    .text_color(muted)
                    .child(self.t("library:tuningPanel.description")),
            );

        let add_measurement_label = self.t("library:tuningPanel.addMeasurement");
        let measurement_field = v_flex().w_full().flex_col().gap(px(8.)).child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .child(
                    div()
                        .text_size(px(TYPE_LABEL))
                        .font_medium()
                        .line_height(relative(1.5))
                        .text_color(foreground)
                        .child(self.t("library:tuningPanel.measurement")),
                )
                .child(
                    Button::new("tuning-add-measurement")
                        .ghost()
                        .disabled(self.tuning.optimizing)
                        .min_h(px(28.))
                        .h(px(28.))
                        .px(px(8.))
                        .rounded(px(6.))
                        .accessibility_label(add_measurement_label.clone())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_tuning_measurement_modal(window, cx);
                        }))
                        .child(
                            h_flex()
                                .items_center()
                                .gap(px(6.))
                                .child(
                                    Icon::new(AssetIcon::Plus)
                                        .with_size(px(14.))
                                        .text_color(muted),
                                )
                                .child(
                                    div()
                                        .text_size(px(TYPE_SMALL))
                                        .line_height(relative(1.4))
                                        .text_color(muted)
                                        .child(add_measurement_label),
                                ),
                        ),
                ),
        );
        let measurement_field = if !self.traces.measurements.is_empty() {
            let aria = self.t("library:tuningPanel.measurement");
            measurement_field.child(tuning_select(
                &self.tuning.measurement_select,
                aria,
                self.tuning.optimizing,
            ))
        } else {
            measurement_field.child(
                div()
                    .text_size(px(TYPE_SMALL))
                    .line_height(relative(1.5))
                    .text_color(muted)
                    .child(self.t("library:tuningPanel.measurementHelp")),
            )
        };

        let import_target_label = self.t("library:tuningPanel.importTarget");
        let target_field = v_flex()
            .w_full()
            .flex_col()
            .gap(px(8.))
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(
                        div()
                            .text_size(px(TYPE_LABEL))
                            .font_medium()
                            .line_height(relative(1.5))
                            .text_color(foreground)
                            .child(self.t("library:tuningPanel.targetCurve")),
                    )
                    .child(
                        Button::new("tuning-import-target")
                            .ghost()
                            .disabled(self.tuning.optimizing)
                            .min_h(px(28.))
                            .h(px(28.))
                            .px(px(8.))
                            .rounded(px(6.))
                            .accessibility_label(import_target_label.clone())
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.import_tuning_target(window, cx);
                            }))
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .child(
                                        Icon::new(AssetIcon::Upload)
                                            .with_size(px(14.))
                                            .text_color(muted),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(TYPE_SMALL))
                                            .line_height(relative(1.4))
                                            .text_color(muted)
                                            .child(import_target_label),
                                    ),
                            ),
                    ),
            )
            .child(tuning_select(
                &self.tuning.target_select,
                self.t("library:tuningPanel.targetCurve"),
                self.tuning.optimizing,
            ));

        let bands_label = self.t("library:tuningPanel.filterBands");
        let max_bands = self.active_caps().num_bands.to_string();
        let band_limit = self.tr_args("library:tuningPanel.bandLimit", &[("count", &max_bands)]);
        let bands_heading = h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(
                v_flex()
                    .flex_1()
                    .min_w(px(0.))
                    .gap(px(0.))
                    .child(
                        div()
                            .text_size(px(TYPE_LABEL))
                            .font_medium()
                            .line_height(relative(1.5))
                            .text_color(foreground)
                            .child(bands_label.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(TYPE_SMALL))
                            .line_height(relative(1.5))
                            .text_color(muted)
                            .child(band_limit),
                    ),
            );
        let step_minus_disabled = self.tuning.bands <= 1 || self.tuning.optimizing;
        let step_plus_disabled =
            self.tuning.bands >= self.active_caps().num_bands.max(1) || self.tuning.optimizing;
        let stepper = h_flex()
            .h(px(36.))
            .w(px(112.))
            .flex_none()
            .items_center()
            .p(px(2.))
            .rounded(px(6.))
            .border_1()
            .border_color(design::input_border())
            .bg(design::field())
            .overflow_hidden()
            .child(
                Button::new("tuning-bands-minus")
                    .ghost()
                    .disabled(step_minus_disabled)
                    .h(px(30.))
                    .w(px(30.))
                    .min_w(px(30.))
                    .p(px(0.))
                    .rounded(px(0.))
                    .accessibility_label(
                        self.tr_args("shell:number.decrease", &[("label", &bands_label)]),
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.step_tuning_bands(-1, window, cx);
                    }))
                    .child(
                        Icon::new(AssetIcon::Minus)
                            .with_size(px(16.))
                            .text_color(muted)
                            .opacity(if step_minus_disabled { 0.35 } else { 1.0 }),
                    ),
            )
            .child(
                Input::new(&self.tuning.bands_input)
                    .disabled(self.tuning.optimizing)
                    .aria_label(bands_label.clone())
                    .appearance(false)
                    .bordered(false)
                    .focus_bordered(false)
                    .flex_1()
                    .min_w(px(0.))
                    .h_full()
                    .px(px(4.))
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_size(px(TYPE_LABEL))
                    .text_color(foreground)
                    .text_align(TextAlign::Center),
            )
            .child(
                Button::new("tuning-bands-plus")
                    .ghost()
                    .disabled(step_plus_disabled)
                    .h(px(30.))
                    .w(px(30.))
                    .min_w(px(30.))
                    .p(px(0.))
                    .rounded(px(0.))
                    .accessibility_label(
                        self.tr_args("shell:number.increase", &[("label", &bands_label)]),
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.step_tuning_bands(1, window, cx);
                    }))
                    .child(
                        Icon::new(AssetIcon::Plus)
                            .with_size(px(16.))
                            .text_color(muted)
                            .opacity(if step_plus_disabled { 0.35 } else { 1.0 }),
                    ),
            );
        let bands_section = v_flex()
            .w_full()
            .flex_col()
            .gap(px(8.))
            .child(bands_heading.child(stepper));
        let mut bands_section = bands_section;
        if self.tuning.bands <= 5 {
            bands_section = bands_section.child(
                div()
                    .text_size(px(TYPE_SMALL))
                    .line_height(relative(1.5))
                    .text_color(muted)
                    .child(self.t("library:tuningPanel.limitedBandsWarning")),
            );
        }

        let advanced_label = self.t("library:tuningPanel.advancedSettings");
        // Negative margin + inner padding: the hover fill gets breathing
        // room around the label while the text stays aligned with the rows
        // below it.
        let advanced_button = Button::new("tuning-advanced-toggle")
            .ghost()
            .mx(px(-8.))
            .min_h(px(34.))
            .h(px(34.))
            .px(px(8.))
            .rounded(px(6.))
            .accessibility_label(advanced_label.clone())
            .on_click(cx.listener(|this, _, _, cx| {
                this.tuning.advanced_open = !this.tuning.advanced_open;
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
                            .text_size(px(TYPE_SMALL))
                            .line_height(relative(1.4))
                            .text_color(muted)
                            .child(advanced_label),
                    )
                    .child(
                        Icon::new(if self.tuning.advanced_open {
                            AssetIcon::ChevronUp
                        } else {
                            AssetIcon::ChevronDown
                        })
                        .with_size(px(16.))
                        .text_color(muted),
                    ),
            );
        let mut advanced = v_flex()
            .w_full()
            .flex_col()
            .gap(px(8.))
            .child(advanced_button);
        if self.tuning.advanced_open {
            let smooth_label = self.t("library:tuningPanel.trebleSmoothing");
            let steps_label = self.t("library:tuningPanel.optimizerSteps");
            let fs_label = self.t("library:tuningPanel.sampleRate");
            advanced = advanced.child(
                v_flex()
                    .w_full()
                    .flex_col()
                    .gap(px(16.))
                    .pt(px(12.))
                    .child(
                        v_flex()
                            .w_full()
                            .flex_col()
                            .gap(px(8.))
                            .child(
                                div()
                                    .text_size(px(TYPE_LABEL))
                                    .font_medium()
                                    .line_height(relative(1.5))
                                    .text_color(foreground)
                                    .child(smooth_label.clone()),
                            )
                            .child(tuning_select(
                                &self.tuning.smooth_select,
                                smooth_label,
                                self.tuning.optimizing,
                            )),
                    )
                    .child(
                        v_flex()
                            .w_full()
                            .flex_col()
                            .gap(px(8.))
                            .child(
                                div()
                                    .text_size(px(TYPE_LABEL))
                                    .font_medium()
                                    .line_height(relative(1.5))
                                    .text_color(foreground)
                                    .child(steps_label.clone()),
                            )
                            .child(tuning_select(
                                &self.tuning.steps_select,
                                steps_label,
                                self.tuning.optimizing,
                            ))
                            .child(
                                div()
                                    .text_size(px(TYPE_SMALL))
                                    .line_height(relative(1.5))
                                    .text_color(muted)
                                    .child(self.t("library:tuningPanel.stepsHelp")),
                            ),
                    )
                    .child(
                        v_flex()
                            .w_full()
                            .flex_col()
                            .gap(px(8.))
                            .child(
                                div()
                                    .text_size(px(TYPE_LABEL))
                                    .font_medium()
                                    .line_height(relative(1.5))
                                    .text_color(foreground)
                                    .child(fs_label.clone()),
                            )
                            .child(tuning_select(
                                &self.tuning.fs_select,
                                fs_label,
                                self.tuning.optimizing,
                            ))
                            .child(
                                div()
                                    .text_size(px(TYPE_SMALL))
                                    .line_height(relative(1.5))
                                    .text_color(muted)
                                    .child(self.t("library:tuningPanel.sampleRateHelp")),
                            ),
                    ),
            );
        }

        let can_generate = self.tuning_measurement().is_some()
            && self.tuning_target().is_some()
            && !self.tuning.optimizing;
        let generate_label = if self.tuning.optimizing {
            self.t("library:autoEq.generatingEQ")
        } else {
            self.t("library:tuningPanel.generateEQ")
        };
        let destination = if self.tuning_measurement().is_none() {
            self.t("library:tuningPanel.needsMeasurement")
        } else if self.tuning_target().is_none() {
            self.t("library:tuningPanel.needsTarget")
        } else {
            self.t("library:tuningPanel.destinationHelp")
        };
        let generate = v_flex()
            .w_full()
            .flex_col()
            .gap(px(8.))
            .child(
                Button::new("tuning-generate")
                    .primary()
                    .disabled(!can_generate)
                    .w_full()
                    .h(px(36.))
                    .rounded(px(6.))
                    .accessibility_label(generate_label.clone())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.request_generate_autoeq(window, cx);
                    }))
                    .child(generate_label),
            )
            .child(
                div()
                    .text_size(px(TYPE_SMALL))
                    .line_height(relative(1.5))
                    .text_color(muted)
                    .child(destination),
            );

        let mut content = v_flex()
            .w_full()
            .flex_col()
            .p(px(16.))
            .gap(px(16.))
            .child(heading)
            .child(measurement_field)
            .child(target_field)
            .child(div().w_full().h(px(1.)).bg(design::border()))
            .child(bands_section)
            .child(advanced)
            .child(generate);
        if let Some(error) = &self.tuning.error {
            content = content.child(
                div()
                    .w_full()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(design::destructive_foreground().opacity(0.4))
                    .px(px(12.))
                    .py(px(10.))
                    .text_size(px(TYPE_SMALL))
                    .line_height(relative(1.5))
                    .text_color(design::destructive_foreground())
                    .child(error.clone()),
            );
        }
        if !self.tuning.warnings.is_empty() {
            let mut warnings_box = v_flex()
                .w_full()
                .flex_col()
                .gap(px(4.))
                .rounded(px(6.))
                .border_1()
                .border_color(design::border_subtle())
                .p(px(12.))
                .child(
                    div()
                        .text_size(px(TYPE_SMALL))
                        .font_medium()
                        .text_color(design::text())
                        .child(self.t("library:tuningPanel.reviewBeforeApplying")),
                );
            for warning in &self.tuning.warnings {
                warnings_box = warnings_box.child(
                    div()
                        .text_size(px(TYPE_SMALL))
                        .line_height(relative(1.5))
                        .text_color(muted)
                        .child(format!("• {warning}")),
                );
            }
            content = content.child(warnings_box);
        }
        if stacked {
            // The stacked page scroller owns scrolling; the card just clips
            // its rounded corners to the content.
            v_flex()
                .w_full()
                .flex_none()
                .overflow_hidden()
                .rounded(px(10.))
                .border_1()
                .border_color(design::border())
                .bg(design::card())
                .child(content)
        } else {
            // Bounded card: the panel owns its own scroll region so a tall
            // panel (e.g. Advanced open) scrolls inside the card instead of
            // overflowing the window.
            v_flex()
                .w(px(340.))
                .h_full()
                .min_h(px(0.))
                .flex_none()
                .flex_col()
                .overflow_hidden()
                .rounded(px(10.))
                .border_1()
                .border_color(design::border())
                .bg(design::card())
                .child(
                    design::v_scroll("tuning-panel-scroll")
                        .flex_1()
                        .min_h(px(0.))
                        .child(content),
                )
        }
    }
}

#[cfg(test)]
mod dedup_tests {
    use super::dedup_select_labels;

    #[test]
    fn dedup_reserves_natural_suffixes() {
        let labels =
            dedup_select_labels(vec!["X".to_string(), "X".to_string(), "X (2)".to_string()]);
        let rendered: Vec<&str> = labels.iter().map(|l| l.as_ref()).collect();
        assert_eq!(rendered, vec!["X", "X (2)", "X (2) (2)"]);
        let reversed =
            dedup_select_labels(vec!["X (2)".to_string(), "X".to_string(), "X".to_string()]);
        let rendered: Vec<&str> = reversed.iter().map(|l| l.as_ref()).collect();
        assert_eq!(rendered, vec!["X (2)", "X", "X (3)"]);
    }
}
