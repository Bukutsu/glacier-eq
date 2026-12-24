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
use super::window_frame;
use crate::design::{self, TYPE_LABEL};
use crate::i18n::{self, t, tr};
use crate::models::{Link, Models};
use crate::settings::AppSettings;
use crate::theme;
use crate::ui::{Notice, small};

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
                    let custom = crate::custom_theme::read_from_settings(&saved);
                    theme::apply_with_custom(
                        &saved.theme,
                        custom.as_ref(),
                        window.appearance(),
                        app,
                    );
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
            .h(px(30.))
            .w_full()
            .px(px(8.))
            .rounded(px(design::RADIUS))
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
                            .font_medium()
                            .text_color(color)
                            .child(label),
                    ),
            )
    }

    /// The connected DAC and whether it holds the EQ in the editor.
    fn render_device_status(&self, cx: &Context<Self>) -> Button {
        let (color, status) = super::header::connection_status(&self.models, cx);
        let name = match self.models.dac(cx).link() {
            Link::Reconnecting { target, .. } => Some(target.profile_name.clone()),
            Link::Connected(connected) => Some(
                [
                    connected.device.profile.name,
                    connected.device.product_string.as_str(),
                ]
                .into_iter()
                .find(|name| !name.is_empty())
                .map_or_else(
                    || t("device:sidebarDevice.connectedDac").to_string(),
                    str::to_string,
                ),
            ),
            Link::Offline | Link::Connecting => None,
        };
        let title = name.clone().map_or_else(
            || t("device:sidebarDevice.noDacConnected"),
            SharedString::from,
        );
        let label = tr(
            "device:sidebarDevice.device",
            &[("name", title.as_ref()), ("status", status.as_ref())],
        );
        let icon = Icon::new(match self.models.dac(cx).link() {
            Link::Connected(_) => AssetIcon::Link,
            Link::Connecting | Link::Reconnecting { .. } => AssetIcon::RotateCw,
            Link::Offline => AssetIcon::Unlink,
        })
        .with_size(px(14.))
        .flex_none()
        .text_color(color);
        let title = |color| {
            div()
                .min_w(px(0.))
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(TYPE_LABEL))
                .font_medium()
                .text_color(color)
                .child(title.clone())
        };
        let content = if name.is_some() {
            v_flex()
                .w_full()
                .min_w(px(0.))
                .items_start()
                .gap(px(2.))
                .child(title(design::text()))
                .child(
                    h_flex()
                        .w_full()
                        .min_w(px(0.))
                        .items_center()
                        .gap(px(6.))
                        .child(icon)
                        .child(
                            small(status, design::muted())
                                .min_w(px(0.))
                                .whitespace_nowrap()
                                .text_ellipsis(),
                        ),
                )
        } else {
            h_flex()
                .w_full()
                .items_center()
                .gap(px(8.))
                .child(icon)
                .child(title(design::muted()))
        };
        Button::new("sidebar-device")
            .ghost()
            .w_full()
            .h_auto()
            .justify_start()
            .p(px(8.))
            .rounded(px(design::RADIUS))
            .accessibility_label(label)
            .on_click(cx.listener(|this, _, _, cx| this.select_tab(Tab::Device, cx)))
            .child(content)
    }

    fn render_sidebar(&self, cx: &Context<Self>) -> Div {
        let items = |tabs: &[(&'static str, Tab, AssetIcon, &str)]| {
            v_flex().w_full().gap(px(2.)).children(
                tabs.iter()
                    .map(|(id, tab, icon, key)| self.nav_item(id, t(key), *icon, *tab, cx)),
            )
        };
        v_flex()
            .w(px(208.))
            .h_full()
            .flex_none()
            .px(px(10.))
            .pb(px(10.))
            .bg(design::sidebar())
            .child(
                window_frame::drag_area("sidebar-drag-top")
                    .w_full()
                    .h(px(12.)),
            )
            .child(items(&[
                (
                    "eq",
                    Tab::Eq,
                    AssetIcon::SlidersHorizontal,
                    "shell:sections.eq.label",
                ),
                (
                    "tuning",
                    Tab::Tuning,
                    AssetIcon::Target,
                    "shell:sections.tuning.label",
                ),
                (
                    "profiles",
                    Tab::Profiles,
                    AssetIcon::Folder,
                    "shell:sections.profiles.label",
                ),
            ]))
            .child(div().h(px(18.)))
            .child(items(&[
                (
                    "device",
                    Tab::Device,
                    AssetIcon::Cpu,
                    "shell:sections.device.label",
                ),
                (
                    "settings",
                    Tab::Settings,
                    AssetIcon::Settings,
                    "shell:sections.settings.label",
                ),
            ]))
            .child(window_frame::drag_area("sidebar-drag").w_full().flex_1())
            .child(self.render_device_status(cx))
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
            .bg(design::sidebar());
        for (index, (tab, icon, key)) in tabs.into_iter().enumerate() {
            let active = self.tab == tab;
            let color = if active {
                design::text()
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
                    .rounded(px(design::RADIUS))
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
    }
}
