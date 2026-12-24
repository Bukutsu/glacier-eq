// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! The Device tab: what is connected, its sound controls, and maintenance.

use glacier_core::device::Controls;
use gpui_kit::assets::IconName as AssetIcon;
use gpui_kit::component::{StyledExt as _, button::ButtonVariants, h_flex, select::SelectEvent};
use gpui_kit::*;

use super::actions;
use super::choose_device::{self, ChooseDevice};
use super::controls::ControlsView;
use crate::design;
use crate::i18n::{t, tr};
use crate::models::{Connected, Models};
use crate::ui::{self, Choice, Choices, Confirm, Notice, labeled_button, setting_row, small};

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

    fn select_section(&mut self, section: Section, cx: &mut Context<Self>) {
        self.section = section;
        if section == Section::Controls {
            self.models
                .dac
                .update(cx, |dac, cx| dac.refresh_controls(cx));
        }
        cx.notify();
    }

    /// The connected DAC and the actions on the connection.
    fn render_summary(&self, connected: &Connected, cx: &Context<Self>) -> Div {
        let simulated = connected.is_emulated();
        let badge = simulated.then(|| {
            ui::badge(
                t("device:deviceView.simulation"),
                design::warning_foreground(),
            )
        });
        let disconnect = labeled_button(
            "device-disconnect",
            AssetIcon::Unlink,
            t("device:deviceView.disconnect"),
        )
        .ghost()
        .on_click(cx.listener(|this, _, _, cx| {
            this.models.dac.update(cx, |dac, cx| dac.disconnect(cx));
        }));
        let change = labeled_button(
            "device-change",
            AssetIcon::ArrowLeftRight,
            t("device:deviceView.changeDevice"),
        )
        .secondary()
        .on_click(cx.listener(|this, _, window, cx| {
            ChooseDevice::open(&this.models, window, cx);
        }));
        h_flex()
            .w_full()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .child(
                h_flex()
                    .flex_1()
                    .min_w(px(160.))
                    .items_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .min_w(px(0.))
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(20.))
                            .font_semibold()
                            .text_color(design::text())
                            .child(connected.device.profile.name),
                    )
                    .children(badge),
            )
            .child(disconnect)
            .child(change)
    }

    fn render_offline(&self, cx: &Context<Self>) -> Div {
        let connect = labeled_button(
            "device-connect-dac",
            AssetIcon::Link,
            t("device:deviceView.connectDac"),
        )
        .primary()
        .on_click(cx.listener(|this, _, window, cx| {
            ChooseDevice::open(&this.models, window, cx);
        }));
        let simulate = cfg!(debug_assertions).then(|| {
            ui::button(
                "device-connect-simulated",
                t("device:deviceView.connectSimulatedDac"),
            )
            .ghost()
            .on_click(cx.listener(|this, _, window, cx| {
                if let Some(device) = glacier_platform::dac::emulated::devices()
                    .into_iter()
                    .next()
                {
                    choose_device::connect(device, &this.models, window, cx);
                }
            }))
        });
        ui::empty_state(AssetIcon::Usb, t("device:sidebarDevice.noDacConnected"))
            .size_full()
            .justify_center()
            .pb(px(52.))
            .child(connect)
            .children(simulate)
    }

    fn render_overview(&self, connected: &Connected) -> Div {
        let caps = &connected.device.profile.caps;
        let spec = connected.device.profile.spec;
        let mut rows: Vec<(SharedString, SharedString)> = Vec::new();
        if let Some(spec) = spec {
            rows.push((t("device:deviceView.chip"), spec.chip.into()));
        }
        if connected.has_eq() {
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
        } else {
            rows.push((
                t("device:deviceView.hardwareEq"),
                t("device:deviceView.none"),
            ));
        }
        if let Some(spec) = spec {
            rows.push((t("device:deviceView.outputs"), spec.outputs.into()));
            if let Some(power) = spec.max_power {
                rows.push((t("device:deviceView.outputPower"), power.into()));
            }
            if let Some(decoding) = spec.decoding {
                rows.push((t("device:deviceView.decoding"), decoding.into()));
            }
        }
        if let Some(firmware) = &connected.firmware {
            rows.push((t("device:deviceView.firmware"), firmware.clone().into()));
        }
        let device = &connected.device;
        rows.push((
            t("device:deviceView.usbManufacturer"),
            device.manufacturer.clone().into(),
        ));
        rows.push((
            t("device:deviceView.usbProduct"),
            device.product_string.clone().into(),
        ));
        rows.push((
            t("device:deviceView.usbId"),
            format!("{:04X}:{:04X}", device.vendor_id, device.product_id).into(),
        ));
        ui::facts(rows)
    }

    fn render_controls(&self, connected: &Connected) -> AnyElement {
        if connected.family().is_some() {
            return self.controls.clone().into_any_element();
        }
        let (title, description) = if connected.is_emulated() {
            (
                "device:deviceView.simulationMode",
                "device:deviceView.unsupportedSimulationDescription",
            )
        } else {
            (
                "device:deviceView.controlsUnavailable",
                "device:deviceView.unsupportedControlsDescription",
            )
        };
        ui::empty_state(AssetIcon::SlidersVertical, t(title))
            .py(px(48.))
            .child(
                small(t(description), design::muted())
                    .max_w(px(360.))
                    .text_center(),
            )
            .into_any_element()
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

    fn render_maintenance(&self, connected: &Connected, cx: &Context<Self>) -> AnyElement {
        let has_controls = matches!(
            connected.family(),
            Some(Controls::Walkplay | Controls::Cayin)
        );
        if !connected.has_eq() && !has_controls {
            return small(t("device:deviceView.noMaintenanceActions"), design::muted())
                .into_any_element();
        }
        let mut card = ui::card().px(px(16.));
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
            let caps = &connected.device.profile.caps;
            let rate = (caps.dsp_sample_rate / 1000.0).round() as i64;
            tr(
                "device:devProtocolPreview.previewEq",
                &[
                    ("name", name),
                    ("count", &caps.num_bands.to_string()),
                    ("rate", &rate.to_string()),
                ],
            )
        } else {
            tr("device:devProtocolPreview.previewNoEq", &[("name", name)])
        };
        let title = t("device:devProtocolPreview.protocolModelPreview");
        let select = ui::select(&self.preview, title.clone(), false).w(px(240.));
        Some(
            ui::card()
                .px(px(16.))
                .child(setting_row(title, status, select, true)),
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
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity();
        let cx = &*cx;
        let Some(connected) = self.models.dac(cx).connected() else {
            return self.render_offline(cx).into_any_element();
        };
        let sections = Section::ALL.map(|section| Choice::new(section.label(), section));
        let tabs = ui::tabs(
            "device-nav",
            sections,
            self.section,
            move |section, _, cx| {
                view.update(cx, |this, cx| this.select_section(section, cx));
            },
        );
        let content = match self.section {
            Section::Overview => self.render_overview(connected).into_any_element(),
            Section::Controls => self.render_controls(connected),
            Section::Maintenance => self.render_maintenance(connected, cx),
        };
        design::v_scroll("device-content")
            .size_full()
            .min_h(px(0.))
            .child(
                super::reading_column()
                    .child(self.render_summary(connected, cx))
                    .child(tabs)
                    .children(self.render_preview(cx))
                    .child(content),
            )
            .into_any_element()
    }
}
