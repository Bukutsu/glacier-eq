// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! The dialog that picks a DAC to connect to.

use gpui_kit::assets::IconName as AssetIcon;
use gpui_kit::base::{Disableable as _, Selectable as _};
use gpui_kit::component::{
    WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use glacier_core::device::Device;
use glacier_platform::dac::emulated;

use super::actions;
use crate::design::{self};
use crate::i18n::t;
use crate::models::Models;
use crate::ui::{self, heading, icon_button, labeled_button, small};

/// Where the web build lists every supported model.
const CATALOG_URL: &str = "https://bukutsu.github.io/glacier-eq/#/supported-devices";

/// Connects to a DAC, asking first if reading its EQ would lose edits.
pub fn connect(device: Device, models: &Models, window: &mut Window, cx: &mut App) {
    let connect = move |models: &Models, _: &mut Window, cx: &mut App| {
        models
            .dac
            .update(cx, |dac, cx| dac.connect(device.clone(), cx));
    };
    let reads_eq = models.settings(cx).get().auto_pull_on_connect;
    if reads_eq {
        actions::replacing_edits(actions::discard_for_dac(), models, window, cx, connect);
    } else {
        connect(models, window, cx);
    }
}

pub struct ChooseDevice {
    models: Models,
    chosen: Option<String>,
    _dac: Subscription,
}

impl ChooseDevice {
    pub fn open(models: &Models, window: &mut Window, cx: &mut App) {
        let models = models.clone();
        let view = cx.new(|cx| Self {
            _dac: cx.observe(&models.dac, |_, _, cx| cx.notify()),
            models,
            chosen: None,
        });
        ui::open_dialog(t("shell:actions.connect"), 480., view, window, cx);
    }

    fn render_choice(
        &self,
        index: usize,
        device: &Device,
        chosen: bool,
        cx: &Context<Self>,
    ) -> Button {
        let emulated = emulated::is_emulated(&device.path);
        let name = SharedString::from(device.profile.name);
        let subtitle = if emulated {
            t("device:deviceChooser.simulatedDeviceForTesting")
        } else {
            device.product_string.clone().into()
        };
        let badge = emulated.then(|| {
            ui::badge(
                t("device:deviceChooser.devBadge"),
                design::warning_foreground(),
            )
        });
        let radio = h_flex()
            .size(px(20.))
            .flex_none()
            .rounded_full()
            .border_1()
            .border_color(if chosen {
                design::primary()
            } else {
                design::input_border()
            })
            .justify_center()
            .when(chosen, |radio| {
                radio.child(div().size(px(10.)).rounded_full().bg(design::primary()))
            });
        let background = if chosen {
            design::primary().opacity(0.16)
        } else {
            design::card()
        };
        let path = device.path.clone();
        Button::new(("device-choice", index))
            .ghost()
            .w_full()
            .h(px(60.))
            .px(px(14.))
            .rounded(px(design::CARD_RADIUS))
            .bg(background)
            .selected(chosen)
            .accessibility_label(name.clone())
            .on_click(cx.listener(move |this, _, _, cx| {
                this.chosen = Some(path.clone());
                cx.notify();
            }))
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(px(0.))
                            .items_start()
                            .gap(px(2.))
                            .child(
                                h_flex()
                                    .items_center()
                                    .flex_wrap()
                                    .gap(px(8.))
                                    .child(heading(name))
                                    .children(badge),
                            )
                            .child(small(
                                format!(
                                    "{subtitle}, {:04X}:{:04X}",
                                    device.vendor_id, device.product_id
                                ),
                                design::muted(),
                            )),
                    )
                    .child(radio),
            )
    }
}

impl Render for ChooseDevice {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cx = &*cx;
        let dac = self.models.dac(cx);
        let devices = dac.choices();
        // The first DAC is the obvious choice until the user picks another.
        let chosen = devices
            .iter()
            .find(|device| Some(&device.path) == self.chosen.as_ref())
            .or(devices.first())
            .cloned();
        let introduction = small(t("device:deviceChooser.introduction"), design::muted())
            .id("device-chooser-intro")
            .test_support()
            .w_full();
        let scan = icon_button(
            "device-scan",
            AssetIcon::RotateCw,
            t("device:deviceChooser.scanForDevices"),
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.models.dac.update(cx, |dac, cx| dac.scan(cx));
        }));
        let title = h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .child(heading(t("device:deviceChooser.availableDacs")))
            .child(scan);
        let none = devices.is_empty().then(|| {
            ui::empty_state(
                AssetIcon::Usb,
                t("device:deviceChooser.noSupportedDacFound"),
            )
            .py(px(20.))
            .child(
                small(t("device:deviceChooser.emptyDescription"), design::muted())
                    .max_w(px(340.))
                    .text_center(),
            )
        });
        let list =
            v_flex()
                .w_full()
                .gap(px(8.))
                .children(none)
                .children(devices.iter().enumerate().map(|(index, device)| {
                    let path = chosen.as_ref().map(|device| &device.path);
                    self.render_choice(index, device, path == Some(&device.path), cx)
                }));
        let browse = labeled_button(
            "device-browse-supported",
            AssetIcon::ExternalLink,
            t("device:catalog.browse"),
        )
        .ghost()
        .ml(px(-12.))
        .on_click(|_, _, cx| cx.open_url(CATALOG_URL));
        let help = ui::help(
            [
                "device:deviceChooser.reconnectHelp",
                "device:deviceChooser.linuxSettingsHelp",
            ]
            .map(|key| t(key).to_string())
            .join(" ")
            .into(),
        );
        let connect_label = t(if dac.connected().is_some() {
            "device:deviceChooser.switchToThisDevice"
        } else {
            "device:deviceChooser.connectDac"
        });
        let connect_button = ui::button("device-chooser-connect", connect_label)
            .primary()
            .disabled(chosen.is_none() || dac.is_busy())
            .on_click(cx.listener(move |this, _, window, cx| {
                window.close_dialog(cx);
                if let Some(device) = &chosen {
                    connect(device.clone(), &this.models, window, cx);
                }
            }));
        v_flex()
            .w_full()
            .max_h(px(560.))
            .gap(px(16.))
            .child(
                design::v_scroll("device-chooser-scroll")
                    .w_full()
                    .flex_1()
                    .min_h(px(0.))
                    .gap(px(12.))
                    .child(introduction)
                    .child(title)
                    .child(list),
            )
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .child(browse)
                    .child(help)
                    .child(div().flex_1())
                    .child(connect_button),
            )
    }
}
