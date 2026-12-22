// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Device workspace (DeviceView.tsx), including the simulated preview device.

use glacier_core::device::capabilities::DESKTOP_DAC_CAPS;

use super::*;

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

impl GlacierShell {
    pub(super) fn render_device_main(&self, cx: &mut Context<Self>) -> Div {
        let summary = self.render_device_summary(cx);
        let content = design::v_scroll("device-content")
            .flex_1()
            .h_full()
            .min_h(px(0.))
            .min_w(px(0.))
            .gap(px(24.))
            .child(summary)
            .child(self.render_device_section_content(cx));
        let body = if self.connection.connected && self.compact {
            v_flex()
                .flex_1()
                .min_h(px(0.))
                .w_full()
                .items_start()
                .gap(px(16.))
                .child(self.render_device_nav_compact(cx))
                .child(content)
        } else if self.connection.connected {
            h_flex()
                .flex_1()
                .min_h(px(0.))
                .w_full()
                .items_start()
                .gap(px(32.))
                .child(self.render_device_nav(cx))
                .child(content)
        } else {
            h_flex()
                .flex_1()
                .min_h(px(0.))
                .w_full()
                .items_start()
                .child(content)
        };
        v_flex()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .bg(design::background())
            .pt(px(56.))
            .px(px(24.))
            .pb(px(24.))
            .gap(px(24.))
            .child(self.render_config_header(self.t("shell:navigation.device"), cx))
            .child(body)
    }

    fn select_device_section(&mut self, section: DeviceSection, cx: &mut Context<Self>) {
        self.device_panel.section = section;
        if section == DeviceSection::Controls {
            self.refresh_utility_controls(cx);
        }
        cx.notify();
    }

    fn render_device_nav_compact(&self, cx: &mut Context<Self>) -> Div {
        let sections = [
            (
                DeviceSection::Overview,
                self.t("shell:sections.overview.label"),
                AssetIcon::Cpu,
            ),
            (
                DeviceSection::Controls,
                self.t("shell:sections.controls.label"),
                AssetIcon::SlidersVertical,
            ),
            (
                DeviceSection::Maintenance,
                self.t("shell:sections.maintenance.label"),
                AssetIcon::Wrench,
            ),
        ];
        let mut nav = h_flex().w_full().flex_none().items_center().gap(px(4.));
        for (index, (section, label, icon)) in sections.into_iter().enumerate() {
            let active = self.device_panel.section == section;
            let color = if active {
                design::text()
            } else {
                design::muted()
            };
            nav = nav.child(
                Button::new(("device-nav-compact", index))
                    .ghost()
                    .selected(active)
                    .flex_1()
                    .h(px(38.))
                    .rounded(px(6.))
                    .accessibility_label(label.clone())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_device_section(section, cx);
                    }))
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_center()
                            .gap(px(8.))
                            .child(Icon::new(icon).with_size(px(16.)).text_color(color))
                            .child(
                                div()
                                    .text_size(px(TYPE_LABEL))
                                    .font_weight(if active {
                                        FontWeight(600.)
                                    } else {
                                        FontWeight(400.)
                                    })
                                    .text_color(color)
                                    .child(label),
                            ),
                    ),
            );
        }
        nav
    }

    fn render_device_nav(&self, cx: &mut Context<Self>) -> Div {
        let sections = [
            (
                DeviceSection::Overview,
                self.t("shell:sections.overview.label"),
                AssetIcon::Cpu,
            ),
            (
                DeviceSection::Controls,
                self.t("shell:sections.controls.label"),
                AssetIcon::SlidersVertical,
            ),
            (
                DeviceSection::Maintenance,
                self.t("shell:sections.maintenance.label"),
                AssetIcon::Wrench,
            ),
        ];
        let mut nav = v_flex().w(px(184.)).flex_none().gap(px(4.));
        for (index, (section, label, icon)) in sections.into_iter().enumerate() {
            let active = self.device_panel.section == section;
            let color = if active {
                design::text()
            } else {
                design::muted()
            };
            nav = nav.child(
                Button::new(("device-nav", index))
                    .ghost()
                    .selected(active)
                    .h(px(38.))
                    .w_full()
                    .px(px(8.))
                    .py(px(8.))
                    .rounded(px(6.))
                    .accessibility_label(label.clone())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_device_section(section, cx);
                    }))
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .gap(px(8.))
                            .child(Icon::new(icon).with_size(px(16.)).text_color(color))
                            .child(
                                div()
                                    .text_size(px(TYPE_LABEL))
                                    .font_weight(if active {
                                        FontWeight(600.)
                                    } else {
                                        FontWeight(400.)
                                    })
                                    .text_color(color)
                                    .child(label),
                            ),
                    ),
            );
        }
        nav
    }

    fn render_device_summary(&self, cx: &mut Context<Self>) -> Div {
        let muted = design::muted();
        let foreground = design::text();
        let selected = self.selected_sim_device();
        let connected = self.connection.connected;
        let is_sim_selected = self.is_simulated_selected();
        let title = if connected || is_sim_selected {
            selected
                .map(|device| SharedString::from(device.profile_name.clone()))
                .unwrap_or_else(|| self.t("device:deviceView.offlineEditor"))
        } else {
            self.t("device:deviceView.offlineEditor")
        };
        let simulated = connected && is_sim_selected;
        let (dot_color, badge_label) = if connected {
            if simulated {
                (design::yellow(), self.t("device:deviceView.simulation"))
            } else {
                (design::green(), self.t("device:deviceView.connected"))
            }
        } else {
            (muted, self.t("device:deviceView.offline"))
        };
        let description = if let Some(record) = selected {
            if !record.hardware_eq {
                self.t("device:deviceView.noHardwareEq")
            } else {
                let rate = record.capabilities.dsp_sample_rate;
                let khz = if (rate % 1000.0).abs() < 0.5 {
                    format!("{}", (rate / 1000.0) as i64)
                } else {
                    format!("{:.1}", rate / 1000.0)
                };
                self.tr_args(
                    "device:deviceView.bandSummary",
                    &[
                        ("count", &record.capabilities.num_bands.to_string()),
                        ("rate", &khz),
                    ],
                )
            }
        } else if connected {
            self.t("device:deviceView.connectedDescription")
        } else {
            self.t("device:deviceView.offlineDescription")
        };
        let controls_summary = selected.and_then(|record| match record.controls {
            Some(glacier_core::device::Controls::Ja11) => {
                Some(self.t("device:deviceView.microphoneUsbAudioVolume"))
            }
            Some(glacier_core::device::Controls::Cayin) => {
                Some(self.t("device:deviceView.cayinSummary"))
            }
            Some(glacier_core::device::Controls::Melody) => {
                Some(self.t("device:deviceView.eqPresetSummary"))
            }
            Some(glacier_core::device::Controls::DawnPro) => {
                Some(self.t("device:deviceView.volumeGainFilterLed"))
            }
            _ => record.utility.as_ref().map(|utility| {
                let key = if utility.high_gain_mode {
                    "device:deviceView.highGainSummary"
                } else {
                    "device:deviceView.lowGainSummary"
                };
                self.tr_args(key, &[("mode", &utility.filter_mode)])
            }),
        });
        let controls_line = controls_summary.map_or_else(
            || div().into_any_element(),
            |summary| {
                div()
                    .max_w(px(360.))
                    .text_size(px(TYPE_SMALL))
                    .line_height(relative(1.5))
                    .text_color(muted)
                    .child(summary)
                    .into_any_element()
            },
        );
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
            .line_height(relative(1.6))
            .text_color(muted)
            .child(div().size(px(6.)).rounded_full().bg(dot_color))
            .child(badge_label);

        let mut actions = h_flex().flex_none().items_center().gap(px(8.));
        if connected {
            let disconnect_label = self.t("device:deviceView.disconnect");
            let change_label = self.t("device:deviceView.changeDevice");
            actions = actions
                .child(
                    Button::new("device-disconnect")
                        .ghost()
                        .h(px(36.))
                        .px(px(12.))
                        .rounded(px(6.))
                        .accessibility_label(disconnect_label.clone())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.disconnect_simulated(window, cx);
                        }))
                        .child(
                            h_flex()
                                .items_center()
                                .gap(px(8.))
                                .child(
                                    Icon::new(AssetIcon::Unlink)
                                        .with_size(px(16.))
                                        .text_color(foreground),
                                )
                                .child(
                                    div()
                                        .text_size(px(TYPE_LABEL))
                                        .font_medium()
                                        .text_color(foreground)
                                        .child(disconnect_label),
                                ),
                        ),
                )
                .child(
                    Button::new("device-change")
                        .secondary()
                        .h(px(36.))
                        .px(px(12.))
                        .rounded(px(6.))
                        .accessibility_label(change_label.clone())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_device_chooser(window, cx);
                        }))
                        .child(
                            h_flex()
                                .items_center()
                                .gap(px(8.))
                                .child(Icon::new(AssetIcon::ArrowLeftRight).with_size(px(16.)))
                                .child(
                                    div()
                                        .text_size(px(TYPE_LABEL))
                                        .font_medium()
                                        .child(change_label),
                                ),
                        ),
                );
        } else {
            let connect_label = self.t("device:deviceView.connectDac");
            actions = actions.child(
                Button::new("device-connect-dac")
                    .primary()
                    .h(px(36.))
                    .px(px(12.))
                    .rounded(px(6.))
                    .accessibility_label(connect_label.clone())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_device_chooser(window, cx);
                    }))
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(8.))
                            .child(Icon::new(AssetIcon::Link).with_size(px(16.)))
                            .child(
                                div()
                                    .text_size(px(TYPE_LABEL))
                                    .font_medium()
                                    .child(connect_label),
                            ),
                    ),
            );
            if cfg!(debug_assertions) {
                let simulated_label = self.t("device:deviceView.connectSimulatedDac");
                actions = actions.child(
                    Button::new("device-connect-simulated")
                        .secondary()
                        .h(px(36.))
                        .px(px(12.))
                        .rounded(px(6.))
                        .accessibility_label(simulated_label.clone())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.connect_simulated_selected(window, cx);
                        }))
                        .child(simulated_label),
                );
            }
        }

        h_flex()
            .w_full()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(16.))
            .rounded(px(10.))
            .border_1()
            .border_color(design::border())
            .bg(design::card())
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
                    .child(
                        div()
                            .max_w(px(360.))
                            .text_size(px(TYPE_SMALL))
                            .line_height(relative(1.5))
                            .text_color(muted)
                            .child(description),
                    )
                    .child(controls_line),
            )
            .child(actions)
    }

    fn device_section_title(&self) -> SharedString {
        if self.connection.connected {
            match self.device_panel.section {
                DeviceSection::Overview => self.t("device:deviceView.specifications"),
                DeviceSection::Controls => self.t("device:deviceView.soundControls"),
                DeviceSection::Maintenance => self.t("device:deviceView.resetMaintenance"),
            }
        } else {
            self.t("device:deviceView.offlineSpecifications")
        }
    }

    fn render_device_section_content(&self, cx: &mut Context<Self>) -> Div {
        let heading = div()
            .text_size(px(TYPE_BODY))
            .font_semibold()
            .line_height(relative(1.4))
            .text_color(design::text())
            .child(self.device_section_title());
        // Airier above the heading, tighter below it (TS StackHeader rhythm:
        // summary margin 24, heading margin-bottom 8), so the heading groups
        // with the card under it instead of floating between two cards.
        let mut content = v_flex().w_full().flex_col().gap(px(8.)).child(heading);
        if cfg!(debug_assertions) && self.is_simulated_selected() {
            content = content.child(self.render_protocol_preview(cx));
        }
        let section = if self.connection.connected {
            self.device_panel.section
        } else {
            DeviceSection::Overview
        };
        if section == DeviceSection::Controls
            && self.connection.connected
            && self.is_simulated_selected()
            && matches!(
                self.selected_sim_device()
                    .and_then(|device| device.controls),
                Some(
                    glacier_core::device::Controls::Ja11
                        | glacier_core::device::Controls::Melody
                        | glacier_core::device::Controls::Cayin
                )
            )
        {
            content = content.child(
                div()
                    .text_size(px(TYPE_SMALL))
                    .line_height(relative(1.5))
                    .text_color(design::muted())
                    .child(self.t("device:deviceView.simulatedControlsDescription")),
            );
        }
        match section {
            DeviceSection::Overview => content.child(self.render_device_overview()),
            DeviceSection::Controls => content.child(self.render_device_controls(cx)),
            DeviceSection::Maintenance => content.child(self.render_device_maintenance(cx)),
        }
    }

    fn render_device_overview(&self) -> Div {
        let muted = design::muted();
        let foreground = design::text();
        let selected = self.selected_sim_device();
        let caps = if self.connection.connected {
            selected
                .map(|device| device.capabilities.clone())
                .unwrap_or_else(|| DESKTOP_DAC_CAPS.clone())
        } else {
            DESKTOP_DAC_CAPS.clone()
        };
        let hardware_eq = if self.connection.connected {
            selected.is_none_or(|device| device.hardware_eq)
        } else {
            true
        };
        let official_spec = if self.connection.connected || self.is_simulated_selected() {
            selected.and_then(|device| device.spec)
        } else {
            None
        };
        let mut rows: Vec<(String, String)> = Vec::new();
        if self.connection.connected
            && let Some(spec) = official_spec
        {
            rows.push((
                self.t("device:deviceView.chip").to_string(),
                spec.chip.to_string(),
            ));
        }
        if !hardware_eq {
            rows.push((
                self.t("device:deviceView.hardwareEq").to_string(),
                self.t("device:deviceView.none").to_string(),
            ));
        } else {
            rows.push((
                self.t("device:deviceView.dspSampleRate").to_string(),
                format!("{} kHz", (caps.dsp_sample_rate / 1000.0).round() as i64),
            ));
            rows.push((
                self.t("device:deviceView.eqBands").to_string(),
                caps.num_bands.to_string(),
            ));
            rows.push((
                self.t("device:deviceView.bandGain").to_string(),
                self.tr_args(
                    "device:deviceView.bandGainRange",
                    &[
                        ("min", &signed_range_number(caps.band_gain_range.0)),
                        ("max", &signed_range_number(caps.band_gain_range.1)),
                    ],
                )
                .to_string(),
            ));
        }
        if let Some(spec) = official_spec {
            rows.push((
                self.t("device:deviceView.outputs").to_string(),
                spec.outputs.to_string(),
            ));
            if let Some(power) = spec.max_power {
                rows.push((
                    self.t("device:deviceView.outputPower").to_string(),
                    power.to_string(),
                ));
            }
            if let Some(decoding) = spec.decoding {
                rows.push((
                    self.t("device:deviceView.decoding").to_string(),
                    decoding.to_string(),
                ));
            }
        }
        if self.connection.connected {
            if let Some(firmware) = &self.device_panel.firmware_version {
                rows.push((
                    self.t("device:deviceView.firmware").to_string(),
                    firmware.clone(),
                ));
            }
            if let Some(device) = selected {
                rows.push((
                    self.t("device:deviceView.usbManufacturer").to_string(),
                    device.manufacturer.clone(),
                ));
                rows.push((
                    self.t("device:deviceView.usbProduct").to_string(),
                    device.product_string.clone(),
                ));
                rows.push((
                    self.t("device:deviceView.usbId").to_string(),
                    format!("{:04X}:{:04X}", device.vendor_id, device.product_id),
                ));
            }
        }
        let count = rows.len();
        let mut list = v_flex()
            .w_full()
            .flex_col()
            .rounded(px(10.))
            .border_1()
            .border_color(design::border())
            .bg(design::card());
        for (index, (label, value)) in rows.into_iter().enumerate() {
            let mut row = h_flex()
                .w_full()
                .items_baseline()
                .gap(px(16.))
                .py(px(12.))
                .px(px(16.))
                .text_size(px(TYPE_LABEL))
                .line_height(relative(1.5));
            if index + 1 < count {
                row = row.border_b_1().border_color(design::border_medium());
            }
            list = list.child(
                row.child(
                    div()
                        .flex_1()
                        .flex_basis(px(0.))
                        .min_w(px(0.))
                        .text_color(muted)
                        .child(label),
                )
                .child(
                    div()
                        .flex_basis(px(0.))
                        .flex_grow(1.5)
                        .flex_shrink(1.)
                        .min_w(px(0.))
                        .text_align(TextAlign::Right)
                        .text_color(foreground)
                        .child(value),
                ),
            );
        }
        let note_text = if self.connection.connected {
            self.t("device:deviceView.connectedSpecsNote")
        } else {
            self.t("device:deviceView.offlineSpecsNote")
        };
        let note = div()
            .pt(px(12.))
            .text_size(px(TYPE_SMALL))
            .line_height(relative(1.5))
            .text_color(muted)
            .child(note_text);
        v_flex()
            .w_full()
            .flex_col()
            .gap(px(0.))
            .child(list)
            .child(note)
    }

    fn render_device_controls(&self, cx: &mut Context<Self>) -> AnyElement {
        if !self.connection.connected {
            return self.render_device_empty_card(
                AssetIcon::SlidersVertical,
                self.t("device:deviceView.deviceNotConnected"),
                self.t("device:deviceView.connectForControls"),
                Some(self.t("device:deviceView.connectDac")),
                cx,
            );
        }
        if self.connection.connected {
            let simulated = self.is_simulated_selected();
            let controls = self
                .selected_sim_device()
                .and_then(|device| device.controls);
            match controls {
                Some(glacier_core::device::Controls::Walkplay) => {
                    return self.render_sim_controls(cx);
                }
                Some(glacier_core::device::Controls::DawnPro) => {
                    return self.render_dawn_controls(cx);
                }
                Some(glacier_core::device::Controls::Ja11) => {
                    return self.render_ja11_controls(cx);
                }
                Some(glacier_core::device::Controls::Melody) => {
                    return self.render_melody_controls(cx);
                }
                Some(glacier_core::device::Controls::Cayin) => {
                    return self.render_cayin_controls(cx);
                }
                None if simulated => {
                    return self.render_device_empty_card(
                        AssetIcon::SlidersVertical,
                        self.t("device:deviceView.simulationMode"),
                        self.t("device:deviceView.unsupportedSimulationDescription"),
                        None,
                        cx,
                    );
                }
                _ => {}
            }
        }
        self.render_device_empty_card(
            AssetIcon::SlidersVertical,
            self.t("device:deviceView.controlsUnavailable"),
            self.t("device:deviceView.unsupportedControlsDescription"),
            None,
            cx,
        )
    }

    fn render_device_empty_card(
        &self,
        icon: AssetIcon,
        title: SharedString,
        desc: SharedString,
        action_label: Option<SharedString>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let muted = design::muted();
        let mut card = v_flex()
            .w_full()
            .items_center()
            .gap(px(8.))
            .rounded(px(10.))
            .border_1()
            .border_color(design::border())
            .bg(design::card())
            .p(px(24.))
            .child(Icon::new(icon).with_size(px(40.)).text_color(muted))
            .child(
                div()
                    .text_size(px(TYPE_BODY))
                    .font_semibold()
                    .text_color(design::text())
                    .child(title),
            )
            .child(
                div()
                    .max_w(px(360.))
                    .text_align(TextAlign::Center)
                    .text_size(px(TYPE_SMALL))
                    .line_height(relative(1.5))
                    .text_color(muted)
                    .child(desc),
            );
        if let Some(label) = action_label {
            card = card.child(
                Button::new("device-empty-connect")
                    .primary()
                    .h(px(36.))
                    .px(px(12.))
                    .rounded(px(6.))
                    .accessibility_label(label.clone())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_device_chooser(window, cx);
                    }))
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(8.))
                            .child(Icon::new(AssetIcon::Link).with_size(px(16.)))
                            .child(div().text_size(px(TYPE_LABEL)).font_medium().child(label)),
                    ),
            );
        }
        card.into_any_element()
    }

    fn render_device_maintenance(&self, cx: &mut Context<Self>) -> AnyElement {
        if !self.connection.connected {
            return self.render_device_empty_card(
                AssetIcon::Wrench,
                self.t("device:deviceView.deviceNotConnected"),
                self.t("device:deviceView.connectForMaintenance"),
                Some(self.t("device:deviceView.connectDac")),
                cx,
            );
        }
        let Some(device) = self.selected_sim_device() else {
            return div().into_any_element();
        };
        let has_eq = device.hardware_eq;
        let has_controls = matches!(
            device.controls,
            Some(glacier_core::device::Controls::Walkplay | glacier_core::device::Controls::Cayin)
        );
        if !has_eq && !has_controls {
            return div()
                .text_size(px(TYPE_SMALL))
                .line_height(relative(1.5))
                .text_color(design::muted())
                .child(self.t("device:deviceView.noMaintenanceActions"))
                .into_any_element();
        }
        let reset_eq = self.tr_args("device:deviceView.resetEq", &[]);
        let reset_controls = self.t("device:deviceView.resetControls");
        let factory_reset = self.t("device:deviceView.factoryReset");
        let mut card = v_flex()
            .w_full()
            .flex_col()
            .rounded(px(10.))
            .border_1()
            .border_color(design::border())
            .bg(design::card())
            .overflow_hidden();
        if has_eq {
            card = card.child(self.render_device_action_row(
                "reset-eq",
                self.t("device:deviceView.resetDeviceEq"),
                self.t("device:deviceView.resetEqDescription"),
                reset_eq,
                false,
                cx,
                |this, cx| this.request_sim_reset_eq(cx),
            ));
        }
        if has_controls {
            card = card
                .child(self.render_device_action_row(
                    "reset-controls",
                    self.t("device:deviceView.resetDeviceControls"),
                    self.t("device:deviceView.resetControlsDescription"),
                    reset_controls,
                    false,
                    cx,
                    |this, cx| this.request_sim_reset_controls(cx),
                ))
                .child(self.render_device_action_row(
                    "factory-reset",
                    self.t("device:deviceView.factoryReset"),
                    self.t("device:deviceView.factoryResetDescription"),
                    factory_reset,
                    true,
                    cx,
                    |this, cx| this.request_sim_factory_reset(cx),
                ));
        }
        card.into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_device_action_row(
        &self,
        id: &'static str,
        title: SharedString,
        desc: SharedString,
        action_label: SharedString,
        danger: bool,
        cx: &mut Context<Self>,
        on_action: fn(&mut Self, &mut Context<Self>),
    ) -> Div {
        let mut button = Button::new(id)
            .h(px(36.))
            .px(px(12.))
            .rounded(px(6.))
            .accessibility_label(action_label.clone())
            .on_click(cx.listener(move |this, _, _, cx| on_action(this, cx)))
            .child(action_label);
        button = if danger {
            button.danger()
        } else {
            button.secondary()
        };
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
                            .text_color(design::text())
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(TYPE_SMALL))
                            .line_height(relative(1.5))
                            .text_color(design::muted())
                            .child(desc),
                    ),
            )
            .child(button)
    }
}
