// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! The Profiles tab: the library, and the EQ being edited as a profile.

use std::cell::Cell;
use std::rc::Rc;

use glacier_app::online::fuzzy_match;
use glacier_core::PEQData;
use glacier_core::autoeq::parse_autoeq_text;
use glacier_core::eq::graph::{filter_type_key, format_db};
use glacier_core::profiles::{DEFAULT_PROFILE_NAME, StoredProfile, profile_identity_key};
use gpui_kit::assets::IconName as AssetIcon;
use gpui_kit::base::{Disableable as _, Selectable as _};
use gpui_kit::component::{
    StyledExt as _, WindowExt as _,
    button::{Button, ButtonVariants},
    h_flex,
    input::{InputEvent, InputState},
    scroll::ScrollableElement as _,
    select::SelectEvent,
    v_flex,
};
use gpui_kit::*;

use super::actions;
use super::banks;
use super::rename::{Labels, Problem, Rename};
use super::shell::OpenEditor;
use crate::design::{self, TYPE_TITLE};
use crate::diagnostics::{Level, record};
use crate::i18n::{t, tr};
use crate::models::{Models, Profiles, SaveError};
use crate::ui::{
    self, Choice, Choices, Confirm, Notice, button, heading, icon_button, small, text_field,
};

fn is_same(left: &str, right: &str) -> bool {
    profile_identity_key(left) == profile_identity_key(right)
}

fn ask_to_overwrite(name: &str) -> Confirm {
    Confirm {
        title: t("library:profiles.overwriteProfile"),
        message: tr("library:profilesView.overwriteMessage", &[("name", name)]),
        action: t("library:profiles.overwrite"),
        danger: true,
    }
}

pub struct ProfilesView {
    models: Models,
    search: Entity<InputState>,
    name: Entity<InputState>,
    /// Asking for a name although the EQ already has a stored one.
    save_as_open: bool,
    /// The EQ the name field was last filled for.
    named_for: String,
    pub(super) graph_bounds: Rc<Cell<Bounds<Pixels>>>,
    scroll: ScrollHandle,
    width: Pixels,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<OpenEditor> for ProfilesView {}

impl ProfilesView {
    pub fn new(models: Models, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = |placeholder: &str, window: &mut Window, cx: &mut Context<Self>| {
            let placeholder = t(placeholder);
            cx.new(|cx| InputState::new(window, cx).placeholder(placeholder))
        };
        let search = input("library:profilesView.searchPlaceholder", window, cx);
        let name = input("library:profilesView.namePlaceholder", window, cx);
        let subscriptions = vec![
            cx.subscribe(&search, |_, _, event, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
            cx.subscribe_in(&name, window, |this, _, event, window, cx| match event {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. } => this.save_new(window, cx),
                _ => {}
            }),
            cx.observe_in(&models.editor, window, |this, _, window, cx| {
                this.follow_name(window, cx);
                cx.notify();
            }),
            cx.observe(&models.profiles, |_, _, cx| cx.notify()),
            cx.observe(&models.dac, |_, _, cx| cx.notify()),
            cx.observe_in(&models.settings, window, |this, _, window, cx| {
                for (key, input) in [
                    ("library:profilesView.searchPlaceholder", &this.search),
                    ("library:profilesView.namePlaceholder", &this.name),
                ] {
                    let placeholder = t(key);
                    input.update(cx, |input, cx| {
                        input.set_placeholder(placeholder, window, cx);
                    });
                }
                cx.notify();
            }),
        ];
        let mut view = Self {
            models,
            search,
            name,
            save_as_open: false,
            named_for: String::new(),
            graph_bounds: Rc::default(),
            scroll: ScrollHandle::new(),
            width: window.viewport_size().width,
            _subscriptions: subscriptions,
        };
        view.follow_name(window, cx);
        view
    }

    fn current_name<'a>(&self, cx: &'a App) -> &'a str {
        self.models.doc(cx).name()
    }

    fn is_stored(&self, cx: &App) -> bool {
        self.models
            .profiles
            .read(cx)
            .is_stored(self.current_name(cx))
    }

    /// Another EQ was loaded: suggest its name if it is not stored yet.
    fn follow_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.current_name(cx).to_string();
        if name == self.named_for {
            return;
        }
        let built_in = Profiles::is_reserved(&name);
        let suggestion = if self.is_stored(cx) || built_in {
            String::new()
        } else {
            name.clone()
        };
        self.named_for = name;
        self.save_as_open = false;
        self.set_name(suggestion, window, cx);
    }

    fn set_name(&self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        self.name
            .update(cx, |input, cx| input.set_value(name, window, cx));
    }

    fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search
            .update(cx, |input, cx| input.set_value("", window, cx));
        cx.notify();
    }

    /// The typed name, or the current one while nothing is typed.
    fn save_name(&self, cx: &App) -> String {
        let typed = self.name.read(cx).value().trim().to_string();
        if typed.is_empty() {
            self.current_name(cx).trim().to_string()
        } else {
            typed
        }
    }

    fn needs_name(&self, cx: &App) -> bool {
        self.save_as_open || (!self.is_stored(cx) && self.models.doc(cx).is_dirty())
    }

    pub fn begin_save_as(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save_as_open = true;
        self.name.update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    fn save_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.save_name(cx);
        let blocked = name.is_empty() || Profiles::is_reserved(&name);
        if blocked || !self.needs_name(cx) || self.models.editor.read(cx).is_locked() {
            return;
        }
        let saved = actions::save_as(&name, false, &self.models, window, cx);
        if let Err(SaveError::Taken) = saved {
            let models = self.models.clone();
            ask_to_overwrite(&name).ask(window, cx, move |_, window, cx| {
                let _ = actions::save_as(&name, true, &models, window, cx);
            });
            return;
        }
        self.save_as_open = false;
        cx.notify();
    }

    // ── Library ───────────────────────────────────────────────────────────

    /// Loads a profile into the editor, asking first if that loses edits.
    fn load(
        &mut self,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl Fn(&Models, &mut Window, &mut App) + 'static,
    ) {
        if self.models.editor.read(cx).is_locked() {
            return;
        }
        let Some(profile) = self.models.profiles.read(cx).find(name).cloned() else {
            return;
        };
        let question = actions::discard_for_profile();
        actions::replacing_edits(
            question,
            &self.models,
            window,
            cx,
            move |models, window, cx| {
                models.editor.update(cx, |editor, cx| {
                    if !is_same(editor.document().name(), &profile.name)
                        || editor.document().is_dirty()
                    {
                        editor.load(&profile.name, &profile.data, cx);
                    }
                });
                then(models, window, cx);
            },
        );
    }

    fn play_temporarily(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(profile) = self.models.profiles.read(cx).find(name) else {
            return;
        };
        let eq = self.models.doc(cx).target().fit(&profile.data);
        let name = profile.name.clone();
        let play = move |models: &Models, _: &mut Window, cx: &mut App| {
            models.dac.update(cx, |dac, cx| {
                dac.play_temporarily(name.clone(), eq.clone(), cx);
            });
        };
        if !self.models.doc(cx).is_dirty() {
            return play(&self.models, window, cx);
        }
        let question = Confirm {
            title: t("device:applyProfileToRam.discardChanges"),
            message: t("device:applyProfileToRam.discardConfirmation"),
            action: t("device:applyProfileToRam.discardAndApply"),
            danger: false,
        };
        actions::ask_about_dac(question, &self.models, window, cx, play);
    }

    fn delete(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let question = Confirm {
            title: t("library:profiles.deleteProfile"),
            message: tr("library:profiles.deleteMessage", &[("name", &name)]),
            action: t("library:profiles.delete"),
            danger: true,
        };
        let confirmed = cx.listener(move |this, _: &(), window, cx| {
            let deleted = this
                .models
                .profiles
                .update(cx, |profiles, cx| profiles.delete(&name, cx));
            if let Err(error) = deleted {
                let args = [("error", error.as_str())];
                let message = tr("library:profiles.failedToDeleteProfile", &args);
                return Notice::error(message).show(window, cx);
            }
            Notice::success(t("library:profiles.profileDeleted")).show(window, cx);
            if is_same(this.current_name(cx), &name) {
                let flat = glacier_core::eq::graph::default_peq();
                this.models.editor.update(cx, |editor, cx| {
                    editor.load(DEFAULT_PROFILE_NAME, &flat, cx);
                });
            }
        });
        question.ask(window, cx, confirmed);
    }

    fn rename(&mut self, from: String, window: &mut Window, cx: &mut Context<Self>) {
        let labels = Labels {
            title: t("library:profilesView.renameProfile"),
            field: t("library:profilesView.profileName"),
            help: None,
            cancel: t("library:profilesView.cancel"),
            rename: t("library:profilesView.rename"),
        };
        let profiles = self.models.profiles.clone();
        let models = self.models.clone();
        let old = from.clone();
        let check = move |name: &str, cx: &App| {
            if name.is_empty() || name == old {
                Err(Problem::Silent)
            } else if Profiles::is_reserved(name) {
                let args = [("name", name)];
                Err(Problem::Explained(tr(
                    "library:profilesView.reservedName",
                    &args,
                )))
            } else if !is_same(name, &old) && profiles.read(cx).is_stored(name) {
                Err(Problem::Explained(t("library:profiles.nameTaken")))
            } else {
                Ok(())
            }
        };
        let current = from.clone();
        Rename::open(
            labels,
            current,
            window,
            cx,
            check,
            move |to, dialog, window, cx| {
                let renamed = models
                    .profiles
                    .update(cx, |profiles, cx| profiles.rename(&from, to, cx));
                match renamed {
                    Ok(name) => {
                        if is_same(models.doc(cx).name(), &from) {
                            models
                                .editor
                                .update(cx, |editor, cx| editor.rename(&name, cx));
                        }
                        window.close_dialog(cx);
                        Notice::success(t("library:profiles.profileRenamed")).show(window, cx);
                    }
                    Err(error) => {
                        let args = [("error", error.as_str())];
                        dialog.error = Some(tr("library:profiles.failedToRenameProfile", &args));
                    }
                }
            },
        );
    }

    // ── Importing ─────────────────────────────────────────────────────────

    fn import_clipboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = cx.read_from_clipboard().and_then(|item| item.text());
        match text.filter(|text| !text.trim().is_empty()) {
            Some(text) => self.import(&text, None, window, cx),
            None => {
                Notice::error(t("library:profilesView.clipboardIsEmpty")).show(window, cx);
            }
        }
    }

    fn import_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let file = super::pick_file(t("library:profilesView.import"), cx);
        cx.spawn_in(window, async move |this, cx| {
            let Some(path) = file.await else {
                return;
            };
            let is_text = path
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("txt"));
            let name = path
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned());
            let content = if is_text {
                cx.background_spawn(async move { glacier_platform::files::read_import_file(&path) })
                    .await
                    .map_err(|error| {
                        tr("library:profilesView.failedToImport", &[("error", &error)])
                    })
            } else {
                Err(t("library:profilesView.unsupportedFileType"))
            };
            let _ = this.update_in(cx, |this, window, cx| match content {
                Ok(content) => this.import(&content, name, window, cx),
                Err(message) => Notice::error(message).show(window, cx),
            });
        })
        .detach();
    }

    fn import(
        &mut self,
        text: &str,
        file_name: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match parse_autoeq_text(text) {
            Ok((eq, name, warnings)) => {
                let name = name
                    .or(file_name)
                    .map(|name| name.trim().to_string())
                    .filter(|name| !name.is_empty() && !Profiles::is_reserved(name))
                    .unwrap_or_else(|| t("library:profilesView.importedProfile").to_string());
                Import::open(self.models.clone(), eq, name, warnings, window, cx);
            }
            Err(error) => {
                record(
                    Level::Error,
                    "profiles",
                    format!("Failed to parse AutoEQ text: {error}"),
                );
                let args = [("error", error.as_str())];
                Notice::error(tr("library:profilesView.failedToImport", &args)).show(window, cx);
            }
        }
    }

    // ── Rendering ─────────────────────────────────────────────────────────

    fn render_profile_list_row(
        &self,
        index: usize,
        profile: &StoredProfile,
        cx: &Context<Self>,
    ) -> Div {
        let name = [("name", profile.name.as_str())];
        let stored = profile.modified.is_some();
        let current = is_same(&profile.name, self.current_name(cx));
        let edited = current && self.models.doc(cx).is_dirty();
        let summary = if stored {
            band_summary(&profile.data)
        } else {
            t("library:profilesView.builtIn")
        };
        let load_label = if edited {
            "library:profilesView.revertToSaved"
        } else {
            "library:profilesView.loadIntoEditor"
        };
        let load = super::row_button(("profile-load", index), cx)
            .accessibility_label(tr(load_label, &name))
            .on_click(cx.listener({
                let name = profile.name.clone();
                move |this, _, window, cx| this.load(&name, window, cx, |_, _, _| {})
            }))
            .child(
                h_flex()
                    .w_full()
                    .min_w(px(0.))
                    .items_center()
                    .gap(px(12.))
                    .child(
                        heading(profile.name.clone())
                            .min_w(px(0.))
                            .whitespace_nowrap()
                            .text_ellipsis(),
                    )
                    .child(
                        small(summary, design::muted())
                            .flex_1()
                            .min_w(px(0.))
                            .whitespace_nowrap()
                            .text_ellipsis(),
                    ),
            );
        let badge = edited.then(|| {
            ui::badge(
                t("library:profilesView.edited"),
                design::warning_foreground(),
            )
        });
        let connected = self.models.dac(cx).connected().filter(|c| c.has_eq());
        let can_play = connected.is_some_and(|connected| {
            connected.device.profile.caps.supports_ram_apply && !connected.live_needs_bank()
        });
        type Action = fn(&mut ProfilesView, &str, &mut Window, &mut Context<ProfilesView>);
        let actions: [(bool, &'static str, AssetIcon, &str, Action); 4] = [
            (
                can_play,
                "profile-apply-ram",
                AssetIcon::Play,
                "library:profilesView.applyToDACTemporarily",
                |this, name, window, cx| this.play_temporarily(name, window, cx),
            ),
            (
                connected.is_some(),
                "profile-use-dac",
                AssetIcon::Save,
                "library:profilesView.saveProfileToDac",
                |this, name, window, cx| this.load(name, window, cx, actions::write_to_dac),
            ),
            (
                true,
                "profile-rename",
                AssetIcon::Pencil,
                "library:profilesView.renameLabel",
                |this, name, window, cx| this.rename(name.to_string(), window, cx),
            ),
            (
                true,
                "profile-delete",
                AssetIcon::Trash,
                "library:profilesView.deleteLabel",
                |this, name, window, cx| this.delete(name.to_string(), window, cx),
            ),
        ];
        let actions = actions
            .into_iter()
            .filter(|(offered, ..)| stored && *offered)
            .map(|(_, id, icon, label, action)| {
                let profile = profile.name.clone();
                icon_button((id, index), icon, tr(label, &name)).on_click(
                    cx.listener(move |this, _, window, cx| action(this, &profile, window, cx)),
                )
            });
        super::selectable_row(current)
            .child(load)
            .children(badge)
            .child(super::row_actions(current).children(actions))
    }

    /// Search and the ways to add profiles.
    fn render_library_toolbar(&self, cx: &Context<Self>) -> Div {
        // Loading a profile can change what is playing, so say so somewhere.
        let hint = t(if self.models.settings(cx).get().live_apply {
            "library:profilesView.liveLoadHelp"
        } else {
            "library:profilesView.loadHelp"
        });
        let refresh = icon_button(
            "profiles-reload",
            AssetIcon::RotateCw,
            t("library:profilesView.refresh"),
        )
        .size(px(design::CONTROL))
        .on_click(cx.listener(|this, _, _, cx| {
            this.models
                .profiles
                .update(cx, |profiles, cx| profiles.reload(cx));
        }));
        // Browsers keep profiles in their own storage, not in a folder.
        let folder = cfg!(not(target_family = "wasm")).then(|| {
            icon_button(
                "profiles-open-folder",
                AssetIcon::Folder,
                t("library:profilesView.openFolder"),
            )
            .size(px(design::CONTROL))
            .on_click(|_, _, cx| {
                if let Ok(store) = glacier_platform::profiles::store() {
                    cx.open_with_system(store.directory());
                }
            })
        });
        let paste = icon_button(
            "profiles-paste",
            AssetIcon::ClipboardPaste,
            t("library:profilesView.paste"),
        )
        .size(px(design::CONTROL))
        .on_click(cx.listener(|this, _, window, cx| this.import_clipboard(window, cx)));
        let import = ui::labeled_button(
            "profiles-import",
            AssetIcon::Upload,
            t("library:profilesView.import"),
        )
        .secondary()
        .ml(px(8.))
        .on_click(cx.listener(|this, _, window, cx| this.import_file(window, cx)));
        h_flex()
            .w_full()
            .flex_none()
            .items_center()
            .child(
                div().flex_1().min_w(px(0.)).child(
                    ui::search_field(&self.search, t("library:profilesView.searchProfiles"))
                        .max_w(px(320.)),
                ),
            )
            .child(ui::help(hint).mr(px(8.)))
            .child(refresh)
            .children(folder)
            .child(paste)
            .child(import)
    }

    fn render_profiles_library(&self, cx: &Context<Self>) -> Div {
        let profiles = self.models.profiles.read(cx).all();
        let query = self.search.read(cx).value().trim().to_lowercase();
        let rows: Vec<Div> = profiles
            .iter()
            .enumerate()
            .filter(|(_, profile)| query.is_empty() || fuzzy_match(&query, &profile.name))
            .map(|(index, profile)| self.render_profile_list_row(index, profile, cx))
            .collect();
        let no_matches = rows.is_empty().then(|| {
            ui::empty_state(
                AssetIcon::Search,
                t("library:profilesView.noMatchingProfiles"),
            )
            .py(px(48.))
            .child(
                button(
                    "profile-search-clear-empty",
                    t("library:profilesView.clearSearch"),
                )
                .secondary()
                .on_click(cx.listener(|this, _, window, cx| this.clear_search(window, cx))),
            )
        });
        let banks = banks::list(&self.models, cx).map(|banks| {
            v_flex()
                .w_full()
                .gap(px(16.))
                .mb(px(6.))
                .child(banks)
                .child(
                    heading(t("library:profilesView.localProfiles"))
                        .px(px(12.))
                        .text_color(design::muted()),
                )
        });
        v_flex()
            .w_full()
            .gap(px(12.))
            .child(self.render_library_toolbar(cx))
            .children(banks)
            .child(v_flex().w_full().gap(px(2.)).children(rows))
            .children(no_matches)
    }

    /// The name to save under, while one is needed.
    fn render_save_as(&self, cx: &Context<Self>) -> Div {
        let name = self.save_name(cx);
        let reserved = Profiles::is_reserved(&name);
        let overwrite = !name.is_empty() && self.models.profiles.read(cx).is_stored(&name);
        let warning = if reserved {
            Some(tr("library:profilesView.reservedName", &[("name", &name)]))
        } else {
            overwrite.then(|| t("library:profilesView.overwriteWarning"))
        };
        let label = t("library:profilesView.profileName");
        let save = t(if overwrite {
            "library:profilesView.overwriteProfile"
        } else {
            "library:profilesView.saveProfile"
        });
        let cancel = if self.save_as_open {
            button("profile-save-cancel", t("library:profilesView.cancel"))
                .ghost()
                .on_click(cx.listener(|this, _, window, cx| {
                    this.save_as_open = false;
                    this.set_name(String::new(), window, cx);
                    cx.notify();
                }))
        } else {
            self.discard_button(cx)
        };
        v_flex()
            .w_full()
            .gap(px(8.))
            .child(heading(label.clone()))
            .child(text_field(&self.name, label, reserved))
            .children(warning.map(|text| small(text, design::warning_foreground())))
            .child(
                h_flex()
                    .w_full()
                    .gap(px(8.))
                    .pt(px(4.))
                    .child(
                        button("profile-save-new", save)
                            .primary()
                            .disabled(name.is_empty() || reserved)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.save_new(window, cx);
                            })),
                    )
                    .child(cancel),
            )
    }

    fn discard_button(&self, cx: &Context<Self>) -> Button {
        button("profile-discard", t("library:profilesView.discardChanges"))
            .ghost()
            .on_click(cx.listener(|this, _, window, cx| {
                actions::reset_editor(&this.models, window, cx);
            }))
    }

    fn render_save_actions(&self, cx: &Context<Self>) -> Div {
        let stored = self.is_stored(cx);
        let dirty = self.models.doc(cx).is_dirty();
        let save = (stored && dirty).then(|| {
            button("profile-save", t("library:profilesView.saveChanges"))
                .primary()
                .on_click(cx.listener(|this, _, window, cx| {
                    actions::save_changes(&this.models, window, cx);
                }))
        });
        let save_as = button(
            "profile-begin-save-as",
            t(if stored {
                "library:profilesView.saveAsCopy"
            } else {
                "library:profilesView.saveAsNewProfile"
            }),
        )
        .secondary()
        .on_click(cx.listener(|this, _, window, cx| this.begin_save_as(window, cx)));
        h_flex()
            .w_full()
            .flex_wrap()
            .gap(px(8.))
            .children(save)
            .child(save_as)
            .children(dirty.then(|| self.discard_button(cx)))
    }

    /// The EQ in the editor, as a profile.
    fn render_profiles_editor(&self, stacked: bool, cx: &Context<Self>) -> impl IntoElement {
        let doc = self.models.doc(cx);
        let state = if self.is_stored(cx) {
            doc.is_dirty()
                .then_some("library:profilesView.unsavedChanges")
        } else if Profiles::is_reserved(self.current_name(cx)) && !doc.is_dirty() {
            None
        } else {
            Some("library:profilesView.notSaved")
        };
        let icons = h_flex()
            .flex_none()
            .child(
                icon_button(
                    "profile-edit-eq",
                    AssetIcon::SlidersHorizontal,
                    t("library:profilesView.editEQ"),
                )
                .on_click(cx.listener(|_, _, _, cx| cx.emit(OpenEditor))),
            )
            .child(
                icon_button(
                    "profile-copy",
                    AssetIcon::Copy,
                    t("library:profilesView.copy"),
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    actions::copy_eq(&this.models, window, cx);
                })),
            );
        let title = h_flex()
            .w_full()
            .items_start()
            .gap(px(8.))
            .child(
                v_flex()
                    .flex_1()
                    .min_w(px(0.))
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(TYPE_TITLE))
                            .font_medium()
                            .line_height(relative(1.4))
                            .text_color(design::text())
                            .child(super::header::eq_title(&self.models, cx)),
                    )
                    .child(small(band_summary(doc.peq()), design::muted())),
            )
            .child(icons);
        let graph = self.models.settings(cx).show_graph.then(|| {
            div().w_full().h(px(200.)).child(super::static_graph(
                &self.models,
                Vec::new(),
                t("library:profilesView.currentEQPreview"),
                self.graph_bounds.clone(),
                cx,
            ))
        });
        let content = v_flex()
            .w_full()
            .px(px(16.))
            .py(px(14.))
            .gap(px(16.))
            .child(title)
            .children(
                state
                    .map(|state| h_flex().child(ui::badge(t(state), design::warning_foreground()))),
            )
            .children(graph)
            .child(if self.needs_name(cx) {
                self.render_save_as(cx)
            } else {
                self.render_save_actions(cx)
            });
        super::inspector("profiles-inspector", stacked).child(content)
    }
}

/// How many bands an EQ has, and its preamp.
fn band_summary(eq: &PEQData) -> SharedString {
    let bands = eq.filters.iter().filter(|filter| filter.enabled).count();
    tr(
        "library:profilesView.bandSummary",
        &[
            ("count", &bands.to_string()),
            ("preamp", &format_db(eq.global_gain)),
        ],
    )
}

impl Render for ProfilesView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.width = window.viewport_size().width;
        let cx = &*cx;
        let stacked = super::is_stacked(self.width);
        let page = v_flex()
            .id("profiles-scroll")
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .min_h(px(0.))
            .px(px(20.))
            .pb(px(20.))
            .gap(px(16.))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(self.render_profiles_library(cx))
            .children(stacked.then(|| self.render_profiles_editor(true, cx)))
            .vertical_scrollbar(&self.scroll);
        h_flex()
            .size_full()
            .min_h(px(0.))
            .child(page)
            .children((!stacked).then(|| self.render_profiles_editor(false, cx)))
    }
}

/// Decides what happens to an imported EQ: a new profile, an existing one, or
/// just the editor.
struct Import {
    models: Models,
    eq: PEQData,
    warnings: Vec<String>,
    editor_only: bool,
    name: Entity<InputState>,
    existing: Entity<Choices<String>>,
    _subscriptions: [Subscription; 2],
}

impl Import {
    fn open(
        models: Models,
        eq: PEQData,
        name: String,
        warnings: Vec<String>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let existing: Vec<_> = models
            .profiles
            .read(cx)
            .stored()
            .map(|profile| Choice::new(profile.name.clone(), profile.name.clone()))
            .collect();
        let existing = ui::choices(existing, None, window, cx);
        let view = cx.new(|cx| {
            let name = cx.new(|cx| InputState::new(window, cx).default_value(name));
            Self {
                _subscriptions: [
                    cx.subscribe_in(&name, window, |this: &mut Self, _, event, window, cx| {
                        match event {
                            InputEvent::Change => cx.notify(),
                            InputEvent::PressEnter { .. } => this.apply(window, cx),
                            _ => {}
                        }
                    }),
                    cx.subscribe_in(&existing, window, |this, _, event, window, cx| {
                        if let SelectEvent::Confirm(Some(name)) = event {
                            let name = name.clone();
                            this.name
                                .update(cx, |input, cx| input.set_value(name, window, cx));
                            cx.notify();
                        }
                    }),
                ],
                models,
                eq,
                warnings,
                editor_only: false,
                name,
                existing,
            }
        });
        ui::open_dialog(
            t("library:profilesView.importProfile"),
            480.,
            view,
            window,
            cx,
        );
    }

    fn typed_name(&self, cx: &App) -> String {
        self.name.read(cx).value().trim().to_string()
    }

    fn apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.models.editor.read(cx).is_locked() {
            return;
        }
        let name = self.typed_name(cx);
        if self.editor_only {
            let name = if name.is_empty() {
                t("library:profilesView.importedEQ").to_string()
            } else {
                name
            };
            window.close_dialog(cx);
            self.models
                .editor
                .update(cx, |editor, cx| editor.load_unsaved(&name, &self.eq, cx));
            Notice::success(t("library:profilesView.appliedToEditorWithoutSaving"))
                .show(window, cx);
            return;
        }
        if name.is_empty() || Profiles::is_reserved(&name) {
            return;
        }
        if self.models.profiles.read(cx).is_stored(&name) {
            let handler_name = name.clone();
            let handler =
                cx.listener(move |this, _, window, cx| this.save(&handler_name, true, window, cx));
            ask_to_overwrite(&name).ask(window, cx, handler);
        } else {
            self.save(&name, false, window, cx);
        }
    }

    fn save(&mut self, name: &str, overwrite: bool, window: &mut Window, cx: &mut Context<Self>) {
        let saved = self.models.profiles.update(cx, |profiles, cx| {
            profiles.save(name, &self.eq, overwrite, cx)
        });
        let notice = match saved {
            Ok(name) => {
                window.close_dialog(cx);
                self.models
                    .editor
                    .update(cx, |editor, cx| editor.load(&name, &self.eq, cx));
                let args = [("name", name.as_str())];
                Notice::success(tr("library:profilesView.profileSavedNamed", &args))
            }
            Err(SaveError::Taken) => Notice::error(t("library:profiles.nameTaken")),
            Err(SaveError::Failed(error)) => {
                let args = [("error", error.as_str())];
                Notice::error(tr("library:profiles.failedToSaveProfile", &args))
            }
        };
        notice.show(window, cx);
    }

    fn mode_button(
        &self,
        id: &'static str,
        label: &str,
        editor_only: bool,
        cx: &Context<Self>,
    ) -> Button {
        let selected = self.editor_only == editor_only;
        let button = button(id, t(label))
            .flex_1()
            .selected(selected)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.editor_only = editor_only;
                cx.notify();
            }));
        if selected {
            button.secondary()
        } else {
            button.ghost()
        }
    }

    fn render_name(&self, name: &str, cx: &Context<Self>) -> Div {
        let label = t("library:profilesView.profileName");
        let reserved = Profiles::is_reserved(name) && !name.is_empty();
        let profiles = self.models.profiles.read(cx);
        let warning = if reserved {
            Some(tr("library:profilesView.reservedName", &[("name", name)]))
        } else {
            profiles
                .is_stored(name)
                .then(|| t("library:profilesView.overwriteWarning"))
        };
        let existing = profiles.stored().next().is_some().then(|| {
            let label = t("library:profilesView.overwriteAnExistingProfile");
            v_flex()
                .w_full()
                .gap(px(8.))
                .child(heading(label.clone()))
                .child(ui::select(&self.existing, label, false))
        });
        v_flex()
            .w_full()
            .gap(px(8.))
            .child(heading(label.clone()))
            .child(text_field(&self.name, label, reserved))
            .children(existing)
            .children(warning.map(|text| small(text, design::warning_foreground())))
    }

    fn render_filters(&self) -> Option<Div> {
        let lines: Vec<_> = self
            .eq
            .filters
            .iter()
            .filter(|filter| filter.enabled)
            .map(|filter| {
                let kind = t(filter_type_key(filter.filter_type));
                tr(
                    "library:profilesView.filterSummary",
                    &[
                        ("band", &(filter.index + 1).to_string()),
                        ("type", &kind),
                        ("frequency", &filter.freq.to_string()),
                        ("gain", &format!("{:.1}", filter.gain)),
                        ("q", &format!("{:.2}", filter.q)),
                    ],
                )
            })
            .collect();
        section(
            "import-filter-list",
            t("library:profilesView.filterPreview"),
            design::text(),
            lines,
            design::muted(),
        )
    }
}

/// A titled, scrolling list of lines, or nothing if there are none.
fn section(
    id: &'static str,
    title: SharedString,
    title_color: Hsla,
    lines: Vec<SharedString>,
    color: Hsla,
) -> Option<Div> {
    if lines.is_empty() {
        return None;
    }
    let list = design::v_scroll(id)
        .w_full()
        .max_h(px(160.))
        .gap(px(4.))
        .children(lines.into_iter().map(|line| small(line, color)));
    Some(
        v_flex()
            .w_full()
            .gap(px(8.))
            .child(heading(title).text_color(title_color))
            .child(list),
    )
}

impl Render for Import {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cx = &*cx;
        let name = self.typed_name(cx);
        let invalid = !self.editor_only && (name.is_empty() || Profiles::is_reserved(&name));
        let modes = h_flex()
            .w_full()
            .items_center()
            .gap(px(4.))
            .p(px(4.))
            .rounded(px(design::CARD_RADIUS))
            .bg(design::field())
            .child(self.mode_button(
                "import-mode-save",
                "library:profilesView.saveProfile",
                false,
                cx,
            ))
            .child(self.mode_button(
                "import-mode-editor",
                "library:profilesView.editorOnly",
                true,
                cx,
            ));
        let destination = if self.editor_only {
            small(
                t("library:profilesView.temporaryImportHelp"),
                design::muted(),
            )
        } else {
            self.render_name(&name, cx)
        };
        let warnings = section(
            "import-warnings-list",
            t("library:profilesView.importWarnings"),
            design::warning_foreground(),
            self.warnings
                .iter()
                .map(|warning| format!("• {warning}").into())
                .collect(),
            design::warning_foreground(),
        );
        let apply = t(if self.editor_only {
            "library:profilesView.applyToEditor"
        } else {
            "library:profilesView.saveProfile"
        });
        v_flex()
            .w_full()
            .gap(px(16.))
            .child(modes)
            .child(destination)
            .children(self.render_filters())
            .children(warnings)
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        button("import-cancel", t("library:profilesView.cancel"))
                            .ghost()
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        button("import-confirm", apply)
                            .primary()
                            .disabled(invalid)
                            .on_click(cx.listener(|this, _, window, cx| this.apply(window, cx))),
                    ),
            )
    }
}
