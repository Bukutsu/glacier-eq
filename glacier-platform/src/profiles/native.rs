// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Filesystem profile store.

use std::path::Path;

use glacier_core::PEQData;
use glacier_core::profiles::{ProfileStore as CoreProfileStore, StoredProfile};

pub struct ProfileStore(CoreProfileStore);

pub fn store() -> Result<ProfileStore, String> {
    Ok(ProfileStore(CoreProfileStore::new(
        crate::dirs::data_dir()?
    )?))
}

impl ProfileStore {
    pub fn directory(&self) -> &Path {
        self.0.directory()
    }

    pub fn list_detailed(&self) -> Result<(Vec<StoredProfile>, Vec<String>), String> {
        self.0.list_detailed()
    }

    pub fn save(&self, name: &str, peq: &PEQData) -> Result<(), String> {
        self.0.save(name, peq)
    }

    pub fn save_if_absent(&self, name: &str, peq: &PEQData) -> Result<bool, String> {
        self.0.save_if_absent(name, peq)
    }

    pub fn delete(&self, name: &str) -> Result<(), String> {
        self.0.delete(name)
    }

    pub fn rename(&self, from: &str, to: &str) -> Result<(), String> {
        self.0.rename(from, to)
    }
}
