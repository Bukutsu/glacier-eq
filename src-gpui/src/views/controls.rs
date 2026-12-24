// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! DAC settings beyond EQ. Every family is drawn from the same table: what a
//! control is called and which options or range it has.

use std::collections::HashMap;

use glacier_app::controls::{Caution, ControlId, melody_presets};
use glacier_core::device::dawn_pro::volume_code;
use glacier_core::device::families::cayin::Ru3Control as Cayin;
use glacier_core::device::families::fiio::ja11::Ja11Control as Ja11;
use glacier_core::device::{Controls, DacFilterMode};
use gpui_kit::assets::IconName as AssetIcon;
use gpui_kit::base::Disableable as _;
use gpui_kit::component::{
    h_flex,
    select::SelectEvent,
    slider::{Slider, SliderEvent, SliderState},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::filter_response::FilterResponse;
use crate::design::{self, TYPE_LABEL};
use crate::i18n::{t, tr};
use crate::models::{Connected, Models};
use crate::ui::{self, Choice, Choices, Confirm, icon_button, info_block, small};

enum Kind {
    Options(Vec<Choice<i32>>),
    Segments(Vec<Choice<i32>>),
    Range,
}

struct Spec {
    title: SharedString,
    description: SharedString,
    kind: Kind,
}

fn options(keys: &[&str]) -> Vec<Choice<i32>> {
    (0..)
        .zip(keys)
        .map(|(value, key)| Choice::new(t(key), value))
        .collect()
}

/// Options whose keys only differ in the last part.
fn options_in(prefix: &str, names: &[&str]) -> Vec<Choice<i32>> {
    (0..)
        .zip(names)
        .map(|(value, name)| Choice::new(t(&format!("{prefix}.{name}")), value))
        .collect()
}

fn low_high(low: &str, high: &str) -> Kind {
    Kind::Segments(options(&[low, high]))
}

fn spec(id: ControlId, family: Controls) -> Spec {
    let dawn = family == Controls::DawnPro;
    let (title, description, kind) = match id {
        ControlId::ReconstructionFilter if dawn => (
            "device:dawnProControls.reconstructionFilter",
            "device:dawnProControls.filterDescription",
            Kind::Options(options(&[
                "device:dawnProControls.fastRollOffLowLatency",
                "device:dawnProControls.fastRollOffPhaseCompensated",
                "device:dawnProControls.slowRollOffLowLatency",
                "device:dawnProControls.slowRollOffPhaseCompensated",
                "device:dawnProControls.nonOversampling",
            ])),
        ),
        ControlId::ReconstructionFilter => (
            "device:deviceView.reconstructionFilter",
            "device:deviceView.filterDescription",
            Kind::Options(options(&[
                "device:deviceView.filterFastLowLatency",
                "device:deviceView.filterFastPhaseCompensated",
                "device:deviceView.filterSlowLowLatency",
                "device:deviceView.filterSlowPhaseCompensated",
                "device:deviceView.filterNonOversampling",
            ])),
        ),
        ControlId::AmpMode => (
            "device:deviceView.amplifier",
            "device:deviceView.amplifierDescription",
            low_high("device:deviceView.classH", "device:deviceView.classAb"),
        ),
        ControlId::Gain if dawn => (
            "device:dawnProControls.gain",
            "device:dawnProControls.gainDescription",
            low_high("device:dawnProControls.low", "device:dawnProControls.high"),
        ),
        ControlId::Gain => (
            "device:deviceView.gain",
            "device:deviceView.gainDescription",
            low_high("device:deviceView.low", "device:deviceView.high"),
        ),
        ControlId::Balance => (
            "device:deviceView.channelBalance",
            "device:deviceView.balanceDescription",
            Kind::Range,
        ),
        ControlId::MicVolume => (
            "device:deviceView.microphoneSidetone",
            "device:deviceView.sidetoneDescription",
            Kind::Range,
        ),
        ControlId::DawnVolume => (
            "device:dawnProControls.dacVolume",
            "device:dawnProControls.volumeDescription",
            Kind::Range,
        ),
        ControlId::DawnLed => (
            "device:dawnProControls.indicatorLed",
            "device:dawnProControls.ledDescription",
            Kind::Options(options(&[
                "device:dawnProControls.on",
                "device:dawnProControls.temporarilyOff",
                "device:dawnProControls.off",
            ])),
        ),
        ControlId::MelodyPreset => {
            let names = [
                "jazz", "pop", "rock", "dance", "rb", "classic", "hiphop", "user1", "user2",
                "user3", "off",
            ];
            let presets = options_in("device:melodyControls.presets", &names)
                .into_iter()
                .zip(melody_presets())
                .map(|(choice, preset)| Choice::new(choice.label, preset))
                .collect();
            (
                "device:melodyControls.eqPreset",
                "device:melodyControls.presetDescription",
                Kind::Options(presets),
            )
        }
        ControlId::Ja11(Ja11::Microphone) => (
            "device:ja11Controls.inlineMicrophone",
            "device:ja11Controls.mayBrieflyDisconnect",
            low_high("device:dawnProControls.off", "device:dawnProControls.on"),
        ),
        ControlId::Ja11(Ja11::Uac) => (
            "device:ja11Controls.usbAudioMode",
            "device:ja11Controls.mayBrieflyDisconnect",
            low_high("device:cayinControls.uac1", "device:cayinControls.uac2"),
        ),
        ControlId::Ja11(Ja11::Volume) => (
            "device:ja11Controls.outputVolume",
            "device:ja11Controls.deviceOutputLevel",
            Kind::Range,
        ),
        ControlId::Cayin(control) => cayin_spec(control),
    };
    Spec {
        title: t(title),
        description: if description.is_empty() {
            SharedString::default()
        } else {
            t(description)
        },
        kind,
    }
}

fn cayin_spec(control: Cayin) -> (&'static str, &'static str, Kind) {
    match control {
        Cayin::EqMode => (
            "device:cayinControls.eqMode",
            "device:cayinControls.eqModeDescription",
            Kind::Options(options_in(
                "device:cayinControls.eqModes",
                &[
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
                ],
            )),
        ),
        Cayin::Volume => ("device:cayinControls.volume", "", Kind::Range),
        Cayin::WorkMode => (
            "device:cayinControls.workMode",
            "device:cayinControls.workModeDescription",
            low_high("device:cayinControls.std", "device:cayinControls.hyp"),
        ),
        Cayin::OutputMode => (
            "device:cayinControls.outputMode",
            "device:cayinControls.outputModeDescription",
            low_high("device:cayinControls.po", "device:cayinControls.lo"),
        ),
        Cayin::Gain => (
            "device:cayinControls.gain",
            "device:deviceView.gainDescription",
            low_high(
                "device:cayinControls.gainLow",
                "device:cayinControls.gainHigh",
            ),
        ),
        Cayin::Balance => ("device:cayinControls.balance", "", Kind::Range),
        Cayin::Filter => (
            "device:cayinControls.filter",
            "",
            Kind::Options(options_in(
                "device:cayinControls.filters",
                &[
                    "minPhase",
                    "linApodizingFast",
                    "linFast",
                    "linFastLowRipple",
                    "linSlow",
                    "minFast",
                    "minSlow",
                    "minLowDispersion",
                ],
            )),
        ),
        Cayin::Brightness => ("device:cayinControls.brightness", "", Kind::Range),
        Cayin::AutoOff => {
            let seconds = (0..6).map(|step| {
                let seconds = ((step + 1) * 10).to_string();
                let label = tr("device:cayinControls.seconds", &[("seconds", &seconds)]);
                Choice::new(label, step)
            });
            let never = Choice::new(t("device:cayinControls.never"), 6);
            (
                "device:cayinControls.autoOff",
                "",
                Kind::Options(seconds.chain([never]).collect()),
            )
        }
        Cayin::Theme => (
            "device:cayinControls.theme",
            "",
            // The DAC has no theme 1.
            Kind::Segments(vec![
                Choice::new(t("device:cayinControls.theme1"), 0),
                Choice::new(t("device:cayinControls.theme2"), 2),
            ]),
        ),
        Cayin::Uac => (
            "device:cayinControls.usbAudioMode",
            "device:cayinControls.usbAudioModeDescription",
            low_high("device:cayinControls.uac1", "device:cayinControls.uac2"),
        ),
    }
}

fn describe_value(id: ControlId, value: i32) -> SharedString {
    let sided = |left: &str, right: &str, name: &str| {
        let key = if value < 0 { left } else { right };
        tr(key, &[(name, &value.abs().to_string())])
    };
    match id {
        ControlId::Balance if value == 0 => t("device:deviceView.balanceCenter"),
        ControlId::Balance => sided(
            "device:deviceView.balanceLeft",
            "device:deviceView.balanceRight",
            "balance",
        ),
        ControlId::Cayin(Cayin::Balance) if value != 0 => sided(
            "device:cayinControls.balanceLeft",
            "device:cayinControls.balanceRight",
            "value",
        ),
        ControlId::MicVolume => format!("{value:+} dB").into(),
        ControlId::DawnVolume | ControlId::Ja11(Ja11::Volume) => format!("{value} / 60").into(),
        _ => value.to_string().into(),
    }
}

fn caution(id: ControlId, current: Option<i32>, target: i32) -> Option<Confirm> {
    let caution = id.caution(current, target)?;
    let (value, target) = (current.unwrap_or(0).to_string(), target.to_string());
    let levels = [("value", value.as_str()), ("target", target.as_str())];
    let (title, message, action) = match (caution, id) {
        (Caution::MuchLouder, ControlId::Ja11(_)) => (
            t("device:ja11Controls.increaseOutputVolume"),
            tr("device:ja11Controls.increaseVolumeConfirmation", &levels),
            t("device:ja11Controls.increaseVolume"),
        ),
        (Caution::MuchLouder, _) => (
            t("device:cayinControls.volumeConfirmTitle"),
            tr("device:cayinControls.volumeConfirm", &levels),
            t("device:cayinControls.apply"),
        ),
        (Caution::Disruptive, ControlId::Cayin(Cayin::OutputMode)) => (
            t("device:cayinControls.outputModeConfirmTitle"),
            t("device:cayinControls.outputModeConfirm"),
            t("device:cayinControls.apply"),
        ),
        (Caution::Disruptive, _) => (
            t("device:cayinControls.uacConfirmTitle"),
            t("device:cayinControls.uacConfirm"),
            t("device:cayinControls.apply"),
        ),
    };
    Some(Confirm {
        title,
        message,
        action,
        danger: false,
    })
}

enum Widget {
    Select(Entity<Choices<i32>>),
    Slider(Entity<SliderState>),
    Segments,
}

pub struct ControlsView {
    models: Models,
    session: Option<u64>,
    widgets: HashMap<ControlId, (Widget, Option<Subscription>)>,
    /// A slider being dragged shows where it would end up.
    dragging: Option<(ControlId, i32)>,
    built_language: String,
    filter_response: Entity<FilterResponse>,
    _dac: Subscription,
}

impl ControlsView {
    pub fn new(models: Models, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut view = Self {
            _dac: cx.observe_in(&models.dac, window, |this, _, window, cx| {
                this.sync(window, cx);
                cx.notify();
            }),
            models,
            session: None,
            widgets: HashMap::new(),
            dragging: None,
            built_language: String::new(),
            filter_response: cx.new(|_| FilterResponse::default()),
        };
        view.sync(window, cx);
        view
    }

    /// Shows the DAC's values in the widgets, after making new ones for a new
    /// DAC.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dac = self.models.dac(cx);
        let Some(connected) = dac.connected() else {
            self.session = None;
            self.widgets.clear();
            return;
        };
        let Some(family) = connected.family() else {
            return;
        };
        let session = dac.session_id();
        let values = connected.controls.values.clone();
        let language = crate::i18n::language();
        if self.session.replace(session) != Some(session) || self.built_language != language {
            self.built_language = language;
            self.dragging = None;
            self.widgets = ControlId::all(family)
                .into_iter()
                .map(|id| (id, Self::widget(id, family, window, cx)))
                .collect();
        }
        for (id, (widget, _)) in &self.widgets {
            let value = values.get(id).copied();
            match widget {
                Widget::Select(select) => select.update(cx, |select, cx| match value {
                    Some(value) => select.set_selected_value(&value, window, cx),
                    None => select.set_selected_index(None, window, cx),
                }),
                Widget::Slider(slider) if self.dragging.is_none() => {
                    let position = value.unwrap_or(id.range().0) as f32;
                    slider.update(cx, |slider, cx| slider.set_value(position, window, cx));
                }
                Widget::Slider(_) | Widget::Segments => {}
            }
        }
    }

    fn widget(
        id: ControlId,
        family: Controls,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Widget, Option<Subscription>) {
        match spec(id, family).kind {
            Kind::Segments(_) => (Widget::Segments, None),
            Kind::Options(options) => {
                let select = ui::choices(options, None, window, cx);
                let events = cx.subscribe_in(&select, window, move |this, _, event, window, cx| {
                    if let SelectEvent::Confirm(Some(value)) = event {
                        this.change(id, *value, window, cx);
                    }
                });
                (Widget::Select(select), Some(events))
            }
            Kind::Range => {
                let (min, max) = id.range();
                let slider =
                    cx.new(|_| SliderState::new().min(min as f32).max(max as f32).step(1.0));
                let events =
                    cx.subscribe_in(
                        &slider,
                        window,
                        move |this, _, event, window, cx| match event {
                            SliderEvent::Change(value) => {
                                this.dragging = Some((id, value.start().round() as i32));
                                cx.notify();
                            }
                            SliderEvent::Release(value) => {
                                this.dragging = None;
                                this.change(id, value.start().round() as i32, window, cx);
                            }
                        },
                    );
                (Widget::Slider(slider), Some(events))
            }
        }
    }

    fn change(&mut self, id: ControlId, value: i32, window: &mut Window, cx: &mut Context<Self>) {
        let dac = self.models.dac(cx);
        let Some(connected) = dac.connected() else {
            return;
        };
        let current = connected.controls.values.get(&id).copied();
        if dac.is_busy() || current == Some(value) {
            return self.sync(window, cx);
        }
        let apply = move |models: &Models, _: &mut Window, cx: &mut App| {
            models
                .dac
                .update(cx, |dac, cx| dac.set_control(id, value, cx));
        };
        let unsaved_bank = id == ControlId::MelodyPreset && dac.has_unsaved_eq(cx);
        let question = match connected.bank.filter(|_| unsaved_bank) {
            Some(bank) => {
                let number = connected.bank_number(bank).to_string();
                Some(Confirm {
                    title: t("device:melodyBanks.discardTitle"),
                    message: tr("device:melodyBanks.discardMessage", &[("number", &number)]),
                    action: t("device:melodyBanks.discardAction"),
                    danger: true,
                })
            }
            None => caution(id, current, value),
        };
        match question {
            Some(question) => {
                // Until the user agrees, show what the DAC has.
                self.sync(window, cx);
                super::actions::ask_about_dac(question, &self.models, window, cx, apply);
            }
            None => apply(&self.models, window, cx),
        }
    }

    fn render_control(
        &self,
        id: ControlId,
        connected: &Connected,
        busy: bool,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let family = connected.family()?;
        let (widget, _) = self.widgets.get(&id)?;
        let spec = spec(id, family);
        let value = connected.controls.values.get(&id).copied();
        let error = connected.controls.errors.get(&id);
        let unknown = value.is_none() && id.is_readable();
        let description = match error {
            Some(error) => error.clone().into(),
            None if unknown => t("device:cayinControls.notLoaded"),
            None => spec.description,
        };
        let info = info_block(spec.title.clone(), description, error.is_some());
        let disabled = busy || unknown;
        let row = h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap(px(16.))
            .min_h(px(52.))
            .px(px(16.))
            .py(px(8.));
        Some(match (widget, spec.kind) {
            (Widget::Select(select), _) => row.child(info).child(
                div()
                    .w(px(240.))
                    .flex_none()
                    .child(ui::select(select, spec.title, disabled)),
            ),
            (Widget::Segments, Kind::Segments(options)) => {
                let view = cx.entity().downgrade();
                let change = move |value, window: &mut Window, cx: &mut App| {
                    let _ = view.update(cx, |this, cx| this.change(id, value, window, cx));
                };
                let index = ControlId::all(family).iter().position(|other| *other == id);
                let name = ElementId::from(("control", index.unwrap_or(0)));
                row.child(info).child(div().id(name).child(ui::segmented(
                    "control-options",
                    options,
                    value,
                    disabled,
                    change,
                )))
            }
            (Widget::Slider(slider), _) => {
                let shown = self
                    .dragging
                    .and_then(|(dragged, value)| (dragged == id).then_some(value))
                    .or(value);
                let text = shown.map(|value| {
                    div()
                        .text_size(px(TYPE_LABEL))
                        .text_color(design::text())
                        .child(describe_value(id, value))
                });
                let code = shown.filter(|_| id == ControlId::DawnVolume).map(|step| {
                    let code = format!("{:02X}", volume_code(step as u8).unwrap_or(0));
                    small(
                        tr("device:dawnProControls.attenuationCode", &[("code", &code)]),
                        design::muted(),
                    )
                });
                v_flex()
                    .w_full()
                    .gap(px(6.))
                    .px(px(16.))
                    .py(px(12.))
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap(px(12.))
                            .child(info)
                            .children(text),
                    )
                    .child(
                        Slider::new(slider)
                            .disabled(disabled)
                            .accessibility_label(spec.title),
                    )
                    .children(code)
            }
            (Widget::Segments, _) => return None,
        })
    }
}

impl Render for ControlsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mode = self.models.dac(cx).connected().and_then(|connected| {
            let filter = connected
                .controls
                .values
                .get(&ControlId::ReconstructionFilter)?;
            DacFilterMode::ALL.get(*filter as usize).copied()
        });
        self.filter_response
            .update(cx, |response, _| response.set_mode(mode));
        let cx = &*cx;
        let dac = self.models.dac(cx);
        let Some((connected, family)) = dac.connected().and_then(|c| Some((c, c.family()?))) else {
            return div();
        };
        let busy = dac.is_busy();
        let refresh = icon_button(
            "controls-refresh",
            AssetIcon::RotateCw,
            t("device:cayinControls.refresh"),
        )
        .disabled(busy)
        .on_click(cx.listener(|this, _, _, cx| {
            this.models
                .dac
                .update(cx, |dac, cx| dac.refresh_controls(cx));
        }));
        let header = h_flex()
            .w_full()
            .items_center()
            .gap(px(12.))
            .child(
                small(
                    t(if connected.is_emulated() {
                        "device:deviceView.simulatedControlsDescription"
                    } else {
                        "device:cayinControls.changesApplyImmediately"
                    }),
                    design::muted(),
                )
                .flex_1()
                .min_w(px(0.)),
            )
            .child(refresh);
        let mut card = ui::card();
        for (index, id) in ControlId::all(family).into_iter().enumerate() {
            let Some(control) = self.render_control(id, connected, busy, cx) else {
                continue;
            };
            card = card.child(control.when(index > 0, |control| {
                control.border_t_1().border_color(design::border())
            }));
            if id == ControlId::ReconstructionFilter {
                card = card.child(self.filter_response.clone());
            }
        }
        v_flex()
            .w_full()
            .gap(px(12.))
            .child(header)
            .children(connected.problem.clone().map(ui::error_box))
            .child(card)
    }
}
