// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Profiles workspace ported from ProfilesView.tsx and profiles.css.

use std::path::PathBuf;

use glacier_core::autoeq::{parse_autoeq_text, peq_to_autoeq};
#[cfg(not(target_family = "wasm"))]
use glacier_core::profiles::ProfileStore;

use super::*;
use crate::eq::format_db;

#[cfg(target_family = "wasm")]
const WEB_PROFILES_KEY: &str = "glacier-gpui-profiles";

/// Browser-backed profile library. Keeps the file store's case-insensitive
/// identity and storage normalization, with one JSON array in localStorage.
#[cfg(target_family = "wasm")]
pub(super) struct WebProfileStore;

#[cfg(target_family = "wasm")]
#[derive(serde::Serialize, serde::Deserialize)]
struct WebStoredProfile {
    name: String,
    data: PEQData,
    modified: Option<u64>,
}

#[cfg(target_family = "wasm")]
impl WebProfileStore {
    fn new() -> Result<Self, String> {
        Ok(Self)
    }

    fn directory(&self) -> &'static std::path::Path {
        std::path::Path::new("/glacier-eq-web")
    }

    fn entries(&self) -> Result<Vec<WebStoredProfile>, String> {
        match glacier_platform::storage::read_key(WEB_PROFILES_KEY)? {
            None => Ok(Vec::new()),
            Some(raw) => serde_json::from_str(&raw)
                .map_err(|error| format!("Saved profiles are unreadable: {error}")),
        }
    }

    fn write_entries(&self, entries: &[WebStoredProfile]) -> Result<(), String> {
        let raw = serde_json::to_string(entries)
            .map_err(|error| format!("Failed to serialize profiles: {error}"))?;
        glacier_platform::storage::write_key(WEB_PROFILES_KEY, &raw)
    }

    fn validate_name(&self, name: &str) -> Result<String, String> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err("Profile name cannot be empty".to_string());
        }
        if trimmed.chars().count() > 128
            || trimmed.contains('/')
            || trimmed.contains('\\')
            || trimmed == "."
            || trimmed == ".."
        {
            return Err(format!("Invalid profile name: {trimmed}"));
        }
        Ok(trimmed.to_string())
    }

    fn position(&self, entries: &[WebStoredProfile], name: &str) -> Option<usize> {
        let key = profile_identity_key(name);
        entries
            .iter()
            .position(|entry| profile_identity_key(&entry.name) == key)
    }

    fn list_detailed(&self) -> Result<(Vec<StoredProfile>, Vec<String>), String> {
        let profiles = self
            .entries()?
            .into_iter()
            .map(|entry| StoredProfile {
                name: entry.name,
                data: entry.data,
                modified: entry.modified,
            })
            .collect();
        Ok((profiles, Vec::new()))
    }

    /// Web parity for the atomic desktop create: the browser is the only
    /// writer, so check-then-save under the same call is sufficient.
    fn save_if_absent(&self, name: &str, peq: &PEQData) -> Result<bool, String> {
        let key = name.to_lowercase();
        if self
            .entries()?
            .iter()
            .any(|entry| entry.name.to_lowercase() == key)
        {
            return Ok(false);
        }
        self.save(name, peq)?;
        Ok(true)
    }

    fn save(&self, name: &str, peq: &PEQData) -> Result<(), String> {
        let name = self.validate_name(name)?;
        let data = glacier_core::profiles::normalize_for_storage(peq)?;
        let modified = glacier_platform::clock::SystemTime::now()
            .duration_since(glacier_platform::clock::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        let mut entries = self.entries()?;
        let entry = WebStoredProfile {
            name: name.clone(),
            data,
            modified: Some(modified),
        };
        match self.position(&entries, &name) {
            Some(index) => entries[index] = entry,
            None => entries.push(entry),
        }
        self.write_entries(&entries)
    }

    fn delete(&self, name: &str) -> Result<(), String> {
        let mut entries = self.entries()?;
        match self.position(&entries, name) {
            Some(index) => {
                entries.remove(index);
                self.write_entries(&entries)
            }
            None => Err(format!("Profile not found: {name}")),
        }
    }

    fn rename(&self, from: &str, to: &str) -> Result<(), String> {
        let to = self.validate_name(to)?;
        let mut entries = self.entries()?;
        let Some(index) = self.position(&entries, from) else {
            return Err(format!("Profile not found: {from}"));
        };
        if self
            .position(&entries, &to)
            .is_some_and(|other| other != index)
        {
            return Err(format!("A profile named \"{to}\" already exists"));
        }
        entries[index].name = to;
        self.write_entries(&entries)
    }
}

#[cfg(target_family = "wasm")]
pub(super) fn profile_store() -> Result<WebProfileStore, String> {
    WebProfileStore::new()
}

#[cfg(not(target_family = "wasm"))]
pub(super) fn profile_store() -> Result<ProfileStore, String> {
    ProfileStore::new(glacier_platform::dirs::data_dir()?)
}

pub(super) fn default_profile_list() -> Vec<StoredProfile> {
    vec![StoredProfile {
        name: DEFAULT_PROFILE_NAME.to_string(),
        data: default_peq(),
        modified: None,
    }]
}

/// Load the library. Errors are reported to the caller so a failed refresh
/// never masquerades as an empty library (which would rewrite the editor's
/// saved identity). Warnings are recorded in diagnostics, like TS.
pub(super) fn load_profile_list() -> Result<Vec<StoredProfile>, String> {
    let mut list = default_profile_list();
    let store = profile_store()?;
    let (stored, warnings) = store.list_detailed()?;
    for warning in warnings {
        crate::diagnostics::record(crate::diagnostics::Level::Warn, "profiles", warning);
    }
    list.extend(stored);
    Ok(list)
}

pub(super) fn profile_identity_key(name: &str) -> String {
    name.chars()
        .map(|character| {
            if character.is_ascii_uppercase() {
                character.to_ascii_lowercase()
            } else {
                character
            }
        })
        .collect()
}

pub(super) fn is_reserved_profile_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("");
    profile_identity_key(stem) == profile_identity_key(DEFAULT_PROFILE_NAME)
}

fn fuzzy_match(query: &str, text: &str) -> bool {
    crate::online_db::fuzzy_match(query, text)
}

fn paste_profile_name(headphone_name: Option<String>, translator: &Translator) -> String {
    if let Some(name) = headphone_name {
        let trimmed = name.trim();
        if !trimmed.is_empty() && !is_reserved_profile_name(trimmed) {
            return trimmed.to_string();
        }
    }
    translator.text("library:profilesView.importedProfile", &[])
}

fn save_profile_store(name: &str, peq: &PEQData) -> Result<(), String> {
    let store = profile_store()?;
    store.save(name, peq)
}

/// Create a new profile atomically. `Ok(false)` means the identity already
/// exists (possibly created after the library snapshot by another writer),
/// so the caller must ask before overwriting.
fn create_profile_store(name: &str, peq: &PEQData) -> Result<bool, String> {
    let store = profile_store()?;
    store.save_if_absent(name, peq)
}

fn sanitized_export_name(name: &str) -> String {
    let filtered: String = name
        .chars()
        .filter(|character| {
            character.is_alphanumeric()
                || matches!(
                    character,
                    '_' | '-' | '@' | '+' | '&' | '.' | '(' | ')' | ' '
                )
        })
        .collect();
    let sanitized = filtered.trim();
    let stem = if sanitized.is_empty() {
        "eq_profile"
    } else {
        sanitized
    };
    format!("{stem}.txt")
}

fn home_directory() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
}

fn clipboard_text(cx: &mut Context<GlacierApp>) -> Option<String> {
    let app: &App = std::borrow::Borrow::borrow(&*cx);
    app.read_from_clipboard().and_then(|item| item.text())
}

impl GlacierApp {
    pub(super) fn profile_title(&self) -> SharedString {
        if self.selected_preset == PULLED_PROFILE_NAME {
            self.t("library:profiles.pulledFromDac")
        } else {
            SharedString::from(self.selected_preset.clone())
        }
    }

    pub(super) fn page_title(&self) -> SharedString {
        match self.active_tab {
            ActiveTab::Profiles => self.t("shell:navigation.profiles"),
            ActiveTab::Tuning => self.t("shell:navigation.tuning"),
            _ => self.profile_title(),
        }
    }

    pub(super) fn is_dirty(&self) -> bool {
        self.peq != self.editor_clean_peq
    }

    pub(super) fn selected_profile_is_saved(&self) -> bool {
        let key = profile_identity_key(&self.selected_preset);
        self.profiles
            .iter()
            .any(|profile| profile.modified.is_some() && profile_identity_key(&profile.name) == key)
    }

    pub(super) fn profile_status_text(&self) -> SharedString {
        if !self.selected_profile_is_saved() {
            self.t("shell:header.profileUnsaved")
        } else if self.is_dirty() {
            self.t("shell:header.profileModified")
        } else {
            self.t("shell:header.profileSaved")
        }
    }

    fn profile_search_query(&self, cx: &Context<Self>) -> String {
        self.profile_search_input
            .read(cx)
            .value()
            .trim()
            .to_lowercase()
    }

    fn profile_name_value(&self, cx: &Context<Self>) -> String {
        self.profile_name_input.read(cx).value().to_string()
    }

    fn rename_name_value(&self, cx: &Context<Self>) -> String {
        self.rename_input.read(cx).value().to_string()
    }

    pub(super) fn clear_profile_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.profile_search_input.update(cx, |input, cx| {
            input.set_value("", window, cx);
        });
        self.profile_name_input.update(cx, |input, cx| {
            input.set_value("", window, cx);
        });
    }

    pub(super) fn clear_edit_gestures(&mut self) {
        self.drag = None;
        self.input_edit = None;
        self.slider_gesture = None;
        self.last_wheel = None;
    }

    pub(super) fn reload_profiles(&mut self, cx: &mut Context<Self>) {
        let previous = self.profiles.clone();
        let next = match load_profile_list() {
            Ok(next) => next,
            Err(error) => {
                // Keep the last good library; a failed refresh is not an
                // empty one (it would rewrite the editor's saved identity).
                let message = self.tr_args(
                    "library:profiles.failedToLoadProfiles",
                    &[("error", &error)],
                );
                self.show_toast(message, ToastKind::Error, cx);
                return;
            }
        };
        let selected_key = profile_identity_key(&self.selected_preset);
        if let Some(matched) = next
            .iter()
            .find(|profile| profile_identity_key(&profile.name) == selected_key)
        {
            self.selected_preset = matched.name.clone();
        } else {
            let was_saved = previous.iter().any(|profile| {
                profile.modified.is_some() && profile_identity_key(&profile.name) == selected_key
            });
            if was_saved {
                let default_key = profile_identity_key(DEFAULT_PROFILE_NAME);
                let matching = next
                    .iter()
                    .find(|profile| {
                        profile_identity_key(&profile.name) != default_key
                            && self.normalize_active_peq(&profile.data) == self.peq
                    })
                    .cloned();
                if let Some(found) = matching {
                    self.selected_preset = found.name.clone();
                } else {
                    self.selected_preset = DEFAULT_PROFILE_NAME.to_string();
                    self.editor_clean_peq = default_peq();
                }
            }
        }
        self.profiles = next;
        cx.notify();
    }

    fn apply_loaded_profile(
        &mut self,
        name: String,
        data: PEQData,
        clean: PEQData,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.draft_pending() {
            return;
        }
        self.push_undo_snapshot();
        self.peq = data;
        self.editor_clean_peq = clean;
        self.selected_preset = name;
        self.active_band = self
            .peq
            .filters
            .iter()
            .position(|filter| filter.enabled)
            .unwrap_or(0);
        self.save_as_open = false;
        self.rename_from = None;
        self.clear_edit_gestures();
        self.clear_profile_inputs(window, cx);
        self.sync_controls_to_active(window, cx);
        self.sync_preamp_controls(window, cx);
        self.recompute(cx);
        cx.notify();
    }

    fn request_load_profile(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(profile) = self.profiles.get(index).cloned() else {
            return;
        };
        let same =
            profile_identity_key(&profile.name) == profile_identity_key(&self.selected_preset);
        if same && !self.is_dirty() {
            return;
        }
        if self.is_dirty() {
            self.open_confirm(
                ConfirmState {
                    title: self.t("library:loadProfile.discardChanges"),
                    message: self.t("library:loadProfile.discardMessage"),
                    confirm_label: self.t("library:loadProfile.discardAndLoad"),
                    cancel_label: self.t("shell:actions.cancel"),
                    danger: false,
                    action: ConfirmAction::LoadProfile(profile.name),
                },
                cx,
            );
            return;
        }
        self.load_profile_confirmed(&profile.name, window, cx);
    }

    pub(super) fn load_profile_confirmed(
        &mut self,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = profile_identity_key(name);
        let Some(profile) = self
            .profiles
            .iter()
            .find(|profile| profile_identity_key(&profile.name) == key)
            .cloned()
        else {
            return;
        };
        let data = self.normalize_active_peq(&profile.data);
        let clean = data.clone();
        self.apply_loaded_profile(profile.name, data, clean, window, cx);
    }

    fn request_delete_profile(&mut self, name: String, cx: &mut Context<Self>) {
        if profile_identity_key(&name) == profile_identity_key(DEFAULT_PROFILE_NAME) {
            return;
        }
        self.open_confirm(
            ConfirmState {
                title: self.t("library:profiles.deleteProfile"),
                message: self.tr_args("library:profiles.deleteMessage", &[("name", &name)]),
                confirm_label: self.t("library:profiles.delete"),
                cancel_label: self.t("shell:actions.cancel"),
                danger: true,
                action: ConfirmAction::DeleteProfile(name),
            },
            cx,
        );
    }

    pub(super) fn delete_profile_confirmed(
        &mut self,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let deleted_key = profile_identity_key(name);
        let was_selected = profile_identity_key(&self.selected_preset) == deleted_key;
        let result = profile_store().and_then(|store| store.delete(name));
        if let Err(error) = result {
            eprintln!("glacier-eq-gpui: failed to delete profile: {error}");
            self.show_toast(
                self.tr_args(
                    "library:profiles.failedToDeleteProfile",
                    &[("error", &error)],
                ),
                ToastKind::Error,
                cx,
            );
            return;
        }
        self.show_toast(
            self.t("library:profiles.profileDeleted"),
            ToastKind::Success,
            cx,
        );
        self.reload_profiles(cx);
        if was_selected {
            let default = self.normalize_active_peq(&default_peq());
            self.apply_loaded_profile(
                DEFAULT_PROFILE_NAME.to_string(),
                default.clone(),
                default,
                window,
                cx,
            );
            self.clear_profile_inputs(window, cx);
        }
        cx.notify();
    }

    fn open_rename_dialog(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        self.rename_from = Some(name.clone());
        self.rename_input.update(cx, |input, cx| {
            input.set_value(name, window, cx);
        });
        cx.notify();
    }

    pub(super) fn cancel_rename_dialog(&mut self, cx: &mut Context<Self>) {
        self.rename_from = None;
        cx.notify();
    }

    fn can_rename(&self, cx: &Context<Self>) -> bool {
        let Some(from) = self.rename_from.as_deref() else {
            return false;
        };
        let target = self.rename_name_value(cx);
        let target = target.trim();
        if target.is_empty() || target == from || is_reserved_profile_name(target) {
            return false;
        }
        let from_key = profile_identity_key(from);
        let target_key = profile_identity_key(target);
        !self.profiles.iter().any(|profile| {
            profile.modified.is_some()
                && profile_identity_key(&profile.name) == target_key
                && profile_identity_key(&profile.name) != from_key
        })
    }

    pub(super) fn try_rename_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_rename(cx) {
            return;
        }
        let Some(from) = self.rename_from.clone() else {
            return;
        };
        let to = self.rename_name_value(cx).trim().to_string();
        let old_key = profile_identity_key(&from);
        let result = profile_store().and_then(|store| store.rename(&from, &to));
        if let Err(error) = result {
            eprintln!("glacier-eq-gpui: failed to rename profile: {error}");
            self.show_toast(
                self.tr_args(
                    "library:profiles.failedToRenameProfile",
                    &[("error", &error)],
                ),
                ToastKind::Error,
                cx,
            );
            return;
        }
        self.show_toast(
            self.t("library:profiles.profileRenamed"),
            ToastKind::Success,
            cx,
        );
        self.rename_from = None;
        self.reload_profiles(cx);
        if profile_identity_key(&self.selected_preset) == old_key {
            let canonical = self
                .profiles
                .iter()
                .find(|profile| profile_identity_key(&profile.name) == profile_identity_key(&to))
                .map(|profile| profile.name.clone())
                .unwrap_or(to.clone());
            self.selected_preset = canonical;
        }
        let _ = window;
        cx.notify();
    }

    fn request_reset_eq(&mut self, cx: &mut Context<Self>) {
        self.open_confirm(
            ConfirmState {
                title: self.t("editor:reset.title"),
                message: self.t("editor:reset.description"),
                confirm_label: self.t("editor:reset.confirm"),
                cancel_label: self.t("shell:actions.cancel"),
                danger: true,
                action: ConfirmAction::ResetEq,
            },
            cx,
        );
    }

    pub(super) fn reset_eq_confirmed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.push_undo_snapshot();
        let default = self.normalize_active_peq(&default_peq());
        self.peq = default.clone();
        self.editor_clean_peq = default;
        self.selected_preset = DEFAULT_PROFILE_NAME.to_string();
        self.active_band = 0;
        self.save_as_open = false;
        self.clear_edit_gestures();
        self.clear_profile_inputs(window, cx);
        self.sync_controls_to_active(window, cx);
        self.sync_preamp_controls(window, cx);
        self.recompute(cx);
        cx.notify();
    }

    fn begin_save_as(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save_as_open = true;
        // Prefill with the EQ's current name (TS falls back to it on save).
        let prefill = if self.selected_profile_is_saved() {
            String::new()
        } else {
            self.selected_preset.clone()
        };
        self.profile_name_input.update(cx, |input, cx| {
            input.set_value(prefill, window, cx);
        });
        cx.notify();
    }

    /// Save name: the typed name, else the selected preset (TS parity).
    fn effective_save_name(&self, cx: &Context<Self>) -> String {
        let typed = self.profile_name_value(cx).trim().to_string();
        if typed.is_empty() {
            self.selected_preset.trim().to_string()
        } else {
            typed
        }
    }

    fn cancel_save_as(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save_as_open = false;
        self.profile_name_input.update(cx, |input, cx| {
            input.set_value("", window, cx);
        });
        cx.notify();
    }

    fn name_already_saved(&self, name: &str) -> bool {
        let key = profile_identity_key(name);
        self.profiles
            .iter()
            .any(|profile| profile.modified.is_some() && profile_identity_key(&profile.name) == key)
    }

    pub(super) fn try_save_new_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.save_as_open && self.selected_profile_is_saved() {
            return;
        }
        let name = self.effective_save_name(cx);
        let trimmed = name.as_str();
        if trimmed.is_empty() || is_reserved_profile_name(trimmed) {
            return;
        }
        if self.name_already_saved(trimmed) {
            self.open_confirm(
                ConfirmState {
                    title: self.t("library:profiles.overwriteProfile"),
                    message: self.tr_args(
                        "library:profilesView.overwriteWarning",
                        &[("name", trimmed)],
                    ),
                    confirm_label: self.t("library:profiles.overwrite"),
                    cancel_label: self.t("shell:actions.cancel"),
                    danger: true,
                    action: ConfirmAction::OverwriteProfile,
                },
                cx,
            );
            return;
        }
        self.save_new_profile_confirmed(window, cx);
    }

    pub(super) fn save_new_profile_confirmed(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.draft_pending() {
            return;
        }
        let name = self.effective_save_name(cx);
        if name.is_empty() || is_reserved_profile_name(&name) {
            return;
        }
        match create_profile_store(&name, &self.peq) {
            Ok(true) => {}
            Ok(false) => {
                self.show_toast(self.t("library:profiles.nameTaken"), ToastKind::Error, cx);
                return;
            }
            Err(error) => {
                eprintln!("glacier-eq-gpui: failed to save profile: {error}");
                self.show_toast(
                    self.tr_args("library:profiles.failedToSaveProfile", &[("error", &error)]),
                    ToastKind::Error,
                    cx,
                );
                return;
            }
        }
        self.show_toast(
            self.t("library:profiles.profileSaved"),
            ToastKind::Success,
            cx,
        );
        match load_profile_list() {
            Ok(list) => self.profiles = list,
            Err(error) => {
                let message = self.tr_args(
                    "library:profiles.failedToLoadProfiles",
                    &[("error", &error)],
                );
                self.show_toast(message, ToastKind::Error, cx);
            }
        }
        let key = profile_identity_key(&name);
        let canonical = self
            .profiles
            .iter()
            .find(|profile| profile_identity_key(&profile.name) == key)
            .map(|profile| profile.name.clone())
            .unwrap_or(name);
        self.selected_preset = canonical;
        self.editor_clean_peq = self.peq.clone();
        self.save_as_open = false;
        self.clear_edit_gestures();
        self.clear_profile_inputs(window, cx);
        self.sync_draft();
        cx.notify();
    }

    pub(super) fn save_existing_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.draft_pending() {
            return;
        }
        if !self.selected_profile_is_saved() || !self.is_dirty() {
            return;
        }
        let name = self.selected_preset.clone();
        if let Err(error) = save_profile_store(&name, &self.peq) {
            eprintln!("glacier-eq-gpui: failed to save profile: {error}");
            self.show_toast(
                self.tr_args("library:profiles.failedToSaveProfile", &[("error", &error)]),
                ToastKind::Error,
                cx,
            );
            return;
        }
        self.show_toast(
            self.t("library:profiles.profileSaved"),
            ToastKind::Success,
            cx,
        );
        if let Ok(list) = load_profile_list() {
            self.profiles = list;
        }
        self.editor_clean_peq = self.peq.clone();
        self.save_as_open = false;
        self.clear_profile_inputs(window, cx);
        self.sync_draft();
        cx.notify();
    }

    fn copy_current_eq(&mut self, cx: &mut Context<Self>) {
        let normalized = self.normalize_active_peq(&self.peq);
        let text = peq_to_autoeq(&normalized);
        let app: &mut App = cx.borrow_mut();
        app.write_to_clipboard(ClipboardItem::new_string(text));
        self.show_toast(self.t("editor:export.copied"), ToastKind::Success, cx);
    }

    fn export_filename(&self) -> String {
        sanitized_export_name(&self.selected_preset)
    }

    pub(super) fn export_current_eq(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let normalized = self.normalize_active_peq(&self.peq);
        let text = peq_to_autoeq(&normalized);
        let filename = self.export_filename();
        let directory = home_directory();
        let receiver = {
            let app: &mut App = cx.borrow_mut();
            app.prompt_for_new_path(&directory, Some(&filename))
        };
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = receiver.await else {
                return;
            };
            let write_result = glacier_platform::storage::atomic_write(&path, text.as_bytes());
            let _ = this.update_in(cx, |this, _window, cx| {
                if let Err(error) = write_result {
                    eprintln!("glacier-eq-gpui: failed to export EQ file: {error}");
                    this.show_toast(
                        this.tr_args("editor:export.failed", &[("error", &error)]),
                        ToastKind::Error,
                        cx,
                    );
                } else {
                    this.show_toast(this.t("editor:export.success"), ToastKind::Success, cx);
                }
            });
        })
        .detach();
    }

    fn import_profile_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let options = PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(self.t("library:profilesView.import")),
        };
        let receiver = {
            let app: &mut App = cx.borrow_mut();
            app.prompt_for_paths(options)
        };
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = receiver.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let is_txt = path
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| extension.eq_ignore_ascii_case("txt"));
            if !is_txt {
                let _ = this.update_in(cx, |this, _window, cx| {
                    this.show_toast(
                        this.t("library:profilesView.unsupportedFileType"),
                        ToastKind::Error,
                        cx,
                    );
                });
                return;
            }
            let fallback_name = path
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_default();
            let content = cx
                .background_executor()
                .spawn(async move { glacier_platform::files::read_import_file(&path) })
                .await;
            let _ = this.update_in(cx, |this, window, cx| match content {
                Ok(content) => {
                    this.import_autoeq_text(&content, Some(fallback_name), window, cx);
                }
                Err(error) => {
                    let message =
                        this.tr_args("library:profilesView.failedToImport", &[("error", &error)]);
                    this.show_toast(message, ToastKind::Error, cx);
                }
            });
        })
        .detach();
    }

    fn import_from_clipboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = clipboard_text(cx) else {
            self.show_toast(
                self.t("library:profilesView.clipboardIsEmpty"),
                ToastKind::Error,
                cx,
            );
            return;
        };
        if text.trim().is_empty() {
            self.show_toast(
                self.t("library:profilesView.clipboardIsEmpty"),
                ToastKind::Error,
                cx,
            );
            return;
        }
        let fallback = self
            .translator
            .text("library:profilesView.importedProfile", &[]);
        self.import_autoeq_text(&text, Some(fallback), window, cx);
    }

    fn import_autoeq_text(
        &mut self,
        text: &str,
        fallback_name: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (data, headphone_name, warnings) = match parse_autoeq_text(text) {
            Ok(parsed) => parsed,
            Err(error) => {
                crate::diagnostics::record(
                    crate::diagnostics::Level::Error,
                    "profiles",
                    format!("Failed to parse AutoEQ text: {error}"),
                );
                let message =
                    self.tr_args("library:profilesView.failedToImport", &[("error", &error)]);
                self.show_toast(message, ToastKind::Error, cx);
                return;
            }
        };
        let name = paste_profile_name(headphone_name.or(fallback_name), &self.translator);
        self.profile_import = Some(ProfileImportState {
            peq: data,
            warnings,
        });
        self.profile_import_temporary = false;
        self.profile_import_name_input.update(cx, |input, cx| {
            input.set_value(name, window, cx);
        });

        let placeholder = self.t("library:profilesView.selectProfile");
        let mut items = vec![placeholder];
        items.extend(
            self.profiles
                .iter()
                .filter(|profile| profile.modified.is_some())
                .map(|profile| SharedString::from(profile.name.clone())),
        );
        self.profile_import_overwrite_select
            .update(cx, |select, cx| {
                select.set_items(items, window, cx);
            });
        cx.notify();
    }

    pub(super) fn close_profile_import(&mut self, cx: &mut Context<Self>) {
        self.profile_import = None;
        self.profile_import_temporary = false;
        cx.notify();
    }

    fn try_confirm_profile_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.profile_import.is_none() || self.draft_pending() {
            return;
        }
        let temporary = self.profile_import_temporary;
        let name = self
            .profile_import_name_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        if !temporary {
            if name.is_empty() {
                self.show_toast(
                    self.t("library:profilesView.enterANameForTheProfile"),
                    ToastKind::Error,
                    cx,
                );
                return;
            }
            if is_reserved_profile_name(&name) {
                let message = self.tr_args("library:profilesView.reservedName", &[("name", &name)]);
                self.show_toast(message, ToastKind::Error, cx);
                return;
            }
            if self.name_already_saved(&name) {
                let message =
                    self.tr_args("library:profilesView.overwriteMessage", &[("name", &name)]);
                self.open_confirm(
                    ConfirmState {
                        title: self.t("library:profilesView.overwriteTitle"),
                        message,
                        confirm_label: self.t("library:profilesView.overwrite"),
                        cancel_label: self.t("shell:actions.cancel"),
                        danger: true,
                        action: ConfirmAction::ImportOverwriteProfile,
                    },
                    cx,
                );
                return;
            }
        }
        self.apply_profile_import_confirmed(window, cx);
    }

    pub(super) fn apply_profile_import_confirmed(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(import) = self.profile_import.clone() else {
            return;
        };
        if self.draft_pending() {
            return;
        }
        let temporary = self.profile_import_temporary;
        let raw_name = self
            .profile_import_name_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        if temporary {
            let name = if raw_name.is_empty() {
                self.t("library:profilesView.importedEQ").to_string()
            } else {
                raw_name
            };
            let data = self.normalize_active_peq(&import.peq);
            self.push_undo_snapshot();
            self.peq = data;
            self.selected_preset = name.clone();
            self.active_band = self
                .peq
                .filters
                .iter()
                .position(|filter| filter.enabled)
                .unwrap_or(0);
            self.save_as_open = true;
            self.profile_name_input.update(cx, |input, cx| {
                input.set_value(name, window, cx);
            });
            self.profile_search_input.update(cx, |input, cx| {
                input.set_value("", window, cx);
            });
            self.profile_import = None;
            self.profile_import_temporary = false;
            self.clear_edit_gestures();
            self.sync_controls_to_active(window, cx);
            self.sync_preamp_controls(window, cx);
            self.recompute(cx);
            self.show_toast(
                self.t("library:profilesView.appliedToEditorWithoutSaving"),
                ToastKind::Success,
                cx,
            );
            cx.notify();
            return;
        }
        let name = raw_name;
        if name.is_empty() || is_reserved_profile_name(&name) {
            return;
        }
        match create_profile_store(&name, &import.peq) {
            Ok(true) => {}
            Ok(false) => {
                let message = self.tr_args("library:profiles.overwriteWarning", &[("name", &name)]);
                self.show_toast(message, ToastKind::Error, cx);
                return;
            }
            Err(error) => {
                crate::diagnostics::record(
                    crate::diagnostics::Level::Error,
                    "profiles",
                    format!("Failed to save imported profile: {error}"),
                );
                let message =
                    self.tr_args("library:profiles.failedToSaveProfile", &[("error", &error)]);
                self.show_toast(message, ToastKind::Error, cx);
                return;
            }
        }
        match load_profile_list() {
            Ok(list) => self.profiles = list,
            Err(error) => {
                let message = self.tr_args(
                    "library:profiles.failedToLoadProfiles",
                    &[("error", &error)],
                );
                self.show_toast(message, ToastKind::Error, cx);
            }
        }
        let key = profile_identity_key(&name);
        let canonical = self
            .profiles
            .iter()
            .find(|profile| profile_identity_key(&profile.name) == key)
            .map(|profile| profile.name.clone())
            .unwrap_or(name);
        let data = self.normalize_active_peq(&import.peq);
        self.push_undo_snapshot();
        self.peq = data;
        self.editor_clean_peq = self.peq.clone();
        self.selected_preset = canonical.clone();
        self.active_band = self
            .peq
            .filters
            .iter()
            .position(|filter| filter.enabled)
            .unwrap_or(0);
        self.save_as_open = false;
        self.profile_import = None;
        self.profile_import_temporary = false;
        self.clear_edit_gestures();
        self.clear_profile_inputs(window, cx);
        self.sync_controls_to_active(window, cx);
        self.sync_preamp_controls(window, cx);
        self.recompute(cx);
        let message = self.tr_args(
            "library:profilesView.profileSavedNamed",
            &[("name", &canonical)],
        );
        self.show_toast(message, ToastKind::Success, cx);
        cx.notify();
    }

    fn import_type_name(&self, filter_type: glacier_core::FilterType) -> SharedString {
        let key = crate::eq::filter_type_key(filter_type);
        self.t(key)
    }

    pub(super) fn render_profile_import_dialog(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(import) = &self.profile_import else {
            return div().into_any_element();
        };
        let muted = design::muted();
        let foreground = design::text();
        let title = self.t("library:profilesView.importProfile");
        let close_label = self.tr_args("shell:actions.close", &[("title", &title)]);
        let temporary = self.profile_import_temporary;
        let name_value = self.profile_import_name_input.read(cx).value().to_string();
        let name = name_value.trim().to_string();
        let reserved = is_reserved_profile_name(&name);
        let existing = !name.is_empty() && self.name_already_saved(&name);
        let saved_count = self
            .profiles
            .iter()
            .filter(|profile| profile.modified.is_some())
            .count();

        let save_mode = !temporary;
        let editor_mode = temporary;
        let save_label = self.t("library:profilesView.saveProfile");
        let editor_label = self.t("library:profilesView.editorOnly");
        let mut save_button = Button::new("import-mode-save")
            .h(px(36.))
            .rounded(px(6.))
            .flex_1()
            .selected(save_mode)
            .accessibility_label(save_label.clone())
            .on_click(cx.listener(|this, _, _, cx| {
                this.profile_import_temporary = false;
                cx.notify();
            }))
            .child(save_label);
        save_button = if save_mode {
            save_button.secondary()
        } else {
            save_button.ghost()
        };
        let mut editor_button = Button::new("import-mode-editor")
            .h(px(36.))
            .rounded(px(6.))
            .flex_1()
            .selected(editor_mode)
            .accessibility_label(editor_label.clone())
            .on_click(cx.listener(|this, _, _, cx| {
                this.profile_import_temporary = true;
                cx.notify();
            }))
            .child(editor_label);
        editor_button = if editor_mode {
            editor_button.secondary()
        } else {
            editor_button.ghost()
        };
        let mode_group = h_flex()
            .w_full()
            .items_center()
            .gap(px(4.))
            .p(px(4.))
            .rounded(px(6.))
            .border_1()
            .border_color(design::border_subtle())
            .bg(design::field())
            .child(save_button)
            .child(editor_button);

        let mut body = v_flex()
            .w_full()
            .flex_col()
            .gap(px(16.))
            .px(px(24.))
            .pt(px(12.))
            .pb(px(24.))
            .child(mode_group);
        if !temporary {
            let name_label = self.t("library:profilesView.profileName");
            let mut fields = v_flex()
                .w_full()
                .flex_col()
                .gap(px(8.))
                .child(
                    div()
                        .text_size(px(TYPE_LABEL))
                        .font_medium()
                        .text_color(foreground)
                        .child(name_label.clone()),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(36.))
                        .px(px(10.))
                        .flex()
                        .items_center()
                        .rounded(px(6.))
                        .border_1()
                        .border_color(if reserved {
                            design::destructive_foreground()
                        } else {
                            design::input_border()
                        })
                        .bg(design::field())
                        .child(
                            Input::new(&self.profile_import_name_input)
                                .appearance(false)
                                .bordered(false)
                                .focus_bordered(false)
                                .flex_1()
                                .min_w(px(0.))
                                .h_full()
                                .p(px(0.))
                                .text_size(px(TYPE_LABEL))
                                .text_color(foreground)
                                .aria_label(name_label),
                        ),
                );
            if reserved {
                fields = fields.child(
                    div()
                        .text_size(px(TYPE_SMALL))
                        .line_height(relative(1.5))
                        .text_color(design::warning_foreground())
                        .child(
                            self.tr_args("library:profilesView.reservedName", &[("name", &name)]),
                        ),
                );
            }
            if saved_count > 0 {
                let overwrite_label = self.t("library:profilesView.overwriteAnExistingProfile");
                fields = fields
                    .child(
                        div()
                            .text_size(px(TYPE_LABEL))
                            .font_medium()
                            .text_color(foreground)
                            .child(overwrite_label.clone()),
                    )
                    .child(
                        Select::new(&self.profile_import_overwrite_select)
                            .accessibility_label(overwrite_label)
                            .w_full()
                            .h(px(36.))
                            .px(px(10.))
                            .rounded(px(6.))
                            .bg(design::field())
                            .border_color(design::input_border())
                            .text_color(foreground)
                            .text_size(px(TYPE_LABEL)),
                    );
            }
            if existing {
                fields = fields.child(
                    div()
                        .text_size(px(TYPE_SMALL))
                        .line_height(relative(1.5))
                        .text_color(design::warning_foreground())
                        .child(self.t("library:profilesView.overwriteWarning")),
                );
            }
            body = body.child(fields);
        } else {
            body = body.child(
                div()
                    .text_size(px(TYPE_SMALL))
                    .line_height(relative(1.5))
                    .text_color(muted)
                    .child(self.t("library:profilesView.temporaryImportHelp")),
            );
        }

        let active_filters: Vec<&Filter> = import
            .peq
            .filters
            .iter()
            .filter(|filter| filter.enabled)
            .collect();
        if !active_filters.is_empty() {
            let mut list = design::v_scroll("import-filter-list")
                .w_full()
                .max_h(px(160.))
                .gap(px(4.));
            for filter in active_filters {
                let type_name = self.import_type_name(filter.filter_type);
                let summary = self.tr_args(
                    "library:profilesView.filterSummary",
                    &[
                        ("band", &(filter.index + 1).to_string()),
                        ("type", type_name.as_ref()),
                        ("frequency", &filter.freq.to_string()),
                        ("gain", &format!("{:.1}", filter.gain)),
                        ("q", &format!("{:.2}", filter.q)),
                    ],
                );
                list = list.child(
                    div()
                        .text_size(px(TYPE_SMALL))
                        .line_height(relative(1.5))
                        .text_color(muted)
                        .child(summary),
                );
            }
            body = body.child(
                v_flex()
                    .w_full()
                    .flex_col()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(TYPE_LABEL))
                            .font_medium()
                            .text_color(foreground)
                            .child(self.t("library:profilesView.filterPreview")),
                    )
                    .child(list),
            );
        }
        if !import.warnings.is_empty() {
            let mut warnings_list = design::v_scroll("import-warnings-list")
                .w_full()
                .max_h(px(120.))
                .gap(px(4.));
            for warning in &import.warnings {
                warnings_list = warnings_list.child(
                    div()
                        .text_size(px(TYPE_SMALL))
                        .line_height(relative(1.5))
                        .text_color(design::warning_foreground())
                        .child(format!("• {warning}")),
                );
            }
            body = body.child(
                v_flex()
                    .w_full()
                    .flex_col()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(TYPE_LABEL))
                            .font_medium()
                            .text_color(design::warning_foreground())
                            .child(self.t("library:profilesView.importWarnings")),
                    )
                    .child(warnings_list),
            );
        }

        let apply_label = if temporary {
            self.t("library:profilesView.applyToEditor")
        } else {
            self.t("library:profilesView.saveProfile")
        };
        let apply_disabled = !temporary && (name.is_empty() || reserved);
        let cancel_label = self.t("library:profilesView.cancel");
        body = body.child(
            h_flex()
                .w_full()
                .items_center()
                .justify_end()
                .gap(px(8.))
                .child(
                    Button::new("import-confirm")
                        .primary()
                        .disabled(apply_disabled)
                        .h(px(36.))
                        .px(px(12.))
                        .rounded(px(6.))
                        .accessibility_label(apply_label.clone())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.try_confirm_profile_import(window, cx);
                        }))
                        .child(apply_label),
                )
                .child(
                    Button::new("import-cancel")
                        .ghost()
                        .h(px(36.))
                        .px(px(12.))
                        .rounded(px(6.))
                        .accessibility_label(cancel_label.clone())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.close_profile_import(cx);
                        }))
                        .child(cancel_label),
                ),
        );

        div()
            .id("import-profile-backdrop")
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .right(px(0.))
            .bottom(px(0.))
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x00000073))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.close_profile_import(cx)),
            )
            .child(
                v_flex()
                    .focus_trap("import-profile-modal", &self.profile_import_focus)
                    .role(Role::Dialog)
                    .aria_label(title.clone())
                    .w(px(480.))
                    .max_w(px(480.))
                    .max_h(relative(0.85))
                    .overflow_hidden()
                    .rounded(px(10.))
                    .border_1()
                    .border_color(design::border())
                    .bg(design::popover())
                    .shadow_lg()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap(px(16.))
                            .pt(px(20.))
                            .pb(px(12.))
                            .px(px(24.))
                            .child(
                                div()
                                    .text_size(px(TYPE_BODY))
                                    .font_semibold()
                                    .line_height(relative(1.4))
                                    .text_color(foreground)
                                    .child(title),
                            )
                            .child(
                                Button::new("import-close")
                                    .ghost()
                                    .h(px(36.))
                                    .w(px(36.))
                                    .p(px(0.))
                                    .rounded(px(6.))
                                    .accessibility_label(close_label)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.close_profile_import(cx);
                                    }))
                                    .child(
                                        Icon::new(AssetIcon::X)
                                            .with_size(px(16.))
                                            .text_color(muted),
                                    ),
                            ),
                    )
                    .child(
                        design::v_scroll("import-profile-scroll")
                            .flex_1()
                            .min_h(px(0.))
                            .child(body),
                    ),
            )
            .into_any_element()
    }

    /// "Apply to DAC (until restart)": volatile RAM apply with
    /// backup/rollback. Confirms first when the editor has unsaved edits.
    pub(super) fn request_apply_profile_to_ram(
        &mut self,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.connected || !self.sim_hardware_eq() || self.draft_pending() || self.hardware_busy
        {
            return;
        }
        if self
            .selected_sim_device()
            .is_some_and(|device| !device.capabilities.supports_ram_apply)
        {
            return;
        }
        let key = profile_identity_key(&name);
        let Some(profile) = self
            .profiles
            .iter()
            .find(|profile| profile_identity_key(&profile.name) == key)
            .cloned()
        else {
            return;
        };
        let data = self.normalize_active_peq(&profile.data);
        if self.is_dirty() {
            self.open_confirm(
                ConfirmState {
                    title: self.t("device:applyProfileToRam.discardChanges"),
                    message: self.t("device:applyProfileToRam.discardConfirmation"),
                    confirm_label: self.t("device:applyProfileToRam.discardAndApply"),
                    cancel_label: self.t("shell:actions.cancel"),
                    danger: true,
                    action: ConfirmAction::ApplyProfileToRam {
                        name: profile.name,
                        data,
                    },
                },
                cx,
            );
        } else {
            self.apply_profile_to_ram(profile.name, data, window, cx);
        }
    }

    pub(super) fn apply_profile_to_ram(
        &mut self,
        name: String,
        data: PEQData,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.hardware_busy || self.draft_pending() || !self.connected {
            return;
        }
        let expected_revision = self.editor_revision;
        let generation = self.connection_generation;
        if self.selected_real_device_index().is_some() {
            let Some(identity) = self.selected_real_identity() else {
                return;
            };
            let identity_done = identity.clone();
            let data_for_task = data.clone();
            self.run_hardware_task(
                window,
                cx,
                move || async move { crate::hardware::apply_ram(&identity, data_for_task).await },
                move |this, result, window, cx| {
                    if !this.is_current_real(&identity_done, generation) {
                        return;
                    }
                    this.finish_apply_profile_to_ram(
                        result,
                        name,
                        data,
                        expected_revision,
                        window,
                        cx,
                    );
                },
            );
            return;
        }
        let Some(index) = self.selected_sim_device_index() else {
            return;
        };
        let result = if let Some(device) = self.sim_devices.get_mut(index) {
            Ok((device.live_apply(&data), Vec::new()))
        } else {
            Err("Simulated device is no longer available".to_string())
        };
        self.finish_apply_profile_to_ram(result, name, data, expected_revision, window, cx);
    }

    fn finish_apply_profile_to_ram(
        &mut self,
        result: Result<(PEQData, Vec<String>), String>,
        name: String,
        data: PEQData,
        expected_revision: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok((committed, warnings)) => {
                if self.editor_revision == expected_revision {
                    self.push_undo_snapshot();
                    self.peq = committed.clone();
                    self.editor_clean_peq = committed.clone();
                    self.last_pushed_peq = Some(committed);
                    self.selected_preset = name;
                    self.active_band = self
                        .peq
                        .filters
                        .iter()
                        .position(|filter| filter.enabled)
                        .unwrap_or(0);
                    self.save_as_open = false;
                    self.clear_edit_gestures();
                    self.clear_profile_inputs(window, cx);
                    self.sync_controls_to_active(window, cx);
                    self.sync_preamp_controls(window, cx);
                    self.recompute(cx);
                }
                let message = if warnings.is_empty() {
                    self.t("device:applyProfileToRam.appliedProfile")
                } else {
                    self.tr_args(
                        "device:applyProfileToRam.completionWarnings",
                        &[("warnings", &warnings.join(" · "))],
                    )
                };
                self.show_toast(message, ToastKind::Success, cx);
            }
            Err(error) => {
                let message =
                    self.tr_args("device:applyProfileToRam.applyFailed", &[("error", &error)]);
                self.show_toast(message, ToastKind::Error, cx);
            }
        }
        let _ = data;
        cx.notify();
    }

    pub(super) fn use_profile_on_dac(
        &mut self,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.connected || !self.sim_hardware_eq() || self.draft_pending() || self.hardware_busy
        {
            return;
        }
        let key = profile_identity_key(&name);
        let Some(profile) = self
            .profiles
            .iter()
            .find(|profile| profile_identity_key(&profile.name) == key)
            .cloned()
        else {
            return;
        };
        let same =
            profile_identity_key(&profile.name) == profile_identity_key(&self.selected_preset);
        if same && !self.is_dirty() {
            self.request_sim_push(window, cx);
            return;
        }
        if self.is_dirty() {
            self.open_confirm(
                ConfirmState {
                    title: self.t("library:loadProfile.discardChanges"),
                    message: self.t("library:loadProfile.discardMessage"),
                    confirm_label: self.t("library:loadProfile.discardAndLoad"),
                    cancel_label: self.t("shell:actions.cancel"),
                    danger: false,
                    action: ConfirmAction::UseProfileOnDac(profile.name),
                },
                cx,
            );
            return;
        }
        self.load_profile_confirmed(&profile.name, window, cx);
        self.request_sim_push(window, cx);
    }

    fn profile_badge(&self, text: SharedString, modified: bool) -> Div {
        let (border, color) = if modified {
            (
                design::warning_foreground().opacity(0.4),
                design::warning_foreground(),
            )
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

    fn render_profile_preview(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = GraphColors::from_app(cx);
        let curve = self.curve.clone();
        let band_curves = self.band_curves.clone();
        let peq = self.peq.clone();
        let mono_font = cx.theme().mono_font_family.clone();
        let graph_bounds = self.graph_bounds.clone();
        let canvas = canvas(
            move |bounds, _, _| {
                graph_bounds.set(graph::plot_bounds(bounds));
            },
            move |bounds, _, window, cx| {
                let scene = GraphScene {
                    peq: &peq,
                    curve: &curve,
                    band_curves: &band_curves,
                    traces: &[],
                    active_band: usize::MAX,
                    show_handles: false,
                    colors,
                    mono_font: mono_font.clone(),
                };
                graph::paint_graph(bounds, scene, window, cx);
            },
        )
        .size_full();
        div()
            .id("profile-preview")
            .role(Role::Group)
            .aria_label(self.t("library:profilesView.currentEQPreview"))
            .w_full()
            .h_full()
            .relative()
            .child(canvas)
            .into_any_element()
    }

    fn render_profile_list_row(
        &self,
        index: usize,
        profile: &StoredProfile,
        selected: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let is_default =
            profile_identity_key(&profile.name) == profile_identity_key(DEFAULT_PROFILE_NAME);
        let key = profile_identity_key(&profile.name);
        let is_selected = key == profile_identity_key(&self.selected_preset);
        let bands = profile
            .data
            .filters
            .iter()
            .filter(|filter| filter.enabled)
            .count();
        let meta = if is_default {
            self.t("library:profilesView.flatReadOnly")
        } else {
            let band_count = self.tr_args(
                "library:profilesView.bandCount",
                &[("count", &bands.to_string())],
            );
            let preamp = self.tr_args(
                "library:profilesView.preamp",
                &[("gain", &format_db(profile.data.global_gain))],
            );
            SharedString::from(format!("{band_count} · {preamp}"))
        };
        let dirty = self.is_dirty();
        let load_label = if is_selected && dirty {
            self.tr_args(
                "library:profilesView.revertToSaved",
                &[("name", &profile.name)],
            )
        } else {
            self.tr_args(
                "library:profilesView.loadIntoEditor",
                &[("name", &profile.name)],
            )
        };
        let mut load_button = Button::new(("profile-load", index))
            .ghost()
            .flex_1()
            .min_w(px(0.))
            .h(px(52.))
            .px(px(12.))
            .py(px(8.))
            .rounded(px(6.))
            .selected(is_selected)
            .accessibility_label(load_label)
            .on_click(cx.listener(move |this, _, window, cx| {
                this.request_load_profile(index, window, cx);
            }));
        load_button = load_button.child(
            v_flex()
                .w_full()
                .min_w(px(0.))
                .items_start()
                .gap(px(2.))
                .child(
                    h_flex()
                        .min_w(px(0.))
                        .items_center()
                        .gap(px(6.))
                        .child(if is_default {
                            Icon::new(AssetIcon::Lock)
                                .with_size(px(14.))
                                .text_color(design::muted())
                                .into_any_element()
                        } else {
                            div().into_any_element()
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_size(px(TYPE_LABEL))
                                .font_medium()
                                .line_height(relative(1.35))
                                .text_color(if selected {
                                    design::accent_foreground()
                                } else {
                                    design::text()
                                })
                                .child(profile.name.clone()),
                        ),
                )
                .child(
                    div()
                        .min_w(px(0.))
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(TYPE_SMALL))
                        .line_height(relative(1.4))
                        .text_color(design::muted())
                        .child(meta),
                ),
        );

        let mut row = h_flex()
            .w_full()
            .min_w(px(0.))
            .min_h(px(52.))
            .items_center()
            .gap(px(8.))
            .pr(px(4.))
            .rounded(px(6.))
            .bg(if is_selected {
                design::accent()
            } else {
                design::card()
            });
        if is_selected {
            row = row.child(
                div()
                    .absolute()
                    .left(px(0.))
                    .top(px(10.))
                    .bottom(px(10.))
                    .w(px(2.))
                    .rounded(px(2.))
                    .bg(design::primary()),
            );
        }
        row = row.child(load_button);
        if is_selected {
            let badge_text = if dirty {
                self.t("library:profilesView.edited")
            } else {
                self.t("library:profilesView.inEditor")
            };
            row = row.child(self.profile_badge(badge_text, dirty));
        }
        if !is_default && profile.modified.is_some() {
            let rename_label = self.tr_args(
                "library:profilesView.renameLabel",
                &[("name", &profile.name)],
            );
            let delete_label = self.tr_args(
                "library:profilesView.deleteLabel",
                &[("name", &profile.name)],
            );
            let profile_name_rename = profile.name.clone();
            let profile_name_delete = profile.name.clone();
            let profile_name_dac = profile.name.clone();
            let profile_name_ram = profile.name.clone();
            let ram_eligible = self.connected
                && self.sim_hardware_eq()
                && self.selected_sim_device().is_some_and(|device| {
                    device.capabilities.supports_ram_apply
                        && device.controls != Some(glacier_core::device::Controls::Melody)
                });
            let mut actions = h_flex().flex_none().items_center().gap(px(2.));
            if ram_eligible {
                let apply_ram_label = self.tr_args(
                    "library:profilesView.applyToDACTemporarily",
                    &[("name", &profile.name)],
                );
                actions = actions.child(
                    Button::new(("profile-apply-ram", index))
                        .ghost()
                        .h(px(28.))
                        .w(px(28.))
                        .p(px(0.))
                        .rounded(px(6.))
                        .accessibility_label(apply_ram_label.clone())
                        .tooltip(apply_ram_label)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.request_apply_profile_to_ram(profile_name_ram.clone(), window, cx);
                        }))
                        .child(
                            Icon::new(AssetIcon::ArrowLeftRight)
                                .with_size(px(15.))
                                .text_color(design::muted()),
                        ),
                );
            }
            if self.connected && self.sim_hardware_eq() {
                let save_dac_label = self.tr_args(
                    "library:profilesView.saveProfileToDac",
                    &[("name", &profile.name)],
                );
                actions = actions.child(
                    Button::new(("profile-use-dac", index))
                        .ghost()
                        .h(px(28.))
                        .w(px(28.))
                        .p(px(0.))
                        .rounded(px(6.))
                        .accessibility_label(save_dac_label.clone())
                        .tooltip(save_dac_label)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.use_profile_on_dac(profile_name_dac.clone(), window, cx);
                        }))
                        .child(
                            Icon::new(AssetIcon::Save)
                                .with_size(px(15.))
                                .text_color(design::muted()),
                        ),
                );
            }
            actions = actions
                .child(
                    Button::new(("profile-rename", index))
                        .ghost()
                        .h(px(28.))
                        .w(px(28.))
                        .p(px(0.))
                        .rounded(px(6.))
                        .accessibility_label(rename_label.clone())
                        .tooltip(rename_label)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_rename_dialog(profile_name_rename.clone(), window, cx);
                        }))
                        .child(
                            Icon::new(AssetIcon::Pencil)
                                .with_size(px(15.))
                                .text_color(design::muted()),
                        ),
                )
                .child(
                    Button::new(("profile-delete", index))
                        .ghost()
                        .h(px(28.))
                        .w(px(28.))
                        .p(px(0.))
                        .rounded(px(6.))
                        .accessibility_label(delete_label.clone())
                        .tooltip(delete_label)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.request_delete_profile(profile_name_delete.clone(), cx);
                        }))
                        .child(
                            Icon::new(AssetIcon::Trash)
                                .with_size(px(15.))
                                .text_color(design::muted()),
                        ),
                );
            row = row.child(actions);
        }
        row
    }

    pub(super) fn render_profiles_main(&self, cx: &mut Context<Self>) -> Div {
        v_flex()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .bg(design::background())
            .pt(px(56.))
            .px(px(24.))
            .pb(px(24.))
            .gap(px(24.))
            .child(self.render_header(cx))
            .child(
                v_flex()
                    .id("profiles-scroll")
                    .flex_1()
                    .min_h(px(0.))
                    .w_full()
                    .flex_col()
                    .overflow_y_scroll()
                    .track_scroll(&self.profiles_scroll)
                    .child(if self.compact || self.window_width < px(1000.) {
                        v_flex()
                            .w_full()
                            .gap(px(16.))
                            .child(self.render_profiles_library(cx))
                            .child(self.render_profiles_editor(cx))
                    } else {
                        h_flex()
                            .w_full()
                            .items_start()
                            .gap(px(24.))
                            .child(self.render_profiles_library(cx))
                            .child(self.render_profiles_editor(cx))
                    })
                    .vertical_scrollbar(&self.profiles_scroll),
            )
    }

    fn render_profiles_library(&self, cx: &mut Context<Self>) -> Div {
        let saved_count = self
            .profiles
            .iter()
            .filter(|profile| profile.modified.is_some())
            .count();
        let query = self.profile_search_query(cx);
        let filtered: Vec<(usize, &StoredProfile)> = self
            .profiles
            .iter()
            .enumerate()
            .filter(|(_, profile)| query.is_empty() || fuzzy_match(&query, &profile.name))
            .collect();
        let library_title = self.t("library:profilesView.library");
        let saved_note = self.tr_args(
            "library:profilesView.savedCount",
            &[("count", &saved_count.to_string())],
        );
        let paste_label = self.t("library:profilesView.paste");
        let import_label = self.t("library:profilesView.import");
        let search_aria = self.t("library:profilesView.searchProfiles");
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
                                this.import_from_clipboard(window, cx);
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
                                this.import_profile_file(window, cx);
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
        let search_bar = self.profile_search_input.read(cx).value().is_empty();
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
                Input::new(&self.profile_search_input)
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
            let clear_label = self.t("library:profilesView.clearSearch");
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
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.profile_search_input.update(cx, |input, cx| {
                            input.set_value("", window, cx);
                        });
                        cx.notify();
                    }))
                    .child(
                        Icon::new(AssetIcon::X)
                            .with_size(px(14.))
                            .text_color(design::muted()),
                    ),
            );
        }

        let dac_banks = self.render_dac_banks(cx);
        let has_dac_banks = dac_banks.is_some();
        let mut list = v_flex()
            .w_full()
            .min_w(px(0.))
            .flex_col()
            .gap(px(2.))
            .mt(px(12.))
            .px(px(8.));
        if filtered.is_empty() && !query.is_empty() {
            let no_matches = self.t("library:profilesView.noMatchingProfiles");
            let hint = self.t("library:profilesView.noMatchesHint");
            let clear_label = self.t("library:profilesView.clearSearch");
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
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.profile_search_input.update(cx, |input, cx| {
                                    input.set_value("", window, cx);
                                });
                                cx.notify();
                            }))
                            .child(clear_label),
                    ),
            );
        } else {
            let selected_key = profile_identity_key(&self.selected_preset);
            for (index, profile) in filtered {
                let selected = profile_identity_key(&profile.name) == selected_key;
                list = list.child(self.render_profile_list_row(index, profile, selected, cx));
            }
            if query.is_empty() && saved_count == 0 {
                list = list.child(
                    div()
                        .mt(px(12.))
                        .text_size(px(TYPE_SMALL))
                        .line_height(relative(1.5))
                        .text_color(design::muted())
                        .child(self.t("library:profilesView.emptyLibraryHint")),
                );
            }
        }

        let mut footer_left = self.t("library:profilesView.loadHelp");
        if self.settings.live_apply {
            footer_left = self.t("library:profilesView.liveLoadHelp");
        }
        let refresh_label = self.t("library:profilesView.refresh");
        let open_label = self.t("library:profilesView.openFolder");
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
                    .child(self.t("library:profilesView.localProfiles")),
            );
        }
        let _ = has_dac_banks;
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
                                        this.reload_profiles(cx);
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
                                        if let Ok(store) = profile_store() {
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

    fn render_profiles_editor(&self, cx: &mut Context<Self>) -> Div {
        let selected_saved = self.selected_profile_is_saved();
        let selected_is_default = profile_identity_key(&self.selected_preset)
            == profile_identity_key(DEFAULT_PROFILE_NAME);
        let dirty = self.is_dirty();
        let name_value = self.profile_name_value(cx);
        let save_name = {
            let typed = name_value.trim();
            if typed.is_empty() {
                self.selected_preset.trim().to_string()
            } else {
                typed.to_string()
            }
        };
        let reserved_save_name = is_reserved_profile_name(&save_name);
        let overwrite = !save_name.is_empty() && self.name_already_saved(&save_name);
        let show_save_as = (!selected_saved && dirty) || self.save_as_open;
        let can_save = if show_save_as {
            !save_name.is_empty() && !reserved_save_name
        } else {
            selected_saved && dirty
        };
        let editor_state = if dirty {
            if selected_saved {
                self.t("library:profilesView.unsavedChanges")
            } else {
                self.t("library:profilesView.notSaved")
            }
        } else if selected_saved {
            self.t("library:profilesView.saved")
        } else if selected_is_default {
            self.t("library:profilesView.builtIn")
        } else {
            self.t("library:profilesView.notSaved")
        };
        let modified_badge = dirty || (!selected_saved && !selected_is_default);
        let enabled_bands = self
            .peq
            .filters
            .iter()
            .filter(|filter| filter.enabled)
            .count();
        let band_summary = self.tr_args(
            "library:profilesView.bandSummary",
            &[
                ("count", &enabled_bands.to_string()),
                ("preamp", &format_db(self.peq.global_gain)),
            ],
        );
        let save_label = if show_save_as {
            if overwrite {
                self.t("library:profilesView.overwriteProfile")
            } else {
                self.t("library:profilesView.saveProfile")
            }
        } else if dirty {
            self.t("library:profilesView.saveChanges")
        } else {
            self.t("library:profilesView.profileSaved")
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
                    .child(self.t("library:profilesView.inTheEditor")),
            )
            .child(self.profile_badge(editor_state, modified_badge));

        let title = h_flex().w_full().child(
            div()
                .text_size(px(18.))
                .font_semibold()
                .line_height(relative(1.35))
                .text_color(design::text())
                .child(self.profile_title()),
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
            let name_label = self.t("library:profilesView.profileName");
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
                    Input::new(&self.profile_name_input)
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
                form =
                    form.child(
                        div()
                            .text_size(px(TYPE_SMALL))
                            .line_height(relative(1.5))
                            .text_color(design::warning_foreground())
                            .child(self.tr_args(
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
                        .child(self.t("library:profilesView.overwriteWarning")),
                );
            }
            let mut save_button = Button::new("profile-save-new")
                .h(px(36.))
                .px(px(12.))
                .rounded(px(6.))
                .disabled(!can_save)
                .accessibility_label(save_label.clone())
                .on_click(cx.listener(|this, _, window, cx| {
                    this.try_save_new_profile(window, cx);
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
                let cancel_label = self.t("library:profilesView.cancel");
                actions = actions.child(
                    Button::new("profile-save-cancel")
                        .ghost()
                        .h(px(36.))
                        .px(px(12.))
                        .rounded(px(6.))
                        .accessibility_label(cancel_label.clone())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.cancel_save_as(window, cx);
                        }))
                        .child(cancel_label),
                );
            } else if dirty {
                let discard_label = self.t("library:profilesView.discardChanges");
                actions = actions.child(
                    Button::new("profile-save-discard")
                        .ghost()
                        .h(px(36.))
                        .px(px(12.))
                        .rounded(px(6.))
                        .accessibility_label(discard_label.clone())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.request_reset_eq(cx);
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
                    self.t("library:profilesView.saveChanges")
                } else {
                    self.t("library:profilesView.profileSaved")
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
                            this.save_existing_profile(window, cx);
                        }))
                        .child(label),
                );
            }
            let save_as_label = if selected_saved {
                self.t("library:profilesView.saveAsCopy")
            } else {
                self.t("library:profilesView.saveAsNewProfile")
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
                let discard_label = self.t("library:profilesView.discardChanges");
                actions = actions.child(
                    Button::new("profile-discard")
                        .ghost()
                        .h(px(36.))
                        .px(px(12.))
                        .rounded(px(6.))
                        .accessibility_label(discard_label.clone())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.request_reset_eq(cx);
                        }))
                        .child(discard_label),
                );
            }
            card = card.child(actions);
        }

        if self.show_graph {
            card = card.child(
                div()
                    .w_full()
                    .h(px(200.))
                    .mt(px(16.))
                    .pt(px(16.))
                    .border_t_1()
                    .border_color(design::border())
                    .child(self.render_profile_preview(cx)),
            );
        }

        let edit_label = self.t("library:profilesView.editEQ");
        let export_label = self.t("library:profilesView.export");
        let copy_label = self.t("library:profilesView.copy");
        let mut footer = h_flex()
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
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.select_tab(ActiveTab::Eq, cx);
                    }))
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
                        this.export_current_eq(window, cx);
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
                    .on_click(cx.listener(|this, _, _, cx| this.copy_current_eq(cx)))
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
        let _ = &mut footer;
        card.child(footer)
    }

    pub(super) fn render_profile_rename_dialog(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(from) = self.rename_from.clone() else {
            return div().into_any_element();
        };
        let title = self.t("library:profilesView.renameProfile");
        let close_label = self.tr_args("shell:actions.close", &[("title", &title)]);
        let target = self.rename_name_value(cx);
        let target_trimmed = target.trim();
        let reserved = is_reserved_profile_name(target_trimmed);
        let from_key = profile_identity_key(&from);
        let taken = !reserved
            && !target_trimmed.is_empty()
            && self.profiles.iter().any(|profile| {
                profile.modified.is_some()
                    && profile_identity_key(&profile.name) == profile_identity_key(target_trimmed)
                    && profile_identity_key(&profile.name) != from_key
            });
        let can_rename = self.can_rename(cx);
        let name_label = self.t("library:profilesView.profileName");
        let cancel_label = self.t("library:profilesView.cancel");
        let rename_label = self.t("library:profilesView.rename");
        let mut body = v_flex()
            .w_full()
            .pt(px(12.))
            .px(px(24.))
            .pb(px(24.))
            .gap(px(16.))
            .child(
                v_flex()
                    .w_full()
                    .flex_col()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(TYPE_LABEL))
                            .font_medium()
                            .line_height(relative(1.4))
                            .text_color(design::text())
                            .child(name_label.clone()),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(px(36.))
                            .px(px(10.))
                            .flex()
                            .items_center()
                            .rounded(px(6.))
                            .border_1()
                            .border_color(if reserved || taken {
                                design::destructive_foreground()
                            } else {
                                design::input_border()
                            })
                            .bg(design::field())
                            .child(
                                Input::new(&self.rename_input)
                                    .appearance(false)
                                    .bordered(false)
                                    .focus_bordered(false)
                                    .flex_1()
                                    .min_w(px(0.))
                                    .h_full()
                                    .p(px(0.))
                                    .text_size(px(TYPE_LABEL))
                                    .text_color(design::text())
                                    .aria_label(name_label),
                            ),
                    ),
            );
        if reserved {
            body = body.child(
                div()
                    .text_size(px(TYPE_SMALL))
                    .line_height(relative(1.5))
                    .text_color(design::warning_foreground())
                    .child(self.tr_args(
                        "library:profilesView.reservedName",
                        &[("name", target_trimmed)],
                    )),
            );
        } else if taken {
            body = body.child(
                div()
                    .text_size(px(TYPE_SMALL))
                    .line_height(relative(1.5))
                    .text_color(design::warning_foreground())
                    .child(self.t("library:profilesView.nameTaken")),
            );
        }
        body = body.child(
            h_flex()
                .w_full()
                .items_center()
                .justify_end()
                .gap(px(8.))
                .child(
                    Button::new("rename-cancel")
                        .ghost()
                        .h(px(36.))
                        .px(px(12.))
                        .rounded(px(6.))
                        .accessibility_label(cancel_label.clone())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.cancel_rename_dialog(cx);
                        }))
                        .child(cancel_label),
                )
                .child(
                    Button::new("rename-confirm")
                        .primary()
                        .h(px(36.))
                        .px(px(12.))
                        .rounded(px(6.))
                        .disabled(!can_rename)
                        .accessibility_label(rename_label.clone())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.try_rename_profile(window, cx);
                        }))
                        .child(rename_label),
                ),
        );
        div()
            .id("rename-backdrop")
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .right(px(0.))
            .bottom(px(0.))
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x00000073))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.cancel_rename_dialog(cx)),
            )
            .child(
                v_flex()
                    .focus_trap("rename-modal", &self.rename_focus)
                    .role(Role::Dialog)
                    .aria_label(title.clone())
                    .w(px(480.))
                    .max_w(px(480.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(design::border())
                    .bg(design::popover())
                    .shadow_lg()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap(px(16.))
                            .pt(px(24.))
                            .pb(px(12.))
                            .px(px(24.))
                            .child(
                                div()
                                    .text_size(px(TYPE_BODY))
                                    .font_semibold()
                                    .line_height(relative(1.4))
                                    .text_color(design::text())
                                    .child(title),
                            )
                            .child(
                                Button::new("rename-close")
                                    .ghost()
                                    .h(px(36.))
                                    .w(px(36.))
                                    .p(px(0.))
                                    .rounded(px(6.))
                                    .accessibility_label(close_label)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.cancel_rename_dialog(cx);
                                    }))
                                    .child(
                                        Icon::new(AssetIcon::X)
                                            .with_size(px(16.))
                                            .text_color(design::muted()),
                                    ),
                            ),
                    )
                    .child(
                        design::v_scroll("rename-profile-scroll")
                            .flex_1()
                            .min_h(px(0.))
                            .child(body),
                    ),
            )
            .into_any_element()
    }
}
