// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! The dialog that picks a DAC to connect to.

use gpui_kit::assets::IconName as AssetIcon;
use gpui_kit::base::{Disableable as _, Selectable as _};
use gpui_kit::component::{
    ActiveTheme, Icon, Sizable as _, StyledExt as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use glacier_core::device::Device;
use glacier_platform::dac::emulated;

use super::actions;
use crate::design::{self, TYPE_BODY, TYPE_CAPTION, TYPE_LABEL};
use crate::i18n::t;
use crate::models::Models;
use crate::ui::{self, heading, labeled_button, small};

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
            div()
                .rounded(px(4.))
                .border_1()
                .border_color(design::orange().opacity(0.45))
                .px(px(5.))
                .py(px(1.))
                .text_size(px(10.))
                .font_semibold()
                .text_color(design::orange())
                .child(t("device:deviceChooser.devBadge"))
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
        let (border, background) = if chosen {
            (design::primary(), design::primary().opacity(0.12))
        } else {
            (design::border(), design::bg_dark())
        };
        let path = device.path.clone();
        Button::new(("device-choice", index))
            .ghost()
            .w_full()
            .min_h(px(88.))
            .px(px(16.))
            .py(px(12.))
            .rounded(px(6.))
            .border_1()
            .border_color(border)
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
                            .gap(px(4.))
                            .child(
                                h_flex()
                                    .items_center()
                                    .flex_wrap()
                                    .gap(px(8.))
                                    .child(heading(name).font_semibold())
                                    .children(badge),
                            )
                            .child(small(subtitle, design::muted()))
                            .child(
                                div()
                                    .text_size(px(TYPE_CAPTION))
                                    .font_family(cx.theme().mono_font_family.clone())
                                    .text_color(design::muted())
                                    .child(format!(
                                        "VID {:04X} · PID {:04X}",
                                        device.vendor_id, device.product_id
                                    )),
                            ),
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
        let introduction = h_flex()
            .w_full()
            .items_start()
            .gap(px(12.))
            .child(
                Icon::new(AssetIcon::Usb)
                    .with_size(px(22.))
                    .text_color(design::muted()),
            )
            .child(
                div()
                    .id("device-chooser-intro")
                    .test_support()
                    .flex_1()
                    .min_w(px(0.))
                    .text_size(px(TYPE_BODY))
                    .line_height(relative(1.5))
                    .text_color(design::muted())
                    .child(t("device:deviceChooser.introduction")),
            );
        let scan = labeled_button(
            "device-scan",
            AssetIcon::Search,
            t("device:deviceChooser.scanForDevices"),
        )
        .secondary()
        .w_full()
        .h(px(40.))
        .on_click(cx.listener(|this, _, _, cx| {
            this.models.dac.update(cx, |dac, cx| dac.scan(cx));
        }));
        let title = h_flex()
            .items_center()
            .gap(px(8.))
            .child(
                div()
                    .text_size(px(TYPE_BODY))
                    .font_semibold()
                    .text_color(design::text())
                    .child(t("device:deviceChooser.availableDacs")),
            )
            .child(small(devices.len().to_string(), design::muted()));
        let none = devices.is_empty().then(|| {
            v_flex()
                .w_full()
                .p(px(16.))
                .gap(px(8.))
                .rounded(px(6.))
                .border_1()
                .border_color(design::border_subtle())
                .bg(design::bg_dark())
                .child(heading(t("device:deviceChooser.noSupportedDacFound")))
                .child(small(
                    t("device:deviceChooser.emptyDescription"),
                    design::muted(),
                ))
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
        .px(px(4.))
        .text_color(design::blue())
        .on_click(|_, _, cx| cx.open_url(CATALOG_URL));
        let hint = |key| small(format!("• {}", t(key)), design::muted());
        let help = v_flex()
            .w_full()
            .gap(px(4.))
            .pt(px(12.))
            .border_t_1()
            .border_color(design::border_subtle())
            .child(small(t("device:deviceChooser.connectionHelp"), design::muted()).font_medium())
            .child(hint("device:deviceChooser.reconnectHelp"))
            .child(hint("device:deviceChooser.linuxSettingsHelp"));
        let connect_label = t(if dac.connected().is_some() {
            "device:deviceChooser.switchToThisDevice"
        } else {
            "device:deviceChooser.connectDac"
        });
        let connect_button = Button::new("device-chooser-connect")
            .primary()
            .disabled(chosen.is_none() || dac.is_busy())
            .w_full()
            .min_h(px(44.))
            .rounded(px(6.))
            .accessibility_label(connect_label.clone())
            .on_click(cx.listener(move |this, _, window, cx| {
                window.close_dialog(cx);
                if let Some(device) = &chosen {
                    connect(device.clone(), &this.models, window, cx);
                }
            }))
            .child(div().text_size(px(TYPE_LABEL)).child(connect_label));
        v_flex()
            .w_full()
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
                    .child(introduction)
                    .child(scan)
                    .child(title)
                    .child(list)
                    .child(h_flex().child(browse))
                    .child(help),
            )
            .child(
                h_flex()
                    .w_full()
                    .py(px(12.))
                    .px(px(16.))
                    .border_t_1()
                    .border_color(design::border_subtle())
                    .bg(design::card())
                    .child(connect_button),
            )
    }
}
