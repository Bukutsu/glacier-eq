// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Browser profile store: one JSON array in localStorage.

use std::path::Path;

use glacier_core::PEQData;
use glacier_core::profiles::{ProfileList, StoredProfile};

const WEB_PROFILES_KEY: &str = "glacier-gpui-profiles";

pub struct ProfileStore;

pub fn store() -> Result<ProfileStore, String> {
    Ok(ProfileStore)
}

fn modified_now() -> Option<u64> {
    crate::clock::SystemTime::now()
        .duration_since(crate::clock::UNIX_EPOCH)
        .ok()
        .map(|elapsed| elapsed.as_millis() as u64)
}

impl ProfileStore {
    fn load_list(&self) -> Result<ProfileList, String> {
        match crate::storage::read_key(WEB_PROFILES_KEY)? {
            None => Ok(ProfileList::default()),
            Some(raw) => serde_json::from_str::<Vec<StoredProfile>>(&raw)
                .map(ProfileList::new)
                .map_err(|error| format!("Saved profiles are unreadable: {error}")),
        }
    }

    fn persist(&self, list: &ProfileList) -> Result<(), String> {
        let raw = serde_json::to_string(list.entries())
            .map_err(|error| format!("Failed to serialize profiles: {error}"))?;
        crate::storage::write_key(WEB_PROFILES_KEY, &raw)
    }

    pub fn directory(&self) -> &Path {
        Path::new("/glacier-eq-web")
    }

    pub fn list_detailed(&self) -> Result<(Vec<StoredProfile>, Vec<String>), String> {
        Ok((self.load_list()?.into_entries(), Vec::new()))
    }

    pub fn list(&self) -> Result<Vec<StoredProfile>, String> {
        Ok(self.load_list()?.into_entries())
    }

    pub fn load(&self, name: &str) -> Result<StoredProfile, String> {
        let list = self.load_list()?;
        list.position(name)
            .map(|index| list.entries()[index].clone())
            .ok_or_else(|| format!("Profile not found: {name}"))
    }

    pub fn save(&self, name: &str, peq: &PEQData) -> Result<(), String> {
        let mut list = self.load_list()?;
        list.save(name, peq, modified_now())?;
        self.persist(&list)
    }

    pub fn save_if_absent(&self, name: &str, peq: &PEQData) -> Result<bool, String> {
        let mut list = self.load_list()?;
        if !list.save_if_absent(name, peq, modified_now())? {
            return Ok(false);
        }
        self.persist(&list)?;
        Ok(true)
    }

    pub fn delete(&self, name: &str) -> Result<(), String> {
        let mut list = self.load_list()?;
        list.delete(name)?;
        self.persist(&list)
    }

    pub fn rename(&self, from: &str, to: &str) -> Result<(), String> {
        let mut list = self.load_list()?;
        list.rename(from, to)?;
        self.persist(&list)
    }
}
