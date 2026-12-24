// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! The Tuning tab: AutoEQ from a measurement to a target.

use std::cell::Cell;
use std::collections::BTreeSet;
use std::rc::Rc;

use glacier_app::traces::TraceData;
use glacier_core::autoeq::{AutoEqTarget, parse_curve_text};
use gpui_kit::assets::IconName as AssetIcon;
use gpui_kit::base::Disableable as _;
use gpui_kit::component::{
    Icon, Sizable as _,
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
use crate::design::{self, TYPE_LABEL};
use crate::diagnostics::{Level, record};
use crate::i18n::{t, tr};
use crate::models::{CurveKind, Curves, ImportError, Models};
use crate::traces_persist::validate_import_points;
use crate::ui::{
    self, Choice, Choices, Confirm, Notice, heading, icon_button, labeled_button, small,
};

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
                AutoEqTarget::device(&dac.caps, dac.protocol).fit(
                    &from,
                    &to,
                    inputs.bands,
                    inputs.steps,
                    inputs.smoothing,
                    inputs.sample_rate as f32,
                )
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
        v_flex()
            .size_full()
            .min_w(px(0.))
            .min_h(px(0.))
            .gap(px(8.))
            .child(
                h_flex()
                    .w_full()
                    .min_h(px(design::CONTROL))
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(curves_panel::legend(&self.models, "tuning-legend", cx))
                    .child(self.curves_panel.clone()),
            )
            .child(div().flex_1().min_h(px(0.)).w_full().child(canvas))
    }

    fn render_measurement(&self, running: bool, cx: &Context<Self>) -> Div {
        let label = t("library:tuningPanel.measurement");
        let add = t("library:tuningPanel.addMeasurement");
        let open = cx.listener(|this: &mut Self, _: &ClickEvent, window, cx| {
            AddCurve::open(Purpose::Measurement, &this.models, window, cx);
        });
        let measurements = self.models.curves.read(cx).list(CurveKind::Measurement);
        if measurements.is_empty() {
            let choose = labeled_button("tuning-add-measurement", AssetIcon::Plus, add)
                .secondary()
                .w_full()
                .disabled(running)
                .tooltip(t("library:tuningPanel.measurementHelp"))
                .on_click(open);
            return field(label, None::<Div>, choose);
        }
        let add = icon_button("tuning-add-measurement", AssetIcon::Plus, add)
            .disabled(running)
            .on_click(open);
        let select = ui::select(&self.measurement, label.clone(), running);
        field(label, Some(add), select)
    }

    fn render_target(&self, running: bool, cx: &Context<Self>) -> Div {
        let label = t("library:tuningPanel.targetCurve");
        let import = icon_button(
            "tuning-import-target",
            AssetIcon::Upload,
            t("library:tuningPanel.importTarget"),
        )
        .disabled(running)
        .on_click(cx.listener(|this, _, window, cx| this.import_target(window, cx)));
        let select = ui::select(&self.target, label.clone(), running);
        field(label, Some(import), select)
    }

    fn render_bands(&self, running: bool, cx: &Context<Self>) -> Div {
        let label = t("library:tuningPanel.filterBands");
        let max = self.max_bands(cx);
        let bands = self.inputs.bands;
        let step = |id: &'static str, key: &str, icon: AssetIcon, to: usize| {
            ui::disable_if(
                icon_button(id, icon, tr(key, &[("label", &label)])),
                running || to < 1 || to > max,
            )
            .on_click(cx.listener(move |this, _, window, cx| this.set_bands(to, window, cx)))
        };
        let number = Input::new(&self.bands)
            .disabled(running)
            .aria_label(label.clone())
            .appearance(false)
            .bordered(false)
            .focus_bordered(false)
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .p(px(0.))
            .font_features(design::tabular())
            .text_size(px(TYPE_LABEL))
            .text_color(design::text())
            .text_align(TextAlign::Center);
        let stepper = h_flex()
            .w(px(108.))
            .h(px(design::CONTROL))
            .flex_none()
            .items_center()
            .px(px(2.))
            .rounded(px(design::RADIUS))
            .bg(design::field())
            .child(step(
                "tuning-bands-minus",
                "shell:number.decrease",
                AssetIcon::Minus,
                bands.saturating_sub(1),
            ))
            .child(number)
            .child(step(
                "tuning-bands-plus",
                "shell:number.increase",
                AssetIcon::Plus,
                bands + 1,
            ));
        let limit = tr(
            "library:tuningPanel.bandLimit",
            &[("count", &max.to_string())],
        );
        let few = (bands <= 5).then(|| {
            small(
                t("library:tuningPanel.limitedBandsWarning"),
                design::muted(),
            )
        });
        v_flex()
            .w_full()
            .gap(px(6.))
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap(px(12.))
                    .child(ui::info_block(label.clone(), limit, false))
                    .child(stepper),
            )
            .children(few)
    }

    fn render_advanced(&self, running: bool, cx: &Context<Self>) -> Div {
        let label = t("library:tuningPanel.advancedSettings");
        // Negative margin and inner padding: the hover fill gets room around
        // the label while the text stays aligned with the rows around it.
        let toggle = Button::new("tuning-advanced-toggle")
            .ghost()
            .mx(px(-8.))
            .h(px(design::CONTROL))
            .px(px(8.))
            .rounded(px(design::RADIUS))
            .accessibility_label(label.clone())
            .on_click(cx.listener(|this, _, _, cx| {
                this.show_advanced = !this.show_advanced;
                cx.notify();
            }))
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .child(heading(label).text_color(design::muted()))
                    .child(
                        Icon::new(if self.show_advanced {
                            AssetIcon::ChevronUp
                        } else {
                            AssetIcon::ChevronDown
                        })
                        .with_size(px(14.))
                        .text_color(design::muted()),
                    ),
            );
        let section = v_flex().w_full().gap(px(12.)).child(toggle);
        if !self.show_advanced {
            return section;
        }
        let explained = |key: &str, help: &str| (t(key), Some(ui::help(t(help))));
        let smoothing = t("library:tuningPanel.trebleSmoothing");
        let (steps, steps_help) = explained(
            "library:tuningPanel.optimizerSteps",
            "library:tuningPanel.stepsHelp",
        );
        let (rate, rate_help) = explained(
            "library:tuningPanel.sampleRate",
            "library:tuningPanel.sampleRateHelp",
        );
        section
            .child(field(
                smoothing.clone(),
                None::<Div>,
                ui::select(&self.smoothing, smoothing, running),
            ))
            .child(field(
                steps.clone(),
                steps_help,
                ui::select(&self.steps, steps, running),
            ))
            .child(field(
                rate.clone(),
                rate_help,
                ui::select(&self.sample_rate, rate, running),
            ))
    }

    fn render_generate(&self, running: bool, cx: &Context<Self>) -> Button {
        let label = t(if running {
            "library:autoEq.generatingEQ"
        } else {
            "library:tuningPanel.generateEQ"
        });
        let (ready, explanation) = if self.chosen_measurement(cx).is_none() {
            (false, "library:tuningPanel.needsMeasurement")
        } else if self.chosen_target(cx).is_none() {
            (false, "library:tuningPanel.needsTarget")
        } else {
            (true, "library:tuningPanel.destinationHelp")
        };
        ui::button("tuning-generate", label)
            .primary()
            .w_full()
            .disabled(running || !ready)
            .tooltip(t(explanation))
            .on_click(cx.listener(|this, _, window, cx| this.request_generate(window, cx)))
    }

    fn render_warnings(&self) -> Option<Div> {
        if self.warnings.is_empty() {
            return None;
        }
        Some(
            ui::card()
                .p(px(12.))
                .gap(px(4.))
                .child(heading(t("library:tuningPanel.reviewBeforeApplying")))
                .children(
                    self.warnings
                        .iter()
                        .map(|warning| small(warning.clone(), design::muted())),
                ),
        )
    }

    fn render_tuning_panel(&self, stacked: bool, cx: &Context<Self>) -> impl IntoElement {
        let running = self.running.is_some();
        let content = v_flex()
            .w_full()
            .px(px(16.))
            .py(px(14.))
            .gap(px(16.))
            .child(self.render_measurement(running, cx))
            .child(self.render_target(running, cx))
            .child(self.render_bands(running, cx))
            .child(self.render_advanced(running, cx))
            .children(self.error.clone().map(ui::error_box))
            .children(self.render_warnings());
        // Beside the graph, only the options scroll: the action stays put.
        let panel = super::inspector("tuning-inspector", stacked);
        let panel = if stacked {
            panel.child(content)
        } else {
            panel.child(
                design::v_scroll("tuning-panel-scroll")
                    .flex_1()
                    .min_h(px(0.))
                    .child(content),
            )
        };
        panel.child(
            div()
                .w_full()
                .flex_none()
                .p(px(16.))
                .child(self.render_generate(running, cx)),
        )
    }
}

/// A labeled control, with something small at the end of the label.
fn field(label: SharedString, extra: Option<impl IntoElement>, control: impl IntoElement) -> Div {
    v_flex()
        .w_full()
        .gap(px(6.))
        .child(
            h_flex()
                .w_full()
                .min_h(px(28.))
                .items_center()
                .justify_between()
                .child(heading(label))
                .children(extra),
        )
        .child(control)
}

impl Render for TuningView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.width = window.viewport_size().width;
        let cx = &*cx;
        let show_graph = self.models.settings(cx).show_graph;
        if !super::is_stacked(self.width) {
            return h_flex()
                .size_full()
                .min_h(px(0.))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .h_full()
                        .pl(px(20.))
                        .pr(px(20.))
                        .pb(px(12.))
                        .when(show_graph, |view| view.child(self.render_graph(cx))),
                )
                .child(self.render_tuning_panel(false, cx))
                .into_any_element();
        }
        design::v_scroll("tuning-compact-scroll")
            .size_full()
            .min_h(px(0.))
            .px(px(16.))
            .pb(px(16.))
            .gap(px(12.))
            .when(show_graph, |view| {
                view.child(
                    div()
                        .w_full()
                        .h(px(280.))
                        .flex_none()
                        .child(self.render_graph(cx)),
                )
            })
            .child(self.render_tuning_panel(true, cx))
            .into_any_element()
    }
}
