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
    Icon, Sizable as _, StyledExt as _, WindowExt as _,
    button::{Button, ButtonVariants},
    h_flex,
    input::{Input, InputEvent, InputState},
    scroll::ScrollableElement as _,
    select::SelectEvent,
    v_flex,
};
use gpui_kit::*;

use super::actions;
use super::banks;
use super::rename::{Labels, Problem, Rename};
use super::shell::OpenEditor;
use crate::design::{self, TYPE_BODY, TYPE_LABEL, TYPE_SMALL};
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
        let dirty = self.models.doc(cx).is_dirty();
        let bands = profile.data.filters.iter().filter(|f| f.enabled).count();
        let meta = if stored {
            let bands = bands.to_string();
            let gain = format_db(profile.data.global_gain);
            let bands = tr("library:profilesView.bandCount", &[("count", &bands)]);
            let preamp = tr("library:profilesView.preamp", &[("gain", &gain)]);
            format!("{bands} · {preamp}").into()
        } else {
            t("library:profilesView.flatReadOnly")
        };
        let load_label = if current && dirty {
            "library:profilesView.revertToSaved"
        } else {
            "library:profilesView.loadIntoEditor"
        };
        let lock = (!stored).then(|| {
            Icon::new(AssetIcon::Lock)
                .with_size(px(14.))
                .text_color(design::muted())
        });
        let load = Button::new(("profile-load", index))
            .ghost()
            .flex_1()
            .min_w(px(0.))
            .h(px(52.))
            .px(px(12.))
            .py(px(8.))
            .rounded(px(6.))
            .selected(current)
            .accessibility_label(tr(load_label, &name))
            .on_click(cx.listener({
                let name = profile.name.clone();
                move |this, _, window, cx| this.load(&name, window, cx, |_, _, _| {})
            }))
            .child(
                v_flex()
                    .w_full()
                    .min_w(px(0.))
                    .items_start()
                    .gap(px(2.))
                    .child(
                        h_flex()
                            .w_full()
                            .min_w(px(0.))
                            .items_center()
                            .gap(px(6.))
                            .children(lock)
                            .child(
                                heading(profile.name.clone())
                                    .flex_1()
                                    .min_w(px(0.))
                                    .whitespace_nowrap()
                                    .text_ellipsis(),
                            ),
                    )
                    .child(
                        small(meta, design::muted())
                            .min_w(px(0.))
                            .whitespace_nowrap()
                            .text_ellipsis(),
                    ),
            );
        let badge = current.then(|| {
            let key = if dirty {
                "library:profilesView.edited"
            } else {
                "library:profilesView.inEditor"
            };
            badge(t(key), dirty)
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
                AssetIcon::ArrowLeftRight,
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
            .child(
                h_flex()
                    .flex_none()
                    .items_center()
                    .gap(px(2.))
                    .children(actions),
            )
    }

    fn render_profiles_library(&self, cx: &Context<Self>) -> Div {
        let saved_count = self
            .models
            .profiles
            .read(cx)
            .all()
            .iter()
            .filter(|profile| profile.modified.is_some())
            .count();
        let query = self.search.read(cx).value().trim().to_lowercase();
        let filtered: Vec<(usize, &StoredProfile)> = self
            .models
            .profiles
            .read(cx)
            .all()
            .iter()
            .enumerate()
            .filter(|(_, profile)| query.is_empty() || fuzzy_match(&query, &profile.name))
            .collect();
        let library_title = t("library:profilesView.library");
        let saved_note = tr(
            "library:profilesView.savedCount",
            &[("count", &saved_count.to_string())],
        );
        let paste_label = t("library:profilesView.paste");
        let import_label = t("library:profilesView.import");
        let search_aria = t("library:profilesView.searchProfiles");
        let mut header = h_flex()
            .w_full()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .mb(px(16.));
        header = header
            .child(
                h_flex()
                    .max_w_full()
                    .flex_wrap()
                    .items_baseline()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(TYPE_BODY))
                            .font_semibold()
                            .line_height(relative(1.4))
                            .text_color(design::text())
                            .child(library_title),
                    )
                    .child(
                        div()
                            .text_size(px(TYPE_SMALL))
                            .line_height(relative(1.5))
                            .text_color(design::muted())
                            .child(saved_note),
                    ),
            )
            .child(
                h_flex()
                    .max_w_full()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        Button::new("profiles-paste")
                            .ghost()
                            .h(px(36.))
                            .px(px(10.))
                            .rounded(px(6.))
                            .accessibility_label(paste_label.clone())
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.import_clipboard(window, cx);
                            }))
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(
                                        Icon::new(AssetIcon::ClipboardPaste)
                                            .with_size(px(16.))
                                            .text_color(design::text()),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(TYPE_LABEL))
                                            .font_medium()
                                            .text_color(design::text())
                                            .child(paste_label),
                                    ),
                            ),
                    )
                    .child(
                        Button::new("profiles-import")
                            .secondary()
                            .h(px(36.))
                            .px(px(12.))
                            .rounded(px(6.))
                            .accessibility_label(import_label.clone())
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.import_file(window, cx);
                            }))
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(Icon::new(AssetIcon::Upload).with_size(px(16.)))
                                    .child(
                                        div()
                                            .text_size(px(TYPE_LABEL))
                                            .font_medium()
                                            .child(import_label),
                                    ),
                            ),
                    ),
            );
        let search_bar = self.search.read(cx).value().is_empty();
        let mut search = div()
            .w_full()
            .h(px(36.))
            .relative()
            .rounded(px(6.))
            .border_1()
            .border_color(design::input_border())
            .bg(design::field())
            .child(
                div().absolute().left(px(12.)).top(px(10.)).child(
                    Icon::new(AssetIcon::Search)
                        .with_size(px(16.))
                        .text_color(design::muted()),
                ),
            )
            .child(
                Input::new(&self.search)
                    .appearance(false)
                    .bordered(false)
                    .focus_bordered(false)
                    .w_full()
                    .h_full()
                    .pl(px(36.))
                    .pr(px(36.))
                    .text_size(px(TYPE_LABEL))
                    .text_color(design::text())
                    .aria_label(search_aria),
            );
        if !search_bar {
            let clear_label = t("library:profilesView.clearSearch");
            search = search.child(
                Button::new("profile-search-clear")
                    .ghost()
                    .absolute()
                    .right(px(5.))
                    .top(px(5.))
                    .h(px(26.))
                    .w(px(26.))
                    .p(px(0.))
                    .rounded(px(6.))
                    .accessibility_label(clear_label)
                    .on_click(cx.listener(|this, _, window, cx| this.clear_search(window, cx)))
                    .child(
                        Icon::new(AssetIcon::X)
                            .with_size(px(14.))
                            .text_color(design::muted()),
                    ),
            );
        }

        let dac_banks = banks::list(&self.models, cx);
        let mut list = v_flex()
            .w_full()
            .min_w(px(0.))
            .flex_col()
            .gap(px(2.))
            .mt(px(12.))
            .px(px(8.));
        if filtered.is_empty() && !query.is_empty() {
            let no_matches = t("library:profilesView.noMatchingProfiles");
            let hint = t("library:profilesView.noMatchesHint");
            let clear_label = t("library:profilesView.clearSearch");
            list = list.child(
                v_flex()
                    .w_full()
                    .items_start()
                    .gap(px(8.))
                    .py(px(20.))
                    .child(
                        div()
                            .text_size(px(TYPE_LABEL))
                            .font_medium()
                            .text_color(design::text())
                            .child(no_matches),
                    )
                    .child(
                        div()
                            .text_size(px(TYPE_SMALL))
                            .line_height(relative(1.5))
                            .text_color(design::muted())
                            .child(hint),
                    )
                    .child(
                        Button::new("profile-search-clear-empty")
                            .ghost()
                            .h(px(36.))
                            .px(px(12.))
                            .rounded(px(6.))
                            .accessibility_label(clear_label.clone())
                            .on_click(
                                cx.listener(|this, _, window, cx| this.clear_search(window, cx)),
                            )
                            .child(clear_label),
                    ),
            );
        } else {
            for (index, profile) in filtered {
                list = list.child(self.render_profile_list_row(index, profile, cx));
            }
            if query.is_empty() && saved_count == 0 {
                list = list.child(
                    div()
                        .mt(px(12.))
                        .text_size(px(TYPE_SMALL))
                        .line_height(relative(1.5))
                        .text_color(design::muted())
                        .child(t("library:profilesView.emptyLibraryHint")),
                );
            }
        }

        let mut footer_left = t("library:profilesView.loadHelp");
        if self.models.settings(cx).get().live_apply {
            footer_left = t("library:profilesView.liveLoadHelp");
        }
        let refresh_label = t("library:profilesView.refresh");
        let open_label = t("library:profilesView.openFolder");
        let mut library = v_flex()
            .flex_basis(px(0.))
            .flex_grow(1.4)
            .flex_shrink(1.)
            .min_w(px(0.))
            .rounded(px(10.))
            .border_1()
            .border_color(design::border())
            .bg(design::card())
            .p(px(16.))
            .child(header)
            .child(search);
        if let Some(banks) = dac_banks {
            library = library.child(banks).child(
                div()
                    .mt(px(16.))
                    .mb(px(4.))
                    .text_size(px(TYPE_SMALL))
                    .font_medium()
                    .text_color(design::muted())
                    .child(t("library:profilesView.localProfiles")),
            );
        }
        library
            .child(
                design::v_scroll("profile-list-scroll")
                    .w_full()
                    .max_h(px(440.))
                    .child(list),
            )
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .mt(px(16.))
                    .pt(px(12.))
                    .border_t_1()
                    .border_color(design::border())
                    .child(
                        div()
                            .id("profiles-footer-hint")
                            .test_support()
                            .min_w(px(0.))
                            .text_size(px(TYPE_SMALL))
                            .line_height(relative(1.5))
                            .text_color(design::muted())
                            .child(footer_left),
                    )
                    .child(
                        h_flex()
                            .flex_none()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                Button::new("profiles-reload")
                                    .ghost()
                                    .h(px(36.))
                                    .px(px(10.))
                                    .rounded(px(6.))
                                    .accessibility_label(refresh_label.clone())
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.models
                                            .profiles
                                            .update(cx, |profiles, cx| profiles.reload(cx));
                                    }))
                                    .child(
                                        h_flex()
                                            .items_center()
                                            .gap(px(6.))
                                            .child(
                                                Icon::new(AssetIcon::RotateCw)
                                                    .with_size(px(16.))
                                                    .text_color(design::text()),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(TYPE_LABEL))
                                                    .font_medium()
                                                    .text_color(design::text())
                                                    .child(refresh_label),
                                            ),
                                    ),
                            )
                            .child(
                                Button::new("profiles-open-folder")
                                    .ghost()
                                    .h(px(36.))
                                    .px(px(10.))
                                    .rounded(px(6.))
                                    .accessibility_label(open_label.clone())
                                    .on_click(|_, _, cx| {
                                        if let Ok(store) = glacier_platform::profiles::store() {
                                            cx.open_with_system(store.directory());
                                        }
                                    })
                                    .child(
                                        h_flex()
                                            .items_center()
                                            .gap(px(6.))
                                            .child(
                                                Icon::new(AssetIcon::Folder)
                                                    .with_size(px(16.))
                                                    .text_color(design::text()),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(TYPE_LABEL))
                                                    .font_medium()
                                                    .text_color(design::text())
                                                    .child(open_label),
                                            ),
                                    ),
                            ),
                    ),
            )
    }

    fn render_profiles_editor(&self, cx: &Context<Self>) -> Div {
        let selected_saved = self.is_stored(cx);
        let selected_is_default = Profiles::is_reserved(self.current_name(cx));
        let dirty = self.models.doc(cx).is_dirty();
        let save_name = self.save_name(cx);
        let reserved_save_name = Profiles::is_reserved(&save_name);
        let overwrite =
            !save_name.is_empty() && self.models.profiles.read(cx).is_stored(&save_name);
        let show_save_as = self.needs_name(cx);
        let can_save = if show_save_as {
            !save_name.is_empty() && !reserved_save_name
        } else {
            selected_saved && dirty
        };
        let editor_state = if dirty {
            if selected_saved {
                t("library:profilesView.unsavedChanges")
            } else {
                t("library:profilesView.notSaved")
            }
        } else if selected_saved {
            t("library:profilesView.saved")
        } else if selected_is_default {
            t("library:profilesView.builtIn")
        } else {
            t("library:profilesView.notSaved")
        };
        let modified_badge = dirty || (!selected_saved && !selected_is_default);
        let enabled_bands = self
            .models
            .doc(cx)
            .peq()
            .filters
            .iter()
            .filter(|filter| filter.enabled)
            .count();
        let band_summary = tr(
            "library:profilesView.bandSummary",
            &[
                ("count", &enabled_bands.to_string()),
                ("preamp", &format_db(self.models.doc(cx).peq().global_gain)),
            ],
        );
        let save_label = if show_save_as {
            if overwrite {
                t("library:profilesView.overwriteProfile")
            } else {
                t("library:profilesView.saveProfile")
            }
        } else if dirty {
            t("library:profilesView.saveChanges")
        } else {
            t("library:profilesView.profileSaved")
        };

        let header = h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .mb(px(12.))
            .child(
                div()
                    .text_size(px(TYPE_SMALL))
                    .font_medium()
                    .line_height(relative(1.5))
                    .text_color(design::muted())
                    .child(t("library:profilesView.inTheEditor")),
            )
            .child(badge(editor_state, modified_badge));

        let title = h_flex().w_full().child(
            div()
                .text_size(px(18.))
                .font_semibold()
                .line_height(relative(1.35))
                .text_color(design::text())
                .child(super::header::eq_title(&self.models, cx)),
        );
        let summary = div()
            .mt(px(4.))
            .text_size(px(TYPE_SMALL))
            .line_height(relative(1.5))
            .text_color(design::muted())
            .child(band_summary);

        let mut card = v_flex()
            .flex_basis(px(0.))
            .flex_grow(1.0)
            .flex_shrink(1.)
            .min_w(px(300.))
            .rounded(px(10.))
            .border_1()
            .border_color(design::border())
            .bg(design::card())
            .p(px(16.))
            .child(header)
            .child(title)
            .child(summary);

        if show_save_as {
            let name_label = t("library:profilesView.profileName");
            let name_aria = name_label.clone();
            let mut form = v_flex().w_full().flex_col().gap(px(8.)).mt(px(16.)).child(
                div()
                    .text_size(px(TYPE_LABEL))
                    .font_medium()
                    .line_height(relative(1.4))
                    .text_color(design::text())
                    .child(name_label),
            );
            let input_container = div()
                .w_full()
                .h(px(36.))
                .px(px(10.))
                .flex()
                .items_center()
                .rounded(px(6.))
                .border_1()
                .border_color(if reserved_save_name {
                    design::destructive_foreground()
                } else {
                    design::input_border()
                })
                .bg(design::field())
                .child(
                    Input::new(&self.name)
                        .appearance(false)
                        .bordered(false)
                        .focus_bordered(false)
                        .flex_1()
                        .min_w(px(0.))
                        .h_full()
                        .p(px(0.))
                        .text_size(px(TYPE_LABEL))
                        .text_color(design::text())
                        .aria_label(name_aria),
                );
            form = form.child(input_container);
            if reserved_save_name {
                form = form.child(
                    div()
                        .text_size(px(TYPE_SMALL))
                        .line_height(relative(1.5))
                        .text_color(design::warning_foreground())
                        .child(tr(
                            "library:profilesView.reservedName",
                            &[("name", &save_name)],
                        )),
                );
            } else if overwrite {
                form = form.child(
                    div()
                        .text_size(px(TYPE_SMALL))
                        .line_height(relative(1.5))
                        .text_color(design::warning_foreground())
                        .child(t("library:profilesView.overwriteWarning")),
                );
            }
            let mut save_button = Button::new("profile-save-new")
                .h(px(36.))
                .px(px(12.))
                .rounded(px(6.))
                .disabled(!can_save)
                .accessibility_label(save_label.clone())
                .on_click(cx.listener(|this, _, window, cx| {
                    this.save_new(window, cx);
                }))
                .child(save_label);
            save_button = save_button.primary();
            let mut actions = h_flex()
                .w_full()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .mt(px(16.))
                .child(save_button);
            if self.save_as_open {
                let cancel_label = t("library:profilesView.cancel");
                actions = actions.child(
                    Button::new("profile-save-cancel")
                        .ghost()
                        .h(px(36.))
                        .px(px(12.))
                        .rounded(px(6.))
                        .accessibility_label(cancel_label.clone())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.save_as_open = false;
                            this.set_name(String::new(), window, cx);
                            cx.notify();
                        }))
                        .child(cancel_label),
                );
            } else if dirty {
                let discard_label = t("library:profilesView.discardChanges");
                actions = actions.child(
                    Button::new("profile-save-discard")
                        .ghost()
                        .h(px(36.))
                        .px(px(12.))
                        .rounded(px(6.))
                        .accessibility_label(discard_label.clone())
                        .on_click(cx.listener(|this, _, window, cx| {
                            actions::reset_editor(&this.models, window, cx);
                        }))
                        .child(discard_label),
                );
            }
            form = form.child(actions);
            card = card.child(form);
        } else {
            let mut actions = h_flex()
                .w_full()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .mt(px(16.));
            if selected_saved {
                let label = if dirty {
                    t("library:profilesView.saveChanges")
                } else {
                    t("library:profilesView.profileSaved")
                };
                actions = actions.child(
                    Button::new("profile-save")
                        .primary()
                        .h(px(36.))
                        .px(px(12.))
                        .rounded(px(6.))
                        .disabled(!can_save)
                        .accessibility_label(label.clone())
                        .on_click(cx.listener(|this, _, window, cx| {
                            actions::save_changes(&this.models, window, cx);
                        }))
                        .child(label),
                );
            }
            let save_as_label = if selected_saved {
                t("library:profilesView.saveAsCopy")
            } else {
                t("library:profilesView.saveAsNewProfile")
            };
            let mut save_as_button = Button::new("profile-begin-save-as")
                .h(px(36.))
                .px(px(12.))
                .rounded(px(6.))
                .accessibility_label(save_as_label.clone())
                .on_click(cx.listener(|this, _, window, cx| {
                    this.begin_save_as(window, cx);
                }))
                .child(save_as_label);
            save_as_button = if selected_saved {
                save_as_button.secondary()
            } else {
                save_as_button.primary()
            };
            actions = actions.child(save_as_button);
            if dirty {
                let discard_label = t("library:profilesView.discardChanges");
                actions = actions.child(
                    Button::new("profile-discard")
                        .ghost()
                        .h(px(36.))
                        .px(px(12.))
                        .rounded(px(6.))
                        .accessibility_label(discard_label.clone())
                        .on_click(cx.listener(|this, _, window, cx| {
                            actions::reset_editor(&this.models, window, cx);
                        }))
                        .child(discard_label),
                );
            }
            card = card.child(actions);
        }

        if self.models.settings(cx).show_graph {
            card = card.child(
                div()
                    .w_full()
                    .h(px(200.))
                    .mt(px(16.))
                    .pt(px(16.))
                    .border_t_1()
                    .border_color(design::border())
                    .child(super::static_graph(
                        &self.models,
                        Vec::new(),
                        t("library:profilesView.currentEQPreview"),
                        self.graph_bounds.clone(),
                        cx,
                    )),
            );
        }

        let edit_label = t("library:profilesView.editEQ");
        let export_label = t("library:profilesView.export");
        let copy_label = t("library:profilesView.copy");
        let footer =
            h_flex()
                .w_full()
                .items_center()
                .gap(px(4.))
                .mt(px(12.))
                .child(
                    Button::new("profile-edit-eq")
                        .ghost()
                        .h(px(36.))
                        .px(px(10.))
                        .rounded(px(6.))
                        .accessibility_label(edit_label.clone())
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(OpenEditor)))
                        .child(
                            h_flex()
                                .items_center()
                                .gap(px(8.))
                                .child(
                                    Icon::new(AssetIcon::Pencil)
                                        .with_size(px(16.))
                                        .text_color(design::text()),
                                )
                                .child(
                                    div()
                                        .text_size(px(TYPE_LABEL))
                                        .font_medium()
                                        .text_color(design::text())
                                        .child(edit_label),
                                ),
                        ),
                )
                .child(
                    Button::new("profile-export")
                        .ghost()
                        .h(px(36.))
                        .px(px(10.))
                        .rounded(px(6.))
                        .accessibility_label(export_label.clone())
                        .on_click(cx.listener(|this, _, window, cx| {
                            actions::export_eq(&this.models, window, cx);
                        }))
                        .child(
                            h_flex()
                                .items_center()
                                .gap(px(8.))
                                .child(
                                    Icon::new(AssetIcon::Share)
                                        .with_size(px(16.))
                                        .text_color(design::text()),
                                )
                                .child(
                                    div()
                                        .text_size(px(TYPE_LABEL))
                                        .font_medium()
                                        .text_color(design::text())
                                        .child(export_label),
                                ),
                        ),
                )
                .child(
                    Button::new("profile-copy")
                        .ghost()
                        .h(px(36.))
                        .px(px(10.))
                        .rounded(px(6.))
                        .accessibility_label(copy_label.clone())
                        .on_click(cx.listener(|this, _, window, cx| {
                            actions::copy_eq(&this.models, window, cx)
                        }))
                        .child(
                            h_flex()
                                .items_center()
                                .gap(px(8.))
                                .child(
                                    Icon::new(AssetIcon::Copy)
                                        .with_size(px(16.))
                                        .text_color(design::text()),
                                )
                                .child(
                                    div()
                                        .text_size(px(TYPE_LABEL))
                                        .font_medium()
                                        .text_color(design::text())
                                        .child(copy_label),
                                ),
                        ),
                );
        card.child(footer)
    }
}

fn badge(text: SharedString, warn: bool) -> Div {
    let (border, color) = if warn {
        let color = design::warning_foreground();
        (color.opacity(0.4), color)
    } else {
        (design::input_border(), design::muted())
    };
    div()
        .flex_none()
        .rounded(px(6.))
        .border_1()
        .border_color(border)
        .px(px(8.))
        .py(px(2.))
        .text_size(px(TYPE_SMALL))
        .font_medium()
        .line_height(relative(1.6))
        .text_color(color)
        .child(text)
}

impl Render for ProfilesView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.width = window.viewport_size().width;
        let cx = &*cx;
        let stacked = self.width < px(1000.);
        v_flex()
            .id("profiles-scroll")
            .size_full()
            .min_h(px(0.))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(
                if stacked {
                    v_flex().gap(px(16.))
                } else {
                    h_flex().items_start().gap(px(24.))
                }
                .w_full()
                .child(self.render_profiles_library(cx))
                .child(self.render_profiles_editor(cx)),
            )
            .vertical_scrollbar(&self.scroll)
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
            .rounded(px(6.))
            .border_1()
            .border_color(design::border_subtle())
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
            .px(px(24.))
            .pt(px(12.))
            .pb(px(24.))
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
