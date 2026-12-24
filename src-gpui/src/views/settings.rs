// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Settings: general preferences, appearance, diagnostics and permissions,
//! and about this app.

#[cfg(target_os = "linux")]
use std::borrow::BorrowMut as _;
#[cfg(target_os = "linux")]
use std::path::PathBuf;

use glacier_platform::udev::{self, UdevStatus};
use gpui_kit::assets::IconName as AssetIcon;
use gpui_kit::base::{Disableable as _, Selectable as _};
use gpui_kit::component::{
    ActiveTheme, Icon, Sizable as _, Size, StyledExt as _,
    button::{Button, ButtonVariants},
    h_flex,
    progress::Progress,
    select::SelectEvent,
    switch::Switch,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::custom_theme::CustomThemeEditor;
use super::diagnostics::DiagnosticsView;
use crate::custom_theme;
use crate::design::{self, TYPE_BODY, TYPE_CAPTION, TYPE_LABEL, TYPE_SMALL};
use crate::i18n::{LANGUAGES, SYSTEM_LANGUAGE, Translator, t, tr};
use crate::models::{Models, UpdateState};
use crate::theme;
use crate::ui::{
    self, Choice, Choices, Confirm, Notice, labeled_button, setting_row, small, toggle,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Section {
    #[default]
    General,
    Appearance,
    Diagnostics,
    About,
}

impl Section {
    const ALL: [Self; 4] = [
        Self::General,
        Self::Appearance,
        Self::Diagnostics,
        Self::About,
    ];

    fn label(self) -> SharedString {
        t(match self {
            Self::General => "settings:sections.general",
            Self::Appearance => "settings:sections.appearance",
            Self::Diagnostics => "settings:sections.diagnostics",
            Self::About => "shell:sections.about.label",
        })
    }

    fn title(self) -> SharedString {
        t(match self {
            Self::General => "settings:sections.generalTitle",
            Self::Appearance => "settings:sections.appearanceTitle",
            Self::Diagnostics => "settings:sections.diagnosticsTitle",
            Self::About => "settings:sections.about",
        })
    }

    fn icon(self) -> AssetIcon {
        match self {
            Self::General => AssetIcon::Settings,
            Self::Appearance => AssetIcon::Palette,
            Self::Diagnostics => AssetIcon::Bug,
            Self::About => AssetIcon::Info,
        }
    }
}

fn theme_locale_key(theme_id: &str) -> &'static str {
    match theme_id {
        "auto" => "settings:themes.autoSystemTheme",
        "tokyo-night-storm" => "settings:themes.tokyoNightStorm",
        "tokyo-night-day" => "settings:themes.tokyoNightDayLight",
        "nord" => "settings:themes.nord",
        "dracula" => "settings:themes.dracula",
        "gruvbox" => "settings:themes.gruvboxDark",
        "catppuccin-mocha" => "settings:themes.catppuccinMocha",
        "catppuccin-latte" => "settings:themes.catppuccinLatteLight",
        "custom" => "settings:themes.custom",
        _ => "settings:themes.tokyoNight",
    }
}

fn language_choices() -> Vec<Choice<String>> {
    std::iter::once(Choice::new(
        t("settings:language.system"),
        SYSTEM_LANGUAGE.to_string(),
    ))
    .chain(
        LANGUAGES
            .into_iter()
            .map(|(code, name)| Choice::new(name.to_string(), code.to_string())),
    )
    .collect()
}

fn theme_choices() -> Vec<Choice<String>> {
    theme::theme_options()
        .into_iter()
        .map(|id| Choice::new(t(theme_locale_key(id)), id.to_string()))
        .collect()
}

impl EventEmitter<Notice> for SettingsView {}

pub struct SettingsView {
    models: Models,
    section: Section,
    language: Entity<Choices<String>>,
    theme: Entity<Choices<String>>,
    custom_theme: Entity<CustomThemeEditor>,
    udev_status: UdevStatus,
    udev_note: Option<SharedString>,
    udev_task: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl SettingsView {
    pub fn new(models: Models, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let language = ui::choices(language_choices(), None, window, cx);
        let theme = ui::choices(theme_choices(), None, window, cx);
        let custom_theme = cx.new(|cx| CustomThemeEditor::new(models.clone(), window, cx));
        let subscriptions = vec![
            cx.observe_in(&models.settings, window, |this, _, window, cx| {
                this.sync_choices(window, cx);
                cx.notify();
            }),
            cx.observe(&models.dac, |_, _, cx| cx.notify()),
            cx.observe(&models.updates, |_, _, cx| cx.notify()),
            cx.subscribe_in(&language, window, |this, _, event, window, cx| {
                if let SelectEvent::Confirm(Some(preference)) = event {
                    let preference = preference.clone();
                    this.models.settings.update(cx, |settings, cx| {
                        settings.change(cx, |saved| {
                            saved.language = Some(preference);
                        });
                    });
                    let _ = window;
                }
            }),
            cx.subscribe_in(&theme, window, |this, _, event, window, cx| {
                if let SelectEvent::Confirm(Some(preference)) = event {
                    let preference = preference.clone();
                    this.models.settings.update(cx, |settings, cx| {
                        settings.change(cx, |saved| {
                            if preference == theme::THEME_PREFERENCE_CUSTOM
                                && custom_theme::read_from_settings(saved).is_none()
                            {
                                let captured =
                                    custom_theme::capture_from_palette(&design::palette());
                                custom_theme::write_to_settings(saved, &captured);
                            }
                            saved.theme = preference;
                        });
                    });
                    let _ = window;
                }
            }),
        ];
        let view = Self {
            models,
            section: Section::General,
            language,
            theme,
            custom_theme,
            udev_status: udev::status(),
            udev_note: None,
            udev_task: None,
            _subscriptions: subscriptions,
        };
        view.sync_choices(window, cx);
        view
    }

    fn sync_choices(&self, window: &mut Window, cx: &mut Context<Self>) {
        let (language, theme) = {
            let saved = self.models.settings(cx).get();
            (
                Translator::new(saved.language_preference())
                    .preference()
                    .to_string(),
                theme::normalize_theme(&saved.theme).to_string(),
            )
        };
        ui::set_choices(
            &self.language,
            language_choices(),
            Some(&language),
            window,
            cx,
        );
        ui::set_choices(&self.theme, theme_choices(), Some(&theme), window, cx);
    }

    fn persisted_toggle(
        &self,
        id: &'static str,
        label: SharedString,
        checked: bool,
        apply: fn(&mut glacier_app::settings::AppSettings, bool),
    ) -> Switch {
        let settings = self.models.settings.clone();
        toggle(id, label, checked, move |on, _, cx| {
            settings.update(cx, |settings, cx| {
                settings.change(cx, |saved| apply(saved, on));
            });
        })
    }

    fn card() -> Div {
        ui::card().px(px(16.))
    }

    fn render_nav(&self, cx: &Context<Self>) -> Div {
        let items = Section::ALL
            .into_iter()
            .enumerate()
            .map(|(index, section)| {
                let active = self.section == section;
                let color = if active {
                    design::accent_foreground()
                } else {
                    design::muted()
                };
                Button::new(("settings-nav", index))
                    .ghost()
                    .selected(active)
                    .h(px(38.))
                    .w_full()
                    .px(px(12.))
                    .rounded(px(6.))
                    .accessibility_label(section.label())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.section = section;
                        cx.notify();
                    }))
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
        v_flex().w(px(184.)).flex_none().gap(px(4.)).children(items)
    }

    fn render_general(&self, cx: &Context<Self>) -> Div {
        let saved = self.models.settings(cx).get();
        let live_settings = self.models.settings.clone();
        let live_dac = self.models.dac.clone();
        let live_toggle = toggle(
            "live-apply",
            t("settings:general.liveApply"),
            saved.live_apply,
            move |on, _, cx| {
                live_settings.update(cx, |settings, cx| {
                    settings.change(cx, |saved| saved.live_apply = on);
                });
                if !on {
                    live_dac.update(cx, |dac, cx| dac.end_compare(cx));
                }
            },
        );
        let show_toggle = {
            let settings = self.models.settings.clone();
            toggle(
                "show-graph",
                t("settings:general.showGraph"),
                self.models.settings(cx).show_graph,
                move |on, _, cx| {
                    settings.update(cx, |settings, cx| {
                        settings.show_graph = on;
                        cx.notify();
                    });
                },
            )
        };
        Self::card()
            .child(setting_row(
                t("settings:language.title"),
                t("settings:language.description"),
                ui::select(&self.language, t("settings:language.title"), false).w(px(240.)),
                false,
            ))
            .child(setting_row(
                t("settings:general.autoRead"),
                t("settings:general.autoReadDescription"),
                self.persisted_toggle(
                    "auto-pull",
                    t("settings:general.autoRead"),
                    saved.auto_pull_on_connect,
                    |saved, on| saved.auto_pull_on_connect = on,
                ),
                false,
            ))
            .child(setting_row(
                t("settings:general.verify"),
                t("settings:general.verifyDescription"),
                self.persisted_toggle(
                    "verify-write",
                    t("settings:general.verify"),
                    !saved.skip_push_verification,
                    |saved, on| saved.skip_push_verification = !on,
                ),
                false,
            ))
            .child(setting_row(
                t("settings:general.liveApply"),
                t("settings:general.liveApplyUnavailable"),
                live_toggle,
                false,
            ))
            .child(setting_row(
                t("settings:general.snapFrequency"),
                t("settings:general.snapFrequencyDescription"),
                self.persisted_toggle(
                    "snap-iso",
                    t("settings:general.snapFrequency"),
                    saved.snap_to_iso_frequencies,
                    |saved, on| saved.snap_to_iso_frequencies = on,
                ),
                false,
            ))
            .child(setting_row(
                t("settings:general.floatingGraph"),
                t("settings:general.floatingGraphDescription"),
                self.persisted_toggle(
                    "floating-graph",
                    t("settings:general.floatingGraph"),
                    saved.floating_graph_preview,
                    |saved, on| saved.floating_graph_preview = on,
                ),
                false,
            ))
            .child(setting_row(
                t("settings:general.showGraph"),
                t("settings:general.showGraphDescription"),
                show_toggle,
                true,
            ))
    }

    fn render_appearance(&self, cx: &Context<Self>) -> Div {
        let saved = self.models.settings(cx).get();
        let is_custom = saved.theme == theme::THEME_PREFERENCE_CUSTOM;
        let mode = saved.graph_view_mode();
        let segmented = ui::segmented(
            "graph-view-toggle",
            vec![
                Choice::new(t("settings:appearance.shape"), "shape"),
                Choice::new(t("settings:appearance.level"), "level"),
            ],
            Some(if mode == "level" { "level" } else { "shape" }),
            false,
            {
                let settings = self.models.settings.clone();
                move |value: &str, _, cx| {
                    settings.update(cx, |settings, cx| {
                        settings.change(cx, |saved| {
                            saved.graph_view_mode = Some(value.to_string());
                        });
                    });
                }
            },
        );
        let mut theme_card = Self::card().child(setting_row(
            t("settings:appearance.colorTheme"),
            t("settings:appearance.colorThemeDescription"),
            ui::select(&self.theme, t("settings:appearance.colorTheme"), false).w(px(240.)),
            true,
        ));
        if is_custom {
            theme_card = theme_card.child(self.custom_theme.clone());
        }
        v_flex()
            .w_full()
            .gap(px(24.))
            .child(theme_card)
            .child(Self::card().child(setting_row(
                t("settings:appearance.graphMode"),
                t("settings:appearance.graphModeDescription"),
                segmented.w(px(240.)),
                true,
            )))
    }

    fn run_udev(&mut self, install: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.udev_task.is_some() {
            return;
        }
        let work = cx.background_spawn(async move {
            if install {
                udev::install()
            } else {
                udev::uninstall()
            }
        });
        self.udev_task = Some(cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            let _ = this.update_in(cx, |this, _, cx| {
                this.udev_task = None;
                this.udev_status = udev::status();
                let message = match (install, result) {
                    (true, Ok(())) => t("settings:permissions.installed"),
                    (false, Ok(())) => t("settings:permissions.removed"),
                    (true, Err(error)) => {
                        tr("settings:permissions.installFailed", &[("error", &error)])
                    }
                    (false, Err(error)) => {
                        tr("settings:permissions.removeFailed", &[("error", &error)])
                    }
                };
                this.udev_note = Some(message.clone());
                let notice = if message.to_string().contains("failed")
                    || message.to_string().contains("Failed")
                {
                    Notice::error(message)
                } else {
                    Notice::success(message)
                };
                cx.emit(notice);
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn ask_udev(&mut self, install: bool, window: &mut Window, cx: &mut Context<Self>) {
        let updating = self.udev_status.installed;
        let question = if install {
            Confirm {
                title: t(if updating {
                    "settings:permissions.updateTitle"
                } else {
                    "settings:permissions.installTitle"
                }),
                message: t("settings:permissions.installExplanation"),
                action: t(if updating {
                    "settings:common.update"
                } else {
                    "settings:common.install"
                }),
                danger: false,
            }
        } else {
            let path = self.udev_status.dest_path.clone();
            Confirm {
                title: t("settings:permissions.removeTitle"),
                message: tr("settings:permissions.removeExplanation", &[("path", &path)]),
                action: t("settings:common.remove"),
                danger: true,
            }
        };
        let handler = cx.listener(move |this, _, window, cx| this.run_udev(install, window, cx));
        question.ask(window, cx, handler);
    }

    fn render_udev(&self, cx: &Context<Self>) -> Div {
        let status = &self.udev_status;
        let busy = self.udev_task.is_some();
        let (badge, title, action) = if !status.installed {
            (
                t("settings:permissions.notInstalled"),
                t("settings:permissions.installRule"),
                t("settings:common.install"),
            )
        } else if status.up_to_date {
            (
                t("settings:permissions.configured"),
                t("settings:permissions.active"),
                t("settings:common.reinstall"),
            )
        } else {
            (
                t("settings:permissions.updateAvailable"),
                t("settings:permissions.ruleUpdate"),
                t("settings:common.update"),
            )
        };
        let mut controls = h_flex().items_center().gap(px(8.)).child(
            labeled_button(
                "udev-install",
                if status.installed && status.up_to_date {
                    AssetIcon::RotateCw
                } else {
                    AssetIcon::ShieldPlus
                },
                action,
            )
            .disabled(busy)
            .on_click(cx.listener(|this, _, window, cx| this.ask_udev(true, window, cx))),
        );
        if status.is_removable() {
            controls = controls.child(
                labeled_button("udev-remove", AssetIcon::Trash, t("settings:common.remove"))
                    .ghost()
                    .disabled(busy)
                    .border_1()
                    .border_color(design::destructive().opacity(0.9))
                    .text_color(design::destructive_foreground())
                    .on_click(cx.listener(|this, _, window, cx| this.ask_udev(false, window, cx))),
            );
        }
        let badge = div()
            .flex_none()
            .rounded(px(6.))
            .border_1()
            .border_color(design::input_border())
            .px(px(8.))
            .py(px(2.))
            .text_size(px(TYPE_SMALL))
            .font_medium()
            .line_height(relative(1.6))
            .text_color(design::muted())
            .child(badge);
        let row = h_flex()
            .w_full()
            .flex_wrap()
            .min_h(px(76.))
            .py(px(16.))
            .gap(px(24.))
            .items_center()
            .justify_between()
            .when(self.udev_note.is_some(), |row| {
                row.border_b_1().border_color(design::border_medium())
            })
            .child(
                v_flex()
                    .flex_grow(1.)
                    .flex_shrink(1.)
                    .flex_basis(px(240.))
                    .min_w(px(0.))
                    .gap(px(4.))
                    .child(
                        div()
                            .text_size(px(TYPE_LABEL))
                            .font_weight(FontWeight(500.))
                            .line_height(relative(1.35))
                            .text_color(design::text())
                            .child(title),
                    )
                    .child(
                        h_flex()
                            .items_baseline()
                            .gap(px(4.))
                            .child(small(t("settings:permissions.target"), design::muted()))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .font_family(cx.theme().mono_font_family.clone())
                                    .text_size(px(TYPE_SMALL))
                                    .text_color(design::muted())
                                    .child(status.dest_path.clone()),
                            ),
                    ),
            )
            .child(controls);
        #[allow(unused_mut)]
        let mut section = v_flex()
            .w_full()
            .gap(px(4.))
            .pt(px(4.))
            .pb(px(2.))
            .child(
                h_flex()
                    .w_full()
                    .min_h(px(44.))
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(
                        div()
                            .text_size(px(TYPE_LABEL))
                            .font_semibold()
                            .text_color(design::text())
                            .child(t("settings:permissions.title")),
                    )
                    .child(badge),
            )
            .child(small(t("settings:permissions.description"), design::muted()).max_w(px(400.)))
            .child(row)
            .children(
                self.udev_note
                    .clone()
                    .map(|note| small(note, design::muted())),
            );
        #[cfg(target_os = "linux")]
        {
            section = section.child(
                v_flex()
                    .w_full()
                    .gap(px(12.))
                    .pt(px(16.))
                    .child(small(
                        tr(
                            "device:linuxUdevGuide.introduction",
                            &[("filename", "69-glacier-eq.rules")],
                        ),
                        design::muted(),
                    ))
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                labeled_button(
                                    "udev-copy-command",
                                    AssetIcon::Copy,
                                    t("device:linuxUdevGuide.copyInstallCommand"),
                                )
                                .ghost()
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        let app: &mut App = cx.borrow_mut();
                                        app.write_to_clipboard(ClipboardItem::new_string(
                                            udev::INSTALL_COMMAND.to_string(),
                                        ));
                                        let _ = this;
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                labeled_button(
                                    "udev-save-rules",
                                    AssetIcon::Download,
                                    t("device:linuxUdevGuide.saveRules"),
                                )
                                .ghost()
                                .on_click(cx.listener(
                                    |_this, _, window, cx| {
                                        let home = ["HOME", "USERPROFILE"]
                                            .iter()
                                            .find_map(std::env::var_os)
                                            .map_or_else(std::env::temp_dir, PathBuf::from);
                                        let receiver = {
                                            let app: &mut App = cx.borrow_mut();
                                            app.prompt_for_new_path(
                                                &home,
                                                Some("69-glacier-eq.rules"),
                                            )
                                        };
                                        cx.spawn_in(window, async move |this, cx| {
                                            let Ok(Ok(Some(path))) = receiver.await else {
                                                return;
                                            };
                                            let written = cx
                                                .background_spawn(async move {
                                                    std::fs::write(&path, udev::RULES)
                                                })
                                                .await;
                                            let _ = this.update_in(cx, |_this, window, cx| {
                                                if written.is_err() {
                                                    Notice::error(t(
                                                        "device:linuxUdevGuide.saveFailed",
                                                    ))
                                                    .show(window, cx);
                                                }
                                            });
                                        })
                                        .detach();
                                    },
                                )),
                            ),
                    ),
            );
        }
        section
    }

    fn render_diagnostics(&self, cx: &Context<Self>) -> Div {
        let mut stack = v_flex().w_full().gap(px(24.));
        if self.udev_status.supported {
            stack = stack.child(self.render_udev(cx));
        }
        let log_row = setting_row(
            t("settings:diagnostics.log"),
            t("settings:diagnostics.logDescription"),
            labeled_button(
                "view-diagnostics-logs",
                AssetIcon::Terminal,
                t("settings:diagnostics.viewLog"),
            )
            .secondary()
            .on_click(cx.listener(|this, _, window, cx| {
                DiagnosticsView::open(&this.models, window, cx);
            })),
            true,
        );
        stack = stack.child(Self::card().child(log_row));
        let shortcuts: [(&str, &str); 7] = [
            ("Ctrl/⌘ Z", "settings:shortcuts.undo"),
            ("Ctrl/⌘ Shift Z", "settings:shortcuts.redo"),
            ("Ctrl/⌘ Y", "settings:shortcuts.redo"),
            ("Ctrl/⌘ S", "settings:shortcuts.saveProfile"),
            ("Ctrl/⌘ R", "settings:shortcuts.read"),
            ("Ctrl/⌘ Shift R", "settings:shortcuts.reset"),
            ("Ctrl/⌘ Enter", "settings:shortcuts.write"),
        ];
        let rows = shortcuts
            .into_iter()
            .enumerate()
            .map(|(index, (keys, action))| {
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .py(px(8.))
                    .when(index > 0, |row| {
                        row.border_t_1().border_color(design::border_subtle())
                    })
                    .child(
                        div()
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_size(px(TYPE_CAPTION))
                            .text_color(design::text())
                            .child(keys),
                    )
                    .child(small(t(action), design::muted()))
            });
        stack.child(
            v_flex()
                .w_full()
                .gap(px(8.))
                .pt(px(4.))
                .pb(px(2.))
                .child(
                    div()
                        .text_size(px(TYPE_LABEL))
                        .font_semibold()
                        .text_color(design::text())
                        .child(t("settings:shortcuts.title")),
                )
                .child(v_flex().w_full().children(rows)),
        )
    }

    fn render_updates(&self, cx: &Context<Self>) -> Div {
        let updates = self.models.updates.read(cx);
        let state = &updates.state;
        let version = env!("CARGO_PKG_VERSION");
        let unsupported = matches!(state, UpdateState::Unsupported(_));
        let (description, error, badge, action) = match state {
            UpdateState::Unsupported(reason) => (
                t(reason.key()),
                None,
                Some(t("settings:updates.badgeUnsupported")),
                None,
            ),
            UpdateState::Idle => (
                tr("settings:updates.idle", &[("version", version)]),
                None,
                None,
                Some((t("settings:updates.check"), AssetIcon::RotateCw, false)),
            ),
            UpdateState::Checking => (
                t("settings:updates.checking"),
                None,
                None,
                Some((t("settings:common.checking"), AssetIcon::RotateCw, false)),
            ),
            UpdateState::UpToDate => (
                tr("settings:updates.upToDate", &[("version", version)]),
                None,
                None,
                Some((t("settings:updates.checkAgain"), AssetIcon::RotateCw, false)),
            ),
            UpdateState::Available(update) => (
                tr(
                    "settings:updates.available",
                    &[("version", &update.version)],
                ),
                None,
                Some(t("settings:updates.badgeAvailable")),
                Some((t("settings:updates.download"), AssetIcon::Download, true)),
            ),
            UpdateState::Downloading {
                update, progress, ..
            } => {
                let (fraction, known) = progress.percent();
                let description = if known {
                    let percent = format!("{:.0}", fraction * 100.0);
                    tr(
                        "settings:updates.downloadingPercent",
                        &[("version", &update.version), ("percent", &percent)],
                    )
                } else {
                    tr(
                        "settings:updates.downloading",
                        &[("version", &update.version)],
                    )
                };
                (
                    description,
                    None,
                    None,
                    Some((t("settings:common.working"), AssetIcon::Download, true)),
                )
            }
            UpdateState::Ready { update, .. } => (
                tr("settings:updates.ready", &[("version", &update.version)]),
                None,
                Some(t("settings:updates.badgeAvailable")),
                Some((t("settings:updates.restart"), AssetIcon::RotateCw, true)),
            ),
            UpdateState::Restarting(update) => (
                tr(
                    "settings:updates.restarting",
                    &[("version", &update.version)],
                ),
                None,
                None,
                Some((t("settings:common.working"), AssetIcon::Download, true)),
            ),
            UpdateState::Failed(message) => (
                tr("settings:updates.failed", &[("error", message)]),
                Some(message.clone()),
                None,
                Some((t("settings:updates.retry"), AssetIcon::RotateCw, false)),
            ),
        };
        let busy = matches!(
            state,
            UpdateState::Checking | UpdateState::Downloading { .. } | UpdateState::Restarting(_)
        );
        let hardware_busy =
            matches!(state, UpdateState::Ready { .. }) && self.models.dac(cx).is_busy();
        let title_row = h_flex()
            .items_center()
            .gap(px(8.))
            .child(
                div()
                    .text_size(px(TYPE_LABEL))
                    .font_medium()
                    .line_height(relative(1.35))
                    .text_color(if unsupported {
                        design::muted()
                    } else {
                        design::text()
                    })
                    .child(t("settings:updates.title")),
            )
            .children(badge.map(|text| {
                div()
                    .flex_none()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(design::input_border())
                    .px(px(8.))
                    .py(px(2.))
                    .text_size(px(TYPE_SMALL))
                    .font_medium()
                    .text_color(design::muted())
                    .child(text)
            }));
        let info = v_flex()
            .flex_1()
            .min_w(px(0.))
            .gap(px(4.))
            .child(title_row)
            .child(small(
                description,
                if error.is_some() {
                    design::destructive_foreground()
                } else {
                    design::muted()
                },
            ));
        let button = action.map(|(label, icon, primary)| {
            let button = labeled_button("update-action", icon, label.clone())
                .disabled(busy || hardware_busy || unsupported);
            let button = if primary {
                button.primary()
            } else {
                button.secondary()
            };
            button.on_click(cx.listener(|this, _, window, cx| {
                match this.models.updates.read(cx).state {
                    UpdateState::Idle | UpdateState::UpToDate | UpdateState::Failed(_) => {
                        this.models
                            .updates
                            .update(cx, |updates, cx| updates.check(false, cx));
                    }
                    UpdateState::Available(_) => {
                        this.models
                            .updates
                            .update(cx, |updates, cx| updates.download(cx));
                    }
                    UpdateState::Ready { .. } => {
                        let version = match &this.models.updates.read(cx).state {
                            UpdateState::Ready { update, .. } => update.version.clone(),
                            _ => String::new(),
                        };
                        let handler = cx.listener(|this, _, _, cx| {
                            this.models
                                .updates
                                .update(cx, |updates, cx| updates.install(cx));
                        });
                        Confirm {
                            title: t("settings:updates.restartTitle"),
                            message: tr(
                                "settings:updates.restartExplanation",
                                &[("version", &version)],
                            ),
                            action: t("settings:updates.restart"),
                            danger: false,
                        }
                        .ask(window, cx, handler);
                    }
                    _ => {}
                }
            }))
        });
        let mut card = v_flex()
            .w_full()
            .gap(px(4.))
            .rounded(px(10.))
            .border_1()
            .border_color(if unsupported {
                design::border_subtle()
            } else {
                design::border()
            })
            .bg(design::card())
            .px(px(16.))
            .child(
                h_flex()
                    .w_full()
                    .min_h(px(76.))
                    .py(px(16.))
                    .gap(px(12.))
                    .items_center()
                    .child(
                        Icon::new(if unsupported {
                            AssetIcon::Lock
                        } else {
                            AssetIcon::Download
                        })
                        .with_size(px(20.))
                        .text_color(
                            if matches!(
                                state,
                                UpdateState::Available(_)
                                    | UpdateState::Ready { .. }
                                    | UpdateState::Downloading { .. }
                            ) {
                                design::ring()
                            } else {
                                design::muted()
                            },
                        ),
                    )
                    .child(info)
                    .children(button),
            );
        if let UpdateState::Downloading { progress, .. } = state {
            let (fraction, known) = progress.percent();
            if known {
                card = card.child(
                    div().w_full().mb(px(14.)).child(
                        Progress::new("update-download-bar")
                            .with_size(Size::Size(px(4.)))
                            .value(fraction.clamp(0.0, 1.0) * 100.0)
                            .color(design::ring()),
                    ),
                );
            }
        }
        if let UpdateState::Available(update) = state
            && let Some(notes) = &update.notes
        {
            card = card.child(small(notes.clone(), design::muted()).pb(px(14.)));
        }
        let mut section = v_flex().w_full().child(card);
        if !unsupported {
            section =
                section.child(small(t("settings:updates.privacy"), design::muted()).pt(px(8.)));
        }
        section
    }

    fn render_about(&self, cx: &Context<Self>) -> Div {
        let rows: Vec<(SharedString, SharedString)> = vec![
            (
                t("settings:about.version"),
                format!("v{}", env!("CARGO_PKG_VERSION")).into(),
            ),
            (t("settings:about.platform"), t("settings:about.desktop")),
            (t("settings:about.hardware"), "Savitech SA9312L DSP".into()),
            (t("settings:about.license"), "GPL-3.0-only".into()),
        ];
        let count = rows.len();
        let specs =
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
        let link = |index: usize,
                    href: &'static str,
                    icon: AssetIcon,
                    title: SharedString,
                    desc: SharedString| {
            Button::new(("external-link", index))
                .ghost()
                .h(px(56.))
                .w_full()
                .py(px(12.))
                .rounded(px(0.))
                .border_b_1()
                .border_color(design::border_subtle())
                .accessibility_label(format!("{title}: {desc}"))
                .on_click(move |_, _, cx| cx.open_url(href))
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .gap(px(12.))
                        .child(
                            Icon::new(icon)
                                .with_size(px(22.))
                                .text_color(design::muted()),
                        )
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w(px(0.))
                                .gap(px(2.))
                                .child(div().text_size(px(TYPE_LABEL)).font_medium().child(title))
                                .child(small(desc, design::muted())),
                        )
                        .child(
                            Icon::new(AssetIcon::ExternalLink)
                                .with_size(px(20.))
                                .text_color(design::muted()),
                        ),
                )
        };
        let links = v_flex()
            .w_full()
            .pt(px(4.))
            .pb(px(2.))
            .child(
                div()
                    .text_size(px(TYPE_LABEL))
                    .font_semibold()
                    .text_color(design::text())
                    .child(t("settings:about.links")),
            )
            .child(link(
                0,
                "https://github.com/Bukutsu/glacier-eq",
                AssetIcon::Code,
                t("settings:about.source"),
                t("settings:about.sourceDescription"),
            ))
            .child(link(
                1,
                "https://github.com/Bukutsu/glacier-eq/wiki/Supported-Devices",
                AssetIcon::Cpu,
                t("settings:about.devices"),
                t("settings:about.devicesDescription"),
            ))
            .child(link(
                2,
                "https://github.com/Bukutsu/glacier-eq/wiki/Troubleshooting",
                AssetIcon::Wrench,
                t("settings:about.troubleshooting"),
                t("settings:about.troubleshootingDescription"),
            ))
            .child(link(
                3,
                "https://github.com/Bukutsu/glacier-eq/issues",
                AssetIcon::Bug,
                t("settings:about.reportIssue"),
                t("settings:about.reportIssueDescription"),
            ));
        v_flex()
            .w_full()
            .gap(px(24.))
            .child(
                v_flex()
                    .w_full()
                    .gap(px(4.))
                    .pt(px(4.))
                    .pb(px(2.))
                    .child(
                        div()
                            .text_size(px(TYPE_LABEL))
                            .font_semibold()
                            .text_color(design::text())
                            .child("Glacier EQ"),
                    )
                    .child(small(t("settings:about.description"), design::muted()).max_w(px(400.))),
            )
            .child(self.render_updates(cx))
            .child(specs)
            .child(links)
            .child(small(t("settings:about.howItWorks"), design::muted()))
    }
}

impl Render for SettingsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut column = v_flex().w_full().child(
            div()
                .text_size(px(TYPE_BODY))
                .font_semibold()
                .line_height(relative(1.3))
                .text_color(design::text())
                .mb(px(8.))
                .child(self.section.title()),
        );
        if matches!(self.section, Section::General | Section::Appearance) {
            column =
                column.child(small(t("settings:savedAutomatically"), design::muted()).mb(px(24.)));
        }
        let content = match self.section {
            Section::General => self.render_general(cx),
            Section::Appearance => self.render_appearance(cx),
            Section::Diagnostics => self.render_diagnostics(cx),
            Section::About => self.render_about(cx),
        };
        design::v_scroll("settings-content")
            .size_full()
            .min_h(px(0.))
            .child(
                h_flex()
                    .w_full()
                    .items_start()
                    .gap(px(32.))
                    .child(self.render_nav(cx))
                    .child(v_flex().flex_1().min_w(px(0.)).child(column.child(content))),
            )
    }
}
