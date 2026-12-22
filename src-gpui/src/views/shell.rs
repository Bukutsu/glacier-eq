// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! The window frame: navigation, the header, the current page, and notices.

use glacier_app::draft::DraftRecovery;
use std::borrow::BorrowMut as _;

use gpui_kit::assets::IconName as AssetIcon;
use gpui_kit::base::Selectable as _;
use gpui_kit::component::{
    Icon, Sizable as _, StyledExt as _,
    button::{Button, ButtonVariants},
    h_flex, v_flex,
};
use gpui_kit::*;

use super::actions::{self, ReadFromDac, Redo, ResetEq, SaveProfile, Undo, WriteToDac};
use super::device::DeviceView;
use super::eq::EqView;
use super::header::{HeaderView, Tab};
use super::profiles::ProfilesView;
use super::settings::SettingsView;
use super::tuning::TuningView;
use crate::design::{self, TYPE_CAPTION, TYPE_LABEL};
use crate::i18n::{self, t, tr};
use crate::models::{Link, Models};
use crate::settings::AppSettings;
use crate::theme;
use crate::ui::Notice;

pub struct OpenEditor;

pub struct Shell {
    models: Models,
    tab: Tab,
    header: Entity<HeaderView>,
    eq: Entity<EqView>,
    tuning: Entity<TuningView>,
    profiles: Entity<ProfilesView>,
    device: Entity<DeviceView>,
    settings: Entity<SettingsView>,
    root_focus: FocusHandle,
    pending_notices: Vec<Notice>,
    _appearance: Subscription,
    _subscriptions: Vec<Subscription>,
}

impl Shell {
    pub fn new(window: &mut Window, settings: AppSettings, cx: &mut Context<Self>) -> Self {
        i18n::activate(i18n::Translator::from_preference_or_env(
            settings.language_preference(),
        ));
        let models = Models::new(settings, cx);
        let header = cx.new(|cx| HeaderView::new(models.clone(), window, cx));
        let eq = cx.new(|cx| EqView::new(models.clone(), window, cx));
        let tuning = cx.new(|cx| TuningView::new(models.clone(), window, cx));
        let profiles = cx.new(|cx| ProfilesView::new(models.clone(), window, cx));
        let device = cx.new(|cx| DeviceView::new(models.clone(), window, cx));
        let settings_view = cx.new(|cx| SettingsView::new(models.clone(), window, cx));
        let appearance = cx.observe_window_appearance(window, |_, window, cx| {
            if theme::active_preference() == theme::THEME_PREFERENCE_AUTO {
                theme::reapply(window.appearance(), cx);
            }
        });
        let mut subscriptions = vec![
            cx.observe_in(&models.settings, window, |this, settings, window, cx| {
                let saved = settings.read(cx).get().clone();
                i18n::activate(i18n::Translator::from_preference_or_env(
                    saved.language_preference(),
                ));
                {
                    let app: &mut App = cx.borrow_mut();
                    theme::apply(&saved.theme, window.appearance(), app);
                }
                let _ = this;
                cx.notify();
            }),
            cx.subscribe(&profiles, |this: &mut Self, _, _: &OpenEditor, cx| {
                this.select_tab(Tab::Eq, cx);
            }),
        ];
        macro_rules! notices {
            ($entity:expr) => {
                subscriptions.push(cx.subscribe_in(
                    $entity,
                    window,
                    |_, _, notice: &Notice, window, cx| {
                        notice.clone().show(window, cx);
                        cx.notify();
                    },
                ));
            };
        }
        notices!(&models.settings);
        notices!(&models.editor);
        notices!(&models.profiles);
        notices!(&models.curves);
        notices!(&models.online);
        notices!(&models.dac);
        notices!(&models.updates);
        let root_focus = cx.focus_handle().tab_stop(false);
        let mut shell = Self {
            models,
            tab: Tab::Eq,
            header,
            eq,
            tuning,
            profiles,
            device,
            settings: settings_view,
            root_focus,
            pending_notices: Vec::new(),
            _appearance: appearance,
            _subscriptions: subscriptions,
        };
        shell.models.updates.update(cx, |updates, cx| {
            updates.check(true, cx);
        });
        if let Some(problem) = shell
            .models
            .curves
            .update(cx, |curves, _cx| curves.take_load_problem())
        {
            shell.pending_notices.push(Notice::error(problem));
        }
        if matches!(
            shell.models.editor.read(cx).recovery(),
            DraftRecovery::Invalid
        ) {
            shell
                .pending_notices
                .push(Notice::error(t("editor:draft.recoverFailed")));
        }
        window.focus(&shell.root_focus, cx);
        shell
    }

    #[cfg(test)]
    pub(crate) fn models(&self) -> &Models {
        &self.models
    }

    #[cfg(test)]
    pub(crate) fn eq_graph_bounds(&self, cx: &App) -> Bounds<Pixels> {
        self.eq.read(cx).graph_bounds.get()
    }

    #[cfg(test)]
    pub(crate) fn tuning_graph_bounds(&self, cx: &App) -> Bounds<Pixels> {
        self.tuning.read(cx).graph_bounds.get()
    }

    #[cfg(test)]
    pub(crate) fn profiles_graph_bounds(&self, cx: &App) -> Bounds<Pixels> {
        self.profiles.read(cx).graph_bounds.get()
    }

    #[cfg(test)]
    pub(crate) fn scroll_curves_popup(&self, bottom: bool, cx: &mut App) {
        let eq = self.eq.clone();
        eq.update(cx, |eq, cx| eq.scroll_curves_popup(bottom, cx));
    }

    #[cfg(test)]
    pub(crate) fn root_focus(&self) -> &FocusHandle {
        &self.root_focus
    }

    fn select_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        // The compare button unmounts with the EQ tab, so release it here.
        self.models.dac.update(cx, |dac, cx| dac.end_compare(cx));
        self.tab = tab;
        self.header.update(cx, |header, cx| header.set_tab(tab, cx));
        match tab {
            Tab::Profiles => {
                self.models
                    .profiles
                    .update(cx, |profiles, cx| profiles.reload(cx));
            }
            Tab::Tuning => {
                self.tuning.update(cx, |tuning, cx| tuning.show_inputs(cx));
            }
            _ => {}
        }
        cx.notify();
    }

    fn save_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.models.editor.read(cx).is_locked() || self.models.dac(cx).is_busy() {
            return;
        }
        if actions::save_changes(&self.models, window, cx) {
            return;
        }
        self.select_tab(Tab::Profiles, cx);
        self.profiles
            .update(cx, |profiles, cx| profiles.begin_save_as(window, cx));
    }

    fn nav_item(
        &self,
        id: &'static str,
        label: SharedString,
        icon: AssetIcon,
        tab: Tab,
        cx: &Context<Self>,
    ) -> Button {
        let active = self.tab == tab;
        let color = if active {
            design::text()
        } else {
            design::muted()
        };
        Button::new(id)
            .ghost()
            .selected(active)
            .h(px(36.))
            .w_full()
            .px(px(12.))
            .rounded(px(6.))
            .accessibility_label(label.clone())
            .on_click(cx.listener(move |this, _, _, cx| this.select_tab(tab, cx)))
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
                                FontWeight(500.)
                            } else {
                                FontWeight(400.)
                            })
                            .text_color(color)
                            .child(label),
                    ),
            )
    }

    fn render_sidebar(&self, cx: &Context<Self>) -> Div {
        let dac = self.models.dac(cx);
        let (dot, status, name) = match dac.link() {
            Link::Reconnecting { target, .. } => (
                design::yellow(),
                t("device:deviceOperations.reconnecting"),
                SharedString::from(target.profile_name.clone()),
            ),
            Link::Connected(connected) => {
                let display = if connected.device.profile.name.is_empty() {
                    if connected.device.product_string.is_empty() {
                        t("device:sidebarDevice.connectedDac").to_string()
                    } else {
                        connected.device.product_string.clone()
                    }
                } else {
                    connected.device.profile.name.to_string()
                };
                (
                    if connected.is_emulated() {
                        design::yellow()
                    } else {
                        design::green()
                    },
                    t(if connected.is_emulated() {
                        "device:sidebarDevice.simulation"
                    } else {
                        "device:sidebarDevice.connected"
                    }),
                    SharedString::from(display),
                )
            }
            Link::Offline | Link::Connecting => (
                design::muted(),
                t("device:sidebarDevice.offline"),
                t("device:sidebarDevice.noDacConnected"),
            ),
        };
        let aria = tr(
            "device:sidebarDevice.device",
            &[("name", name.as_ref()), ("status", status.as_ref())],
        );
        v_flex()
            .w(px(192.))
            .h_full()
            .flex_none()
            .gap(px(16.))
            .pt(px(12.))
            .px(px(12.))
            .pb(px(16.))
            .bg(design::sidebar())
            .border_r_1()
            .border_color(design::border())
            .child(
                h_flex()
                    .w_full()
                    .h(px(32.))
                    .px(px(12.))
                    .items_center()
                    .gap(px(8.))
                    .child(
                        Icon::new(AssetIcon::AudioWaveform)
                            .with_size(px(18.))
                            .text_color(design::blue()),
                    )
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_semibold()
                            .text_color(design::text())
                            .child("Glacier EQ"),
                    ),
            )
            .child(
                v_flex()
                    .w_full()
                    .gap(px(4.))
                    .child(self.nav_item(
                        "eq",
                        t("shell:sections.eq.label"),
                        AssetIcon::SlidersHorizontal,
                        Tab::Eq,
                        cx,
                    ))
                    .child(self.nav_item(
                        "tuning",
                        t("shell:sections.tuning.label"),
                        AssetIcon::Target,
                        Tab::Tuning,
                        cx,
                    ))
                    .child(self.nav_item(
                        "profiles",
                        t("shell:sections.profiles.label"),
                        AssetIcon::Folder,
                        Tab::Profiles,
                        cx,
                    ))
                    .child(div().w_full().h(px(1.)).my(px(12.)).bg(design::border()))
                    .child(self.nav_item(
                        "device",
                        t("shell:sections.device.label"),
                        AssetIcon::Cpu,
                        Tab::Device,
                        cx,
                    ))
                    .child(self.nav_item(
                        "settings",
                        t("shell:sections.settings.label"),
                        AssetIcon::Settings,
                        Tab::Settings,
                        cx,
                    )),
            )
            .child(
                Button::new("sidebar-device")
                    .ghost()
                    .mt_auto()
                    .w_full()
                    .h_auto()
                    .justify_start()
                    .px(px(8.))
                    .py(px(8.))
                    .rounded(px(6.))
                    .accessibility_label(aria)
                    .on_click(cx.listener(|this, _, _, cx| this.select_tab(Tab::Device, cx)))
                    .child(
                        v_flex()
                            .w_full()
                            .min_w(px(0.))
                            .items_start()
                            .gap(px(4.))
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(div().size(px(6.)).rounded_full().bg(dot))
                                    .child(
                                        div()
                                            .text_size(px(TYPE_CAPTION))
                                            .text_color(design::muted())
                                            .child(status),
                                    ),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .min_w(px(0.))
                                    .text_size(px(TYPE_LABEL))
                                    .font_medium()
                                    .text_color(design::text())
                                    .child(name),
                            ),
                    ),
            )
    }

    fn render_compact_nav(&self, cx: &Context<Self>) -> Div {
        let tabs = [
            (
                Tab::Eq,
                AssetIcon::SlidersHorizontal,
                "shell:sections.eq.label",
            ),
            (
                Tab::Tuning,
                AssetIcon::Target,
                "shell:sections.tuning.label",
            ),
            (
                Tab::Profiles,
                AssetIcon::Folder,
                "shell:sections.profiles.label",
            ),
            (Tab::Device, AssetIcon::Cpu, "shell:sections.device.label"),
            (
                Tab::Settings,
                AssetIcon::Settings,
                "shell:sections.settings.label",
            ),
        ];
        let mut nav = h_flex()
            .w_full()
            .h(px(56.))
            .flex_none()
            .items_center()
            .justify_around()
            .px(px(8.))
            .bg(design::background())
            .border_t_1()
            .border_color(design::border_medium());
        for (index, (tab, icon, key)) in tabs.into_iter().enumerate() {
            let active = self.tab == tab;
            let color = if active {
                design::primary()
            } else {
                design::muted()
            };
            let label = t(key);
            nav = nav.child(
                Button::new(("compact-tab", index))
                    .ghost()
                    .selected(active)
                    .flex_1()
                    .h(px(48.))
                    .rounded(px(6.))
                    .accessibility_label(label.clone())
                    .on_click(cx.listener(move |this, _, _, cx| this.select_tab(tab, cx)))
                    .child(
                        v_flex()
                            .w_full()
                            .items_center()
                            .justify_center()
                            .gap(px(3.))
                            .child(Icon::new(icon).with_size(px(18.)).text_color(color))
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .font_weight(if active {
                                        FontWeight(600.)
                                    } else {
                                        FontWeight(500.)
                                    })
                                    .text_color(color)
                                    .child(label),
                            ),
                    ),
            );
        }
        nav
    }

    fn window_control_label(action: &str) -> SharedString {
        let key = match action {
            "minimize" => "window:minimize",
            "maximize" => "window:maximize",
            _ => "window:close",
        };
        let localized = t(key);
        if localized.as_ref() != key {
            return localized;
        }
        // The window controls have no catalog entries elsewhere.
        let text = match (i18n::language().as_str(), action) {
            ("de", "minimize") => "Minimieren",
            ("de", "maximize") => "Maximieren",
            ("de", "close") => "Schließen",
            ("es", "minimize") => "Minimizar",
            ("es", "maximize") => "Maximizar",
            ("es", "close") => "Cerrar",
            ("fr", "minimize") => "Réduire",
            ("fr", "maximize") => "Agrandir",
            ("fr", "close") => "Fermer",
            ("pt-BR", "minimize") => "Minimizar",
            ("pt-BR", "maximize") => "Maximizar",
            ("pt-BR", "close") => "Fechar",
            ("ja", "minimize") => "最小化",
            ("ja", "maximize") => "最大化",
            ("ja", "close") => "閉じる",
            ("th", "minimize") => "ย่อ",
            ("th", "maximize") => "ขยาย",
            ("th", "close") => "ปิด",
            ("zh-CN", "minimize") => "最小化",
            ("zh-CN", "maximize") => "最大化",
            ("zh-CN", "close") => "关闭",
            (_, "minimize") => "Minimize",
            (_, "maximize") => "Maximize",
            _ => "Close",
        };
        text.into()
    }

    fn render_titlebar(&self) -> Div {
        let muted = design::muted();
        let control =
            |id: &'static str, label: SharedString, icon: AssetIcon, click: fn(&mut Window)| {
                Button::new(id)
                    .ghost()
                    .size(px(22.))
                    .p(px(0.))
                    .rounded_full()
                    .accessibility_label(label)
                    .on_click(move |_, window, _| click(window))
                    .child(Icon::new(icon).with_size(px(14.)).text_color(muted))
            };
        h_flex()
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .right(px(0.))
            .h(px(32.))
            .items_center()
            .child(
                div()
                    .id("titlebar-drag")
                    .window_control_area(WindowControlArea::Drag)
                    .flex_1()
                    .h_full()
                    .on_mouse_down(MouseButton::Left, |event, window, _| {
                        if event.click_count == 2 {
                            window.zoom_window();
                        } else {
                            window.start_window_move();
                        }
                    })
                    .on_mouse_down(MouseButton::Right, |event, window, _| {
                        window.show_window_menu(event.position);
                    }),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap(px(8.))
                    .pr(px(12.))
                    .child(control(
                        "window-minimize",
                        Self::window_control_label("minimize"),
                        AssetIcon::Minus,
                        |window| window.minimize_window(),
                    ))
                    .child(control(
                        "window-maximize",
                        Self::window_control_label("maximize"),
                        AssetIcon::Square,
                        |window| window.zoom_window(),
                    ))
                    .child(control(
                        "window-close",
                        Self::window_control_label("close"),
                        AssetIcon::X,
                        |window| window.remove_window(),
                    )),
            )
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Startup notices wait until the window state exists (first frame).
        for notice in std::mem::take(&mut self.pending_notices) {
            let handle = window.window_handle();
            cx.spawn(async move |_, cx| {
                let _ = handle.update(cx, |_, window, cx| notice.show(window, cx));
            })
            .detach();
        }
        let compact = super::is_compact(window.viewport_size().width);
        let page = match self.tab {
            Tab::Eq => self.eq.clone().into_any_element(),
            Tab::Tuning => self.tuning.clone().into_any_element(),
            Tab::Profiles => self.profiles.clone().into_any_element(),
            Tab::Device => self.device.clone().into_any_element(),
            Tab::Settings => self.settings.clone().into_any_element(),
        };
        let main = v_flex()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .bg(design::background())
            .pt(px(56.))
            .px(px(24.))
            .pb(px(24.))
            .gap(px(24.))
            .child(self.header.clone())
            .child(div().flex_1().min_h(px(0.)).min_w(px(0.)).child(page));
        let shell = if compact {
            v_flex()
                .size_full()
                .h_full()
                .min_h(px(0.))
                .child(v_flex().flex_1().min_h(px(0.)).child(main))
                .child(self.render_compact_nav(cx))
        } else {
            h_flex()
                .size_full()
                .h_full()
                .min_h(px(0.))
                .child(self.render_sidebar(cx))
                .child(main)
        };
        div()
            .id("app-root")
            .key_context("Shell")
            .track_focus(&self.root_focus)
            .size_full()
            .relative()
            .bg(design::background())
            .text_color(design::text())
            .on_action(cx.listener(|this, _: &Undo, _, cx| actions::undo(&this.models, cx)))
            .on_action(cx.listener(|this, _: &Redo, _, cx| actions::redo(&this.models, cx)))
            .on_action(cx.listener(|this, _: &SaveProfile, window, cx| {
                this.save_profile(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ResetEq, window, cx| {
                actions::reset_editor(&this.models, window, cx);
            }))
            .on_action(cx.listener(|this, _: &ReadFromDac, window, cx| {
                actions::read_from_dac(&this.models, window, cx);
            }))
            .on_action(cx.listener(|this, _: &WriteToDac, window, cx| {
                actions::write_to_dac(&this.models, window, cx);
            }))
            .child(shell)
            .child(self.render_titlebar())
    }
}
