// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! The Tuning tab: AutoEQ from a measurement to a target.

use std::cell::Cell;
use std::collections::BTreeSet;
use std::rc::Rc;

use glacier_app::traces::TraceData;
use glacier_core::autoeq::{AutoEqTarget, parse_curve_text, run_autoeq_with_target};
use gpui_kit::assets::IconName as AssetIcon;
use gpui_kit::base::Disableable as _;
use gpui_kit::component::{
    ActiveTheme, Icon, Sizable as _, StyledExt as _,
    button::{Button, ButtonVariants},
    h_flex,
    input::{Input, InputEvent, InputState},
    select::SelectEvent,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::add_curve::{AddCurve, Purpose};
use super::curves_panel::{self, CurvesPanel};
use crate::design::{self, TYPE_BODY, TYPE_LABEL, TYPE_SMALL};
use crate::diagnostics::{Level, record};
use crate::i18n::{t, tr};
use crate::models::{CurveKind, Curves, ImportError, Models};
use crate::traces_persist::validate_import_points;
use crate::ui::{self, Choice, Choices, Confirm, Notice};

const STEPS: [(usize, &str); 5] = [
    (500, "library:tuningPanel.fastSteps"),
    (1000, "library:tuningPanel.thousandSteps"),
    (2000, "library:tuningPanel.standardSteps"),
    (3000, "library:tuningPanel.threeThousandSteps"),
    (5000, "library:tuningPanel.extendedSteps"),
];
/// Treble smoothing, by the name AutoEQ knows it.
const SMOOTHING: [(&str, &str); 3] = [
    ("IE", "library:tuningPanel.inEar"),
    ("OE", "library:tuningPanel.overEar"),
    ("None", "library:tuningPanel.off"),
];
const SAMPLE_RATES: [(usize, &str); 3] = [
    (44_100, "library:tuningPanel.sampleRate44100"),
    (48_000, "library:tuningPanel.sampleRate48000"),
    (96_000, "library:tuningPanel.sampleRate96000"),
];

/// Everything that decides the result. A result for other inputs is stale.
#[derive(Clone, PartialEq)]
struct Inputs {
    measurement: Option<String>,
    /// A target curve, or another measurement to sound like.
    target: Option<(CurveKind, String)>,
    bands: usize,
    steps: usize,
    smoothing: &'static str,
    sample_rate: usize,
}

pub struct TuningView {
    models: Models,
    inputs: Inputs,
    known_measurements: BTreeSet<String>,
    measurement: Entity<Choices<String>>,
    target: Entity<Choices<(CurveKind, String)>>,
    steps: Entity<Choices<usize>>,
    smoothing: Entity<Choices<&'static str>>,
    sample_rate: Entity<Choices<usize>>,
    bands: Entity<InputState>,
    curves_panel: Entity<CurvesPanel>,
    running: Option<Task<()>>,
    error: Option<SharedString>,
    warnings: Vec<String>,
    show_advanced: bool,
    pub(super) graph_bounds: Rc<Cell<Bounds<Pixels>>>,
    width: Pixels,
    _subscriptions: Vec<Subscription>,
}

fn points(curve: &TraceData) -> Vec<(f64, f64)> {
    curve
        .points
        .iter()
        .map(|&(freq, db)| (f64::from(freq), f64::from(db)))
        .collect()
}

fn translated<T: Copy>(options: &[(T, &str)]) -> Vec<Choice<T>> {
    options
        .iter()
        .map(|(value, key)| Choice::new(t(key), *value))
        .collect()
}

impl TuningView {
    pub fn new(models: Models, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let curves = models.curves.read(cx);
        let first = |kind| {
            let shown = curves.shown(kind).next();
            let any = curves.list(kind).first();
            shown.or(any).map(|curve| curve.id.clone())
        };
        let caps = &models.doc(cx).target().caps;
        let inputs = Inputs {
            measurement: first(CurveKind::Measurement),
            target: first(CurveKind::Target).map(|id| (CurveKind::Target, id)),
            bands: caps.num_bands,
            steps: 2000,
            smoothing: "IE",
            sample_rate: caps.dsp_sample_rate as usize,
        };
        let known_measurements = curves
            .list(CurveKind::Measurement)
            .iter()
            .map(|curve| curve.id.clone())
            .collect();
        let bands =
            cx.new(|cx| InputState::new(window, cx).default_value(inputs.bands.to_string()));
        let measurement = ui::choices::<String>(Vec::new(), None, window, cx);
        let target = ui::choices::<(CurveKind, String)>(Vec::new(), None, window, cx);
        let steps = ui::choices(translated(&STEPS), Some(&inputs.steps), window, cx);
        let smoothing = ui::choices(translated(&SMOOTHING), Some(&inputs.smoothing), window, cx);
        let sample_rate = ui::choices::<usize>(Vec::new(), None, window, cx);
        let subscriptions = vec![
            cx.observe_in(&models.curves, window, |this, _, window, cx| {
                this.follow_curves(cx);
                this.sync(window, cx);
            }),
            cx.observe_in(&models.editor, window, |this, _, window, cx| {
                this.follow_dac(window, cx);
                cx.notify();
            }),
            cx.observe_in(&models.settings, window, |this, _, window, cx| {
                this.sync(window, cx);
                cx.notify();
            }),
            cx.subscribe_in(&measurement, window, |this, _, event, window, cx| {
                if let SelectEvent::Confirm(Some(id)) = event {
                    this.inputs.measurement = Some(id.clone());
                    this.selected(window, cx);
                }
            }),
            cx.subscribe_in(&target, window, |this, _, event, window, cx| {
                if let SelectEvent::Confirm(Some(target)) = event {
                    this.inputs.target = Some(target.clone());
                    this.selected(window, cx);
                }
            }),
            cx.subscribe(&steps, |this, _, event: &SelectEvent<_>, _| {
                if let SelectEvent::Confirm(Some(steps)) = event {
                    this.inputs.steps = *steps;
                }
            }),
            cx.subscribe(&smoothing, |this, _, event: &SelectEvent<_>, _| {
                if let SelectEvent::Confirm(Some(smoothing)) = event {
                    this.inputs.smoothing = smoothing;
                }
            }),
            cx.subscribe(&sample_rate, |this, _, event: &SelectEvent<_>, _| {
                if let SelectEvent::Confirm(Some(rate)) = event {
                    this.inputs.sample_rate = *rate;
                }
            }),
            cx.subscribe_in(&bands, window, |this, _, event, window, cx| match event {
                InputEvent::Change => {
                    let text = this.bands.read(cx).value();
                    if let Ok(bands) = text.trim().parse::<usize>() {
                        this.inputs.bands = bands.clamp(1, this.max_bands(cx));
                        cx.notify();
                    }
                }
                InputEvent::Blur | InputEvent::PressEnter { .. } => {
                    this.set_bands(this.inputs.bands, window, cx);
                }
                InputEvent::Focus => {}
            }),
        ];
        let mut view = Self {
            curves_panel: cx.new(|cx| CurvesPanel::new(models.clone(), window, cx)),
            models,
            inputs,
            known_measurements,
            measurement,
            target,
            steps,
            smoothing,
            sample_rate,
            bands,
            running: None,
            error: None,
            warnings: Vec::new(),
            show_advanced: false,
            graph_bounds: Rc::default(),
            width: window.viewport_size().width,
            _subscriptions: subscriptions,
        };
        view.sync(window, cx);
        view.sync_sample_rates(window, cx);
        view
    }

    fn max_bands(&self, cx: &App) -> usize {
        self.models.doc(cx).target().caps.num_bands.max(1)
    }

    fn curve<'a>(&self, kind: CurveKind, id: &str, cx: &'a App) -> Option<&'a TraceData> {
        self.models.curves.read(cx).find(kind, id)
    }

    fn chosen_measurement<'a>(&self, cx: &'a App) -> Option<&'a TraceData> {
        let id = self.inputs.measurement.as_ref()?;
        self.curve(CurveKind::Measurement, id, cx)
    }

    fn chosen_target<'a>(&self, cx: &'a App) -> Option<&'a TraceData> {
        let (kind, id) = self.inputs.target.as_ref()?;
        self.curve(*kind, id, cx)
    }

    /// Draws the chosen curves, and only those, in the graph.
    pub fn show_inputs(&self, cx: &mut App) {
        let ids = [
            self.chosen_measurement(cx).map(|curve| curve.id.clone()),
            self.chosen_target(cx).map(|curve| curve.id.clone()),
        ];
        self.models.curves.update(cx, |curves, cx| {
            curves.show_only(ids.into_iter().flatten(), cx);
        });
    }

    fn selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A measurement cannot be its own target.
        let (measurement, target) = (&self.inputs.measurement, &self.inputs.target);
        if target.as_ref().map(|(_, id)| id) == measurement.as_ref() {
            self.inputs.target = self.first_target(cx);
        }
        self.show_inputs(cx);
        self.sync(window, cx);
    }

    fn first_target(&self, cx: &App) -> Option<(CurveKind, String)> {
        let targets = self.models.curves.read(cx).list(CurveKind::Target);
        targets
            .first()
            .map(|curve| (CurveKind::Target, curve.id.clone()))
    }

    /// Picks up new measurements and replaces choices that were removed.
    fn follow_curves(&mut self, cx: &App) {
        let measurements = self.models.curves.read(cx).list(CurveKind::Measurement);
        let newest = measurements
            .iter()
            .rev()
            .find(|curve| !self.known_measurements.contains(&curve.id));
        if let Some(curve) = newest {
            self.inputs.measurement = Some(curve.id.clone());
        } else if self.chosen_measurement(cx).is_none() {
            self.inputs.measurement = measurements.first().map(|curve| curve.id.clone());
        }
        self.known_measurements = measurements.iter().map(|curve| curve.id.clone()).collect();
        if self.chosen_target(cx).is_none() {
            self.inputs.target = self.first_target(cx);
        }
    }

    /// Keeps the options within what the connected DAC can do.
    fn follow_dac(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let bands = self.inputs.bands.min(self.max_bands(cx));
        if bands != self.inputs.bands {
            self.set_bands(bands, window, cx);
        }
        let rate = self.models.doc(cx).target().caps.dsp_sample_rate as usize;
        let offered = self.sample_rate.read(cx).selected_value().copied();
        if self.inputs.sample_rate != rate && offered != Some(rate) {
            self.inputs.sample_rate = rate;
            self.sync_sample_rates(window, cx);
        }
    }

    fn sync_sample_rates(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rate = self.inputs.sample_rate;
        let mut items = translated(&SAMPLE_RATES);
        if !items.iter().any(|item| item.value == rate) {
            items.push(Choice::new(format!("{rate} Hz"), rate));
            items.sort_by_key(|item| item.value);
        }
        ui::set_choices(&self.sample_rate, items, Some(&rate), window, cx);
    }

    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let curves = self.models.curves.read(cx);
        let measurements = curves
            .list(CurveKind::Measurement)
            .iter()
            .map(|curve| Choice::new(curve.name.clone(), curve.id.clone()))
            .collect();
        let targets = curves
            .list(CurveKind::Target)
            .iter()
            .map(|curve| Choice::new(curve.name.clone(), (CurveKind::Target, curve.id.clone())));
        let others = curves
            .list(CurveKind::Measurement)
            .iter()
            .filter(|curve| Some(&curve.id) != self.inputs.measurement.as_ref())
            .map(|curve| {
                let name = [("name", curve.name.as_str())];
                let label = tr("library:tuningPanel.measurementReference", &name);
                Choice::new(label, (CurveKind::Measurement, curve.id.clone()))
            });
        let targets = targets.chain(others).collect();
        let chosen = self.inputs.measurement.clone();
        ui::set_choices(&self.measurement, measurements, chosen.as_ref(), window, cx);
        let chosen = self.inputs.target.clone();
        ui::set_choices(&self.target, targets, chosen.as_ref(), window, cx);
        ui::set_choices(
            &self.steps,
            translated(&STEPS),
            Some(&self.inputs.steps),
            window,
            cx,
        );
        ui::set_choices(
            &self.smoothing,
            translated(&SMOOTHING),
            Some(&self.inputs.smoothing),
            window,
            cx,
        );
        self.sync_sample_rates(window, cx);
        cx.notify();
    }

    fn set_bands(&mut self, bands: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.inputs.bands = bands.clamp(1, self.max_bands(cx));
        let text = self.inputs.bands.to_string();
        self.bands
            .update(cx, |input, cx| input.set_value(text, window, cx));
        cx.notify();
    }

    fn import_target(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let file = super::pick_file(t("library:tuningPanel.importTarget"), cx);
        cx.spawn_in(window, async move |this, cx| {
            let Some(path) = file.await else {
                return;
            };
            let name = path.file_stem().map_or_else(
                || "Target".into(),
                |stem| stem.to_string_lossy().into_owned(),
            );
            let parsed = cx
                .background_spawn(async move {
                    let content = glacier_platform::files::read_import_file(&path)?;
                    validate_import_points(&parse_curve_text(&content)?)
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                let failed = |error: String| {
                    tr(
                        "library:addTraceModal.couldNotImportFile",
                        &[("error", &error)],
                    )
                };
                let added = parsed.map_err(failed).and_then(|points| {
                    this.models
                        .curves
                        .update(cx, |curves, cx| {
                            curves.add(CurveKind::Target, name, points, cx)
                        })
                        .map_err(|error| match error {
                            ImportError::Full => Curves::full_message(),
                            ImportError::Unsaved(error) => failed(error),
                        })
                });
                match added {
                    Ok(id) => {
                        this.error = None;
                        this.inputs.target = Some((CurveKind::Target, id));
                        this.selected(window, cx);
                    }
                    Err(message) => {
                        this.error = Some(message.clone());
                        Notice::error(message).show(window, cx);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    // ── AutoEQ ────────────────────────────────────────────────────────────

    fn request_generate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.running.is_some() || self.models.editor.read(cx).is_locked() {
            return;
        }
        if !self.models.doc(cx).is_dirty() {
            return self.generate(window, cx);
        }
        let handler = cx.listener(|this, _, window, cx| this.generate(window, cx));
        Confirm {
            title: t("library:loadProfile.discardChanges"),
            message: t("library:loadProfile.discardMessage"),
            action: t("library:loadProfile.discardAndLoad"),
            danger: false,
        }
        .ask(window, cx, handler);
    }

    fn generate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(measurement), Some(target)) =
            (self.chosen_measurement(cx), self.chosen_target(cx))
        else {
            return;
        };
        let short = |name: &str| name.split(" (").next().unwrap_or(name).trim().to_string();
        let name = format!("{} @ {}", short(&measurement.name), short(&target.name));
        let (from, to) = (points(measurement), points(target));
        let document = self.models.doc(cx);
        let revision = document.revision();
        let dac = document.target().clone();
        let inputs = self.inputs.clone();
        let fit = cx.background_spawn({
            let inputs = inputs.clone();
            async move {
                let mut eq = run_autoeq_with_target(
                    &from,
                    &to,
                    inputs.bands,
                    inputs.steps,
                    inputs.smoothing,
                    inputs.sample_rate as f32,
                    AutoEqTarget::device(&dac.caps, dac.protocol),
                )?;
                let warnings = eq.clamp_to_capabilities(&dac.caps);
                Ok::<_, String>((eq, warnings))
            }
        });
        self.error = None;
        self.warnings.clear();
        self.running = Some(cx.spawn_in(window, async move |this, cx| {
            let result = fit.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.running = None;
                cx.notify();
                let fresh = this.inputs == inputs && this.models.doc(cx).revision() == revision;
                let (eq, warnings) = match result {
                    Ok(result) if fresh => result,
                    Ok(_) => {
                        return this.fail(t("library:autoEq.inputsChanged"), window, cx);
                    }
                    Err(error) => {
                        record(Level::Error, "autoeq", format!("AutoEQ failed: {error}"));
                        let args = [("error", error.as_str())];
                        let message = tr("library:autoEq.couldNotGenerateEQ", &args);
                        return this.fail(message, window, cx);
                    }
                };
                this.models
                    .editor
                    .update(cx, |editor, cx| editor.load_unsaved(&name, &eq, cx));
                let message = if warnings.is_empty() {
                    t("library:autoEq.generated")
                } else {
                    let count = warnings.len().to_string();
                    tr("library:autoEq.generatedWarnings", &[("count", &count)])
                };
                this.warnings = warnings;
                Notice::success(message).show(window, cx);
            });
        }));
        cx.notify();
    }

    fn fail(&mut self, message: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.error = Some(message.clone());
        Notice::error(message).show(window, cx);
    }

    // ── Rendering ─────────────────────────────────────────────────────────

    fn render_graph(&self, cx: &Context<Self>) -> Div {
        let canvas = super::static_graph(
            &self.models,
            curves_panel::graph_traces(&self.models, cx),
            t("editor:graph.description"),
            self.graph_bounds.clone(),
            cx,
        );
        ui::card()
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .h_full()
            .p(px(16.))
            .gap(px(8.))
            .child(
                h_flex()
                    .w_full()
                    .min_h(px(36.))
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(curves_panel::legend(&self.models, "tuning-legend", cx))
                    .child(self.curves_panel.clone()),
            )
            .child(div().flex_1().min_h(px(0.)).w_full().child(canvas))
    }
    fn render_tuning_panel(&self, cx: &Context<Self>, stacked: bool) -> Div {
        let running = self.running.is_some();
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
                    .child(t("library:tuningPanel.headphoneTuning")),
            )
            .child(
                div()
                    .text_size(px(TYPE_SMALL))
                    .line_height(relative(1.5))
                    .text_color(muted)
                    .child(t("library:tuningPanel.description")),
            );

        let add_measurement_label = t("library:tuningPanel.addMeasurement");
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
                        .child(t("library:tuningPanel.measurement")),
                )
                .child(
                    Button::new("tuning-add-measurement")
                        .ghost()
                        .disabled(running)
                        .min_h(px(28.))
                        .h(px(28.))
                        .px(px(8.))
                        .rounded(px(6.))
                        .accessibility_label(add_measurement_label.clone())
                        .on_click(cx.listener(|this, _, window, cx| {
                            AddCurve::open(Purpose::Measurement, &this.models, window, cx);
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
        let measurement_field = if !self
            .models
            .curves
            .read(cx)
            .list(CurveKind::Measurement)
            .is_empty()
        {
            let aria = t("library:tuningPanel.measurement");
            measurement_field.child(ui::select(&self.measurement, aria, running))
        } else {
            measurement_field.child(
                div()
                    .text_size(px(TYPE_SMALL))
                    .line_height(relative(1.5))
                    .text_color(muted)
                    .child(t("library:tuningPanel.measurementHelp")),
            )
        };

        let import_target_label = t("library:tuningPanel.importTarget");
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
                            .child(t("library:tuningPanel.targetCurve")),
                    )
                    .child(
                        Button::new("tuning-import-target")
                            .ghost()
                            .disabled(running)
                            .min_h(px(28.))
                            .h(px(28.))
                            .px(px(8.))
                            .rounded(px(6.))
                            .accessibility_label(import_target_label.clone())
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.import_target(window, cx);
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
            .child(ui::select(
                &self.target,
                t("library:tuningPanel.targetCurve"),
                running,
            ));

        let bands_label = t("library:tuningPanel.filterBands");
        let max_bands = self.max_bands(cx).to_string();
        let band_limit = tr("library:tuningPanel.bandLimit", &[("count", &max_bands)]);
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
        let step_minus_disabled = self.inputs.bands <= 1 || running;
        let step_plus_disabled = self.inputs.bands >= self.max_bands(cx) || running;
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
                    .accessibility_label(tr("shell:number.decrease", &[("label", &bands_label)]))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.set_bands(this.inputs.bands.saturating_sub(1), window, cx);
                    }))
                    .child(
                        Icon::new(AssetIcon::Minus)
                            .with_size(px(16.))
                            .text_color(muted)
                            .opacity(if step_minus_disabled { 0.35 } else { 1.0 }),
                    ),
            )
            .child(
                Input::new(&self.bands)
                    .disabled(running)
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
                    .accessibility_label(tr("shell:number.increase", &[("label", &bands_label)]))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.set_bands(this.inputs.bands + 1, window, cx);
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
        if self.inputs.bands <= 5 {
            bands_section = bands_section.child(
                div()
                    .text_size(px(TYPE_SMALL))
                    .line_height(relative(1.5))
                    .text_color(muted)
                    .child(t("library:tuningPanel.limitedBandsWarning")),
            );
        }

        let advanced_label = t("library:tuningPanel.advancedSettings");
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
                this.show_advanced = !this.show_advanced;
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
                        Icon::new(if self.show_advanced {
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
        if self.show_advanced {
            let smooth_label = t("library:tuningPanel.trebleSmoothing");
            let steps_label = t("library:tuningPanel.optimizerSteps");
            let fs_label = t("library:tuningPanel.sampleRate");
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
                            .child(ui::select(&self.smoothing, smooth_label, running)),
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
                            .child(ui::select(&self.steps, steps_label, running))
                            .child(
                                div()
                                    .text_size(px(TYPE_SMALL))
                                    .line_height(relative(1.5))
                                    .text_color(muted)
                                    .child(t("library:tuningPanel.stepsHelp")),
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
                            .child(ui::select(&self.sample_rate, fs_label, running))
                            .child(
                                div()
                                    .text_size(px(TYPE_SMALL))
                                    .line_height(relative(1.5))
                                    .text_color(muted)
                                    .child(t("library:tuningPanel.sampleRateHelp")),
                            ),
                    ),
            );
        }

        let can_generate =
            self.chosen_measurement(cx).is_some() && self.chosen_target(cx).is_some() && !running;
        let generate_label = if running {
            t("library:autoEq.generatingEQ")
        } else {
            t("library:tuningPanel.generateEQ")
        };
        let destination = if self.chosen_measurement(cx).is_none() {
            t("library:tuningPanel.needsMeasurement")
        } else if self.chosen_target(cx).is_none() {
            t("library:tuningPanel.needsTarget")
        } else {
            t("library:tuningPanel.destinationHelp")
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
                        this.request_generate(window, cx);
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
        if let Some(error) = &self.error {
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
        if !self.warnings.is_empty() {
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
                        .child(t("library:tuningPanel.reviewBeforeApplying")),
                );
            for warning in &self.warnings {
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

impl Render for TuningView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.width = window.viewport_size().width;
        let cx = &*cx;
        let show_graph = self.models.settings(cx).show_graph;
        if self.width >= px(880.) {
            return h_flex()
                .size_full()
                .min_h(px(0.))
                .items_start()
                .gap(px(16.))
                .when(show_graph, |view| view.child(self.render_graph(cx)))
                .child(self.render_tuning_panel(cx, false))
                .into_any_element();
        }
        design::v_scroll("tuning-compact-scroll")
            .size_full()
            .min_h(px(0.))
            .gap(px(16.))
            .when(show_graph, |view| {
                view.child(
                    div()
                        .w_full()
                        .h(px(220.))
                        .flex_none()
                        .child(self.render_graph(cx)),
                )
            })
            .child(self.render_tuning_panel(cx, true))
            .into_any_element()
    }
}
