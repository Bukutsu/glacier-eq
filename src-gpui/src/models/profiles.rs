// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Stored EQ profiles.

use glacier_core::PEQData;
use glacier_core::eq::graph::default_peq;
use glacier_core::profiles::{DEFAULT_PROFILE_NAME, StoredProfile, profile_identity_key};
use glacier_platform::profiles::store;
use gpui_kit::*;

use crate::diagnostics::{Level, record};
use crate::i18n::tr;
use crate::ui::Notice;

pub struct Profiles {
    /// The built-in flat EQ first, then the stored ones.
    list: Vec<StoredProfile>,
}

pub enum SaveError {
    /// Another profile has this name.
    Taken,
    Failed(String),
}

impl EventEmitter<Notice> for Profiles {}

fn read_store() -> Result<Vec<StoredProfile>, String> {
    let (stored, warnings) = store()?.list_detailed()?;
    for warning in warnings {
        record(Level::Warn, "profiles", warning);
    }
    let mut list = vec![built_in()];
    list.extend(stored);
    Ok(list)
}

fn built_in() -> StoredProfile {
    StoredProfile {
        name: DEFAULT_PROFILE_NAME.to_string(),
        data: default_peq(),
        modified: None,
    }
}

fn is_same_name(left: &str, right: &str) -> bool {
    profile_identity_key(left) == profile_identity_key(right)
}

impl Profiles {
    pub fn load() -> Self {
        let list = read_store().unwrap_or_else(|error| {
            record(
                Level::Error,
                "profiles",
                format!("Failed to load profiles at startup: {error}"),
            );
            vec![built_in()]
        });
        Self { list }
    }

    pub fn all(&self) -> &[StoredProfile] {
        &self.list
    }

    pub fn stored(&self) -> impl Iterator<Item = &StoredProfile> {
        self.list
            .iter()
            .filter(|profile| profile.modified.is_some())
    }

    pub fn find(&self, name: &str) -> Option<&StoredProfile> {
        self.list.iter().find(|p| is_same_name(&p.name, name))
    }

    pub fn is_stored(&self, name: &str) -> bool {
        self.stored()
            .any(|profile| is_same_name(&profile.name, name))
    }

    /// The built-in profile's name cannot be used, with any extension.
    pub fn is_reserved(name: &str) -> bool {
        let stem = name.split('.').next().unwrap_or("");
        is_same_name(stem, DEFAULT_PROFILE_NAME)
    }

    /// Picks up changes made by other programs. On failure the list stays as
    /// it was: a library that cannot be read is not an empty one.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        match read_store() {
            Ok(list) => self.list = list,
            Err(error) => {
                let message = tr(
                    "library:profiles.failedToLoadProfiles",
                    &[("error", &error)],
                );
                cx.emit(Notice::error(message));
            }
        }
        cx.notify();
    }

    /// Stores an EQ and returns the name it is listed under. Without
    /// `overwrite`, a profile that already exists is left alone.
    pub fn save(
        &mut self,
        name: &str,
        peq: &PEQData,
        overwrite: bool,
        cx: &mut Context<Self>,
    ) -> Result<String, SaveError> {
        let saved = store().and_then(|store| {
            if overwrite {
                store.save(name, peq).map(|()| true)
            } else {
                store.save_if_absent(name, peq)
            }
        });
        match saved {
            Ok(true) => {}
            Ok(false) => return Err(SaveError::Taken),
            Err(error) => {
                record(
                    Level::Error,
                    "profiles",
                    format!("Failed to save profile: {error}"),
                );
                return Err(SaveError::Failed(error));
            }
        }
        self.reload(cx);
        Ok(self.listed_name(name))
    }

    pub fn delete(&mut self, name: &str, cx: &mut Context<Self>) -> Result<(), String> {
        store()?.delete(name)?;
        self.reload(cx);
        Ok(())
    }

    /// Returns the name the profile is listed under afterwards.
    pub fn rename(
        &mut self,
        from: &str,
        to: &str,
        cx: &mut Context<Self>,
    ) -> Result<String, String> {
        store()?.rename(from, to)?;
        self.reload(cx);
        Ok(self.listed_name(to))
    }

    fn listed_name(&self, name: &str) -> String {
        self.find(name)
            .map_or_else(|| name.to_string(), |profile| profile.name.clone())
    }
}
