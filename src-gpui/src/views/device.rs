// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! The Device tab: what is connected, its sound controls, and maintenance.

use glacier_app::controls::ControlId;
use glacier_core::device::{Controls, DacFilterMode};
use gpui_kit::assets::IconName as AssetIcon;
use gpui_kit::base::Selectable as _;
use gpui_kit::component::{
    Icon, Sizable as _, StyledExt as _,
    button::{Button, ButtonVariants},
    h_flex,
    select::SelectEvent,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::actions;
use super::choose_device::{self, ChooseDevice};
use super::controls::ControlsView;
use crate::design::{self, TYPE_BODY, TYPE_LABEL, TYPE_SMALL};
use crate::i18n::{t, tr};
use crate::models::Models;
use crate::ui::{
    self, Choice, Choices, Confirm, Notice, heading, labeled_button, setting_row, small,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Section {
    #[default]
    Overview,
    Controls,
    Maintenance,
}

impl Section {
    const ALL: [Self; 3] = [Self::Overview, Self::Controls, Self::Maintenance];

    fn label(self) -> SharedString {
        t(match self {
            Self::Overview => "shell:sections.overview.label",
            Self::Controls => "shell:sections.controls.label",
            Self::Maintenance => "shell:sections.maintenance.label",
        })
    }

    fn icon(self) -> AssetIcon {
        match self {
            Self::Overview => AssetIcon::Cpu,
            Self::Controls => AssetIcon::SlidersVertical,
            Self::Maintenance => AssetIcon::Wrench,
        }
    }
}

fn signed_range_number(value: f64) -> String {
    let abs = if value.fract() == 0.0 {
        format!("{}", value.abs() as i64)
    } else {
        format!("{}", value.abs())
    };
    if value < 0.0 {
        format!("\u{2212}{abs}")
    } else if value > 0.0 {
        format!("+{abs}")
    } else {
        "0".to_string()
    }
}

pub struct DeviceView {
    models: Models,
    section: Section,
    controls: Entity<ControlsView>,
    preview: Entity<Choices<String>>,
    width: Pixels,
    _subscriptions: Vec<Subscription>,
}

impl DeviceView {
    pub fn new(models: Models, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let preview = ui::choices(
            emulated_choices(&models, cx),
            models
                .dac(cx)
                .connected()
                .filter(|c| c.is_emulated())
                .map(|c| c.device.path.clone())
                .as_ref(),
            window,
            cx,
        );
        let subscriptions = vec![
            cx.observe_in(&models.dac, window, |this, _, window, cx| {
                this.sync_preview(window, cx);
                cx.notify();
            }),
            cx.observe_in(&models.settings, window, |this, _, window, cx| {
                this.sync_preview(window, cx);
                cx.notify();
            }),
            cx.subscribe_in(&preview, window, |this, _, event, window, cx| {
                if let SelectEvent::Confirm(Some(path)) = event {
                    let path = path.clone();
                    if let Some(device) = glacier_platform::dac::emulated::devices()
                        .into_iter()
                        .find(|device| device.path == path)
                    {
                        choose_device::connect(device, &this.models, window, cx);
                    }
                }
            }),
        ];
        Self {
            controls: cx.new(|cx| ControlsView::new(models.clone(), window, cx)),
            models,
            section: Section::Overview,
            preview,
            width: window.viewport_size().width,
            _subscriptions: subscriptions,
        }
    }

    fn sync_preview(&self, window: &mut Window, cx: &mut Context<Self>) {
        let selected = self
            .models
            .dac(cx)
            .connected()
            .filter(|c| c.is_emulated())
            .map(|c| c.device.path.clone());
        ui::set_choices(
            &self.preview,
            emulated_choices(&self.models, cx),
            selected.as_ref(),
            window,
            cx,
        );
    }

    fn connected(&self, cx: &App) -> bool {
        self.models.dac(cx).connected().is_some()
    }

    fn select_section(&mut self, section: Section, cx: &mut Context<Self>) {
        self.section = section;
        if section == Section::Controls {
            self.models
                .dac
                .update(cx, |dac, cx| dac.refresh_controls(cx));
        }
        cx.notify();
    }

    fn render_nav(&self, compact: bool, cx: &Context<Self>) -> Div {
        let items = Section::ALL
            .into_iter()
            .enumerate()
            .map(|(index, section)| {
                let active = self.section == section;
                let color = if active {
                    design::text()
                } else {
                    design::muted()
                };
                Button::new(("device-nav", index))
                    .ghost()
                    .selected(active)
                    .h(px(38.))
                    .px(px(8.))
                    .when(!compact, |button| button.w_full())
                    .when(compact, |button| button.flex_1())
                    .rounded(px(6.))
                    .accessibility_label(section.label())
                    .on_click(cx.listener(move |this, _, _, cx| this.select_section(section, cx)))
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                Icon::new(section.icon())
                                    .with_size(px(16.))
                                    .text_color(color),
                            )
                            .child(
                                div()
                                    .text_size(px(TYPE_LABEL))
                                    .font_weight(if active {
                                        FontWeight(600.)
                                    } else {
                                        FontWeight(400.)
                                    })
                                    .text_color(color)
                                    .child(section.label()),
                            ),
                    )
            });
        if compact {
            h_flex().w_full().gap(px(4.)).children(items)
        } else {
            v_flex().w(px(184.)).flex_none().gap(px(4.)).children(items)
        }
    }

    fn render_summary(&self, cx: &Context<Self>) -> Div {
        let dac = self.models.dac(cx);
        let connected = dac.connected();
        let muted = design::muted();
        let foreground = design::text();
        let (title, description, badge_color, badge) = match connected {
            Some(connected) => {
                let description = if !connected.has_eq() {
                    t("device:deviceView.noHardwareEq")
                } else {
                    let rate = connected.device.profile.caps.dsp_sample_rate;
                    let khz = if (rate % 1000.0).abs() < 0.5 {
                        format!("{}", (rate / 1000.0) as i64)
                    } else {
                        format!("{:.1}", rate / 1000.0)
                    };
                    tr(
                        "device:deviceView.bandSummary",
                        &[
                            (
                                "count",
                                &connected.device.profile.caps.num_bands.to_string(),
                            ),
                            ("rate", &khz),
                        ],
                    )
                };
                (
                    SharedString::from(connected.device.profile.name),
                    description,
                    if connected.is_emulated() {
                        design::yellow()
                    } else {
                        design::green()
                    },
                    t(if connected.is_emulated() {
                        "device:deviceView.simulation"
                    } else {
                        "device:deviceView.connected"
                    }),
                )
            }
            None => (
                t("device:deviceView.offlineEditor"),
                t("device:deviceView.offlineDescription"),
                muted,
                t("device:deviceView.offline"),
            ),
        };
        let summary = connected.and_then(|connected| {
            let values = &connected.controls.values;
            let gain = values.get(&ControlId::Gain).copied();
            let filter = values
                .get(&ControlId::ReconstructionFilter)
                .and_then(|index| DacFilterMode::ALL.get(*index as usize).copied());
            match connected.family() {
                Some(Controls::Ja11) => Some(t("device:deviceView.microphoneUsbAudioVolume")),
                Some(Controls::Cayin) => Some(t("device:deviceView.cayinSummary")),
                Some(Controls::Melody) => Some(t("device:deviceView.eqPresetSummary")),
                Some(Controls::DawnPro) => Some(t("device:deviceView.volumeGainFilterLed")),
                Some(Controls::Walkplay) => filter.map(|filter| {
                    let key = if gain == Some(1) {
                        "device:deviceView.highGainSummary"
                    } else {
                        "device:deviceView.lowGainSummary"
                    };
                    tr(key, &[("mode", filter.name())])
                }),
                None => None,
            }
        });
        let badge = h_flex()
            .items_center()
            .gap(px(6.))
            .rounded(px(6.))
            .border_1()
            .border_color(design::input_border())
            .px(px(8.))
            .py(px(2.))
            .text_size(px(TYPE_SMALL))
            .font_medium()
            .text_color(muted)
            .child(div().size(px(6.)).rounded_full().bg(badge_color))
            .child(badge);
        let mut actions_row = h_flex().flex_none().items_center().gap(px(8.));
        if connected.is_some() {
            actions_row = actions_row
                .child(
                    labeled_button(
                        "device-disconnect",
                        AssetIcon::Unlink,
                        t("device:deviceView.disconnect"),
                    )
                    .ghost()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.models.dac.update(cx, |dac, cx| dac.disconnect(cx));
                    })),
                )
                .child(
                    labeled_button(
                        "device-change",
                        AssetIcon::ArrowLeftRight,
                        t("device:deviceView.changeDevice"),
                    )
                    .secondary()
                    .on_click(cx.listener(|this, _, window, cx| {
                        ChooseDevice::open(&this.models, window, cx);
                    })),
                );
        } else {
            actions_row = actions_row.child(
                labeled_button(
                    "device-connect-dac",
                    AssetIcon::Link,
                    t("device:deviceView.connectDac"),
                )
                .primary()
                .on_click(cx.listener(|this, _, window, cx| {
                    ChooseDevice::open(&this.models, window, cx);
                })),
            );
            if cfg!(debug_assertions) {
                actions_row = actions_row.child(
                    ui::button(
                        "device-connect-simulated",
                        t("device:deviceView.connectSimulatedDac"),
                    )
                    .secondary()
                    .on_click(cx.listener(|this, _, window, cx| {
                        if let Some(device) = glacier_platform::dac::emulated::devices()
                            .into_iter()
                            .next()
                        {
                            choose_device::connect(device, &this.models, window, cx);
                        }
                    })),
                );
            }
        }
        ui::card()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(16.))
            .p(px(16.))
            .child(
                v_flex()
                    .flex_1()
                    .min_w(px(0.))
                    .gap(px(4.))
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .min_w(px(0.))
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .text_size(px(TYPE_BODY))
                                    .font_semibold()
                                    .line_height(relative(1.4))
                                    .text_color(foreground)
                                    .child(title),
                            )
                            .child(badge),
                    )
                    .child(small(description, muted).max_w(px(360.)))
                    .children(summary.map(|line| small(line, muted).max_w(px(360.)))),
            )
            .child(actions_row)
    }

    fn render_overview(&self, cx: &Context<Self>) -> Div {
        let dac = self.models.dac(cx);
        let connected = dac.connected();
        let caps = connected
            .map(|connected| connected.device.profile.caps.clone())
            .unwrap_or_else(|| self.models.doc(cx).target().caps.clone());
        let spec = connected.and_then(|connected| connected.device.profile.spec);
        let mut rows: Vec<(SharedString, SharedString)> = Vec::new();
        if connected.is_some()
            && let Some(spec) = spec
        {
            rows.push((t("device:deviceView.chip"), spec.chip.into()));
        }
        if connected.is_some_and(|connected| !connected.has_eq()) {
            rows.push((
                t("device:deviceView.hardwareEq"),
                t("device:deviceView.none"),
            ));
        } else {
            rows.push((
                t("device:deviceView.dspSampleRate"),
                format!("{} kHz", (caps.dsp_sample_rate / 1000.0).round() as i64).into(),
            ));
            rows.push((
                t("device:deviceView.eqBands"),
                caps.num_bands.to_string().into(),
            ));
            rows.push((
                t("device:deviceView.bandGain"),
                tr(
                    "device:deviceView.bandGainRange",
                    &[
                        ("min", &signed_range_number(caps.band_gain_range.0)),
                        ("max", &signed_range_number(caps.band_gain_range.1)),
                    ],
                ),
            ));
        }
        if connected.is_some()
            && let Some(spec) = spec
        {
            rows.push((t("device:deviceView.outputs"), spec.outputs.into()));
            if let Some(power) = spec.max_power {
                rows.push((t("device:deviceView.outputPower"), power.into()));
            }
            if let Some(decoding) = spec.decoding {
                rows.push((t("device:deviceView.decoding"), decoding.into()));
            }
        }
        if let Some(connected) = connected {
            if let Some(firmware) = &connected.firmware {
                rows.push((t("device:deviceView.firmware"), firmware.clone().into()));
            }
            rows.push((
                t("device:deviceView.usbManufacturer"),
                connected.device.manufacturer.clone().into(),
            ));
            rows.push((
                t("device:deviceView.usbProduct"),
                connected.device.product_string.clone().into(),
            ));
            rows.push((
                t("device:deviceView.usbId"),
                format!(
                    "{:04X}:{:04X}",
                    connected.device.vendor_id, connected.device.product_id
                )
                .into(),
            ));
        }
        let count = rows.len();
        let list =
            rows.into_iter()
                .enumerate()
                .fold(ui::card(), |list, (index, (label, value))| {
                    list.child(
                        h_flex()
                            .w_full()
                            .items_baseline()
                            .gap(px(16.))
                            .py(px(12.))
                            .px(px(16.))
                            .text_size(px(TYPE_LABEL))
                            .line_height(relative(1.5))
                            .when(index + 1 < count, |row| {
                                row.border_b_1().border_color(design::border_medium())
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .flex_basis(px(0.))
                                    .min_w(px(0.))
                                    .text_color(design::muted())
                                    .child(label),
                            )
                            .child(
                                div()
                                    .flex_basis(px(0.))
                                    .flex_grow(1.5)
                                    .flex_shrink(1.)
                                    .min_w(px(0.))
                                    .text_align(TextAlign::Right)
                                    .text_color(design::text())
                                    .child(value),
                            ),
                    )
                });
        let note = t(if connected.is_some() {
            "device:deviceView.connectedSpecsNote"
        } else {
            "device:deviceView.offlineSpecsNote"
        });
        v_flex()
            .w_full()
            .child(list)
            .child(small(note, design::muted()).pt(px(12.)))
    }

    fn empty_card(
        icon: AssetIcon,
        title: SharedString,
        description: SharedString,
        action: Option<SharedString>,
        cx: &Context<Self>,
    ) -> Div {
        let mut card = v_flex()
            .w_full()
            .items_center()
            .gap(px(8.))
            .rounded(px(10.))
            .border_1()
            .border_color(design::border())
            .bg(design::card())
            .p(px(24.))
            .child(
                Icon::new(icon)
                    .with_size(px(40.))
                    .text_color(design::muted()),
            )
            .child(
                div()
                    .text_size(px(TYPE_BODY))
                    .font_semibold()
                    .text_color(design::text())
                    .child(title),
            )
            .child(
                small(description, design::muted())
                    .max_w(px(360.))
                    .text_align(TextAlign::Center),
            );
        if let Some(label) = action {
            card = card.child(
                labeled_button("device-empty-connect", AssetIcon::Link, label)
                    .primary()
                    .on_click(cx.listener(|this, _, window, cx| {
                        ChooseDevice::open(&this.models, window, cx);
                    })),
            );
        }
        card
    }

    fn render_controls(&self, cx: &Context<Self>) -> AnyElement {
        let Some(connected) = self.models.dac(cx).connected() else {
            return Self::empty_card(
                AssetIcon::SlidersVertical,
                t("device:deviceView.deviceNotConnected"),
                t("device:deviceView.connectForControls"),
                Some(t("device:deviceView.connectDac")),
                cx,
            )
            .into_any_element();
        };
        match connected.family() {
            Some(_) => self.controls.clone().into_any_element(),
            None if connected.is_emulated() => Self::empty_card(
                AssetIcon::SlidersVertical,
                t("device:deviceView.simulationMode"),
                t("device:deviceView.unsupportedSimulationDescription"),
                None,
                cx,
            )
            .into_any_element(),
            None => Self::empty_card(
                AssetIcon::SlidersVertical,
                t("device:deviceView.controlsUnavailable"),
                t("device:deviceView.unsupportedControlsDescription"),
                None,
                cx,
            )
            .into_any_element(),
        }
    }

    fn reset_eq(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dac = self.models.dac(cx);
        let Some(connected) = dac.connected().filter(|c| c.has_eq()) else {
            return;
        };
        let mut message = t("device:resetDeviceEq.confirmation");
        if !connected.banks().is_empty() {
            let Some(bank) = connected.bank else {
                Notice::error(t("device:melodyBanks.chooseFirst")).show(window, cx);
                return;
            };
            let (number, bands) = (
                connected.bank_number(bank).to_string(),
                connected.device.profile.caps.num_bands.to_string(),
            );
            message = tr(
                "device:melodyControls.resetConfirmation",
                &[("slot", &number), ("bands", &bands)],
            );
        }
        let question = Confirm {
            title: t("device:resetDeviceEq.resetDeviceEq"),
            message,
            action: t("device:resetDeviceEq.reset"),
            danger: true,
        };
        actions::ask_about_dac(
            question,
            &self.models.clone(),
            window,
            cx,
            |models, _, cx| {
                models.dac.update(cx, |dac, cx| dac.reset_eq(cx));
            },
        );
    }

    fn ask_reset_controls(&mut self, factory: bool, window: &mut Window, cx: &mut Context<Self>) {
        let cayin = self
            .models
            .dac(cx)
            .connected()
            .is_some_and(|c| c.family() == Some(Controls::Cayin));
        let question = if factory {
            Confirm {
                title: t("device:deviceView.factoryResetTitle"),
                message: t(if cayin {
                    "device:cayinControls.factoryResetConfirmation"
                } else {
                    "device:deviceView.factoryResetConfirmation"
                }),
                action: t("device:deviceView.factoryReset"),
                danger: true,
            }
        } else {
            Confirm {
                title: t("device:deviceView.resetControlsTitle"),
                message: t(if cayin {
                    "device:cayinControls.resetControlsConfirmation"
                } else {
                    "device:deviceView.resetControlsConfirmation"
                }),
                action: t("device:deviceView.resetControls"),
                danger: false,
            }
        };
        actions::ask_about_dac(
            question,
            &self.models.clone(),
            window,
            cx,
            move |models, _, cx| {
                models.dac.update(cx, |dac, cx| {
                    if factory {
                        dac.factory_reset(cx);
                    } else {
                        dac.reset_controls(cx);
                    }
                });
            },
        );
    }

    fn render_maintenance(&self, cx: &Context<Self>) -> AnyElement {
        let Some(connected) = self.models.dac(cx).connected() else {
            return Self::empty_card(
                AssetIcon::Wrench,
                t("device:deviceView.deviceNotConnected"),
                t("device:deviceView.connectForMaintenance"),
                Some(t("device:deviceView.connectDac")),
                cx,
            )
            .into_any_element();
        };
        let has_controls = matches!(
            connected.family(),
            Some(Controls::Walkplay | Controls::Cayin)
        );
        if !connected.has_eq() && !has_controls {
            return small(t("device:deviceView.noMaintenanceActions"), design::muted())
                .into_any_element();
        }
        let mut card = ui::card();
        if connected.has_eq() {
            let button = ui::button("reset-eq", t("device:deviceView.resetEq"))
                .secondary()
                .on_click(cx.listener(|this, _, window, cx| this.reset_eq(window, cx)));
            card = card.child(setting_row(
                t("device:deviceView.resetDeviceEq"),
                t("device:deviceView.resetEqDescription"),
                button,
                !has_controls,
            ));
        }
        if has_controls {
            let controls_button =
                ui::button("reset-controls", t("device:deviceView.resetControls"))
                    .secondary()
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.ask_reset_controls(false, window, cx)
                    }));
            let factory_button = ui::button("factory-reset", t("device:deviceView.factoryReset"))
                .danger()
                .on_click(
                    cx.listener(|this, _, window, cx| this.ask_reset_controls(true, window, cx)),
                );
            card = card
                .child(setting_row(
                    t("device:deviceView.resetDeviceControls"),
                    t("device:deviceView.resetControlsDescription"),
                    controls_button,
                    false,
                ))
                .child(setting_row(
                    t("device:deviceView.factoryReset"),
                    t("device:deviceView.factoryResetDescription"),
                    factory_button,
                    true,
                ));
        }
        card.into_any_element()
    }

    fn render_preview(&self, cx: &Context<Self>) -> Option<Div> {
        if !cfg!(debug_assertions) {
            return None;
        }
        let connected = self
            .models
            .dac(cx)
            .connected()
            .filter(|c| c.is_emulated())?;
        let name = connected.device.profile.name;
        let status = if connected.has_eq() {
            let rate = (connected.device.profile.caps.dsp_sample_rate / 1000.0).round() as i64;
            tr(
                "device:devProtocolPreview.previewEq",
                &[
                    ("name", name),
                    (
                        "count",
                        &connected.device.profile.caps.num_bands.to_string(),
                    ),
                    ("rate", &rate.to_string()),
                ],
            )
        } else {
            tr("device:devProtocolPreview.previewNoEq", &[("name", name)])
        };
        Some(
            v_flex()
                .w_full()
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
                                .child(heading(t("device:devProtocolPreview.protocolModelPreview")))
                                .child(small(
                                    t("device:devProtocolPreview.description"),
                                    design::muted(),
                                )),
                        )
                        .child(div().w(px(240.)).flex_none().child(ui::select(
                            &self.preview,
                            t("device:devProtocolPreview.protocolModelPreview"),
                            false,
                        ))),
                )
                .child(
                    div()
                        .w_full()
                        .border_t_1()
                        .border_color(design::border_subtle())
                        .py(px(12.))
                        .child(small(status, design::muted())),
                ),
        )
    }
}

fn emulated_choices(models: &Models, _cx: &App) -> Vec<Choice<String>> {
    let _ = models;
    glacier_platform::dac::emulated::devices()
        .into_iter()
        .enumerate()
        .map(|(index, device)| {
            let label = if index == 0 {
                t("device:devProtocolPreview.walkplayDefaultDummyDac")
            } else {
                device.profile.name.to_string().into()
            };
            Choice::new(label, device.path)
        })
        .collect()
}

impl Render for DeviceView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.width = window.viewport_size().width;
        let compact = super::is_compact(self.width);
        let connected = self.connected(cx);
        let section = if connected {
            self.section
        } else {
            Section::Overview
        };
        let title = if connected {
            t(match section {
                Section::Overview => "device:deviceView.specifications",
                Section::Controls => "device:deviceView.soundControls",
                Section::Maintenance => "device:deviceView.resetMaintenance",
            })
        } else {
            t("device:deviceView.offlineSpecifications")
        };
        let described = connected
            && self.models.dac(cx).connected().is_some_and(|connected| {
                connected.is_emulated()
                    && matches!(
                        connected.family(),
                        Some(Controls::Ja11 | Controls::Melody | Controls::Cayin)
                    )
            });
        let mut content = v_flex().w_full().gap(px(8.)).child(
            div()
                .text_size(px(TYPE_BODY))
                .font_semibold()
                .line_height(relative(1.4))
                .text_color(design::text())
                .child(title),
        );
        if let Some(preview) = self.render_preview(cx) {
            content = content.child(preview);
        }
        if described {
            content = content.child(small(
                t("device:deviceView.simulatedControlsDescription"),
                design::muted(),
            ));
        }
        content = match section {
            Section::Overview => content.child(self.render_overview(cx)),
            Section::Controls => content.child(self.render_controls(cx)),
            Section::Maintenance => content.child(self.render_maintenance(cx)),
        };
        let scroll = design::v_scroll("device-content")
            .flex_1()
            .min_h(px(0.))
            .min_w(px(0.))
            .gap(px(24.))
            .child(self.render_summary(cx))
            .child(content);
        if !connected {
            return h_flex()
                .size_full()
                .min_h(px(0.))
                .child(scroll)
                .into_any_element();
        }
        if compact {
            return v_flex()
                .size_full()
                .min_h(px(0.))
                .gap(px(16.))
                .child(self.render_nav(true, cx))
                .child(scroll)
                .into_any_element();
        }
        h_flex()
            .size_full()
            .min_h(px(0.))
            .items_start()
            .gap(px(32.))
            .child(self.render_nav(false, cx))
            .child(scroll)
            .into_any_element()
    }
}
