// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Profile rules shared by every frontend: identity, validation and the
//! in-memory library. Persistence lives in `glacier-platform`.

use crate::autoeq::MAX_FILTERS;
use crate::device::capabilities::{DeviceCapabilities, DESKTOP_DAC_CAPS};
use crate::device::SUPPORTED_DEVICES;
use crate::eq::{FilterType, PEQData};

pub const DEFAULT_PROFILE_NAME: &str = "Default EQ";

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct StoredProfile {
    pub name: String,
    pub data: PEQData,
    pub modified: Option<u64>,
}
/// Validate and canonicalize a PEQ for the portable profile text format.
pub fn normalize_for_storage(peq: &PEQData) -> Result<PEQData, String> {
    if peq.filters.len() > MAX_FILTERS {
        return Err(format!(
            "Profile exceeds maximum filter count ({MAX_FILTERS})"
        ));
    }
    crate::device::validate_peq(peq)?;
    let mut normalized = peq.clone();
    normalized.clamp_to_capabilities(&storage_capabilities(peq.filters.len()));
    Ok(normalized)
}

/// Case-insensitive identity of a profile name: `Foo` and `foo` are one
/// profile, matching the filesystem store's stem comparison.
pub fn profile_identity_key(name: &str) -> String {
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

/// In-memory profile library: the storage-independent rules the filesystem
/// store and the browser store both follow.
#[derive(Debug, Clone, Default)]
pub struct ProfileList {
    entries: Vec<StoredProfile>,
}

impl ProfileList {
    pub fn new(entries: Vec<StoredProfile>) -> Self {
        Self { entries }
    }

    pub fn entries(&self) -> &[StoredProfile] {
        &self.entries
    }

    pub fn into_entries(self) -> Vec<StoredProfile> {
        self.entries
    }

    pub fn position(&self, name: &str) -> Option<usize> {
        let key = profile_identity_key(name);
        self.entries
            .iter()
            .position(|entry| profile_identity_key(&entry.name) == key)
    }

    pub fn save(&mut self, name: &str, peq: &PEQData, modified: Option<u64>) -> Result<(), String> {
        validate_name(name)?;
        let entry = StoredProfile {
            name: name.to_string(),
            data: normalize_for_storage(peq)?,
            modified,
        };
        match self.position(name) {
            Some(index) => self.entries[index] = entry,
            None => self.entries.push(entry),
        }
        Ok(())
    }

    /// Save only when the identity is absent. Returns `false` when it exists.
    pub fn save_if_absent(
        &mut self,
        name: &str,
        peq: &PEQData,
        modified: Option<u64>,
    ) -> Result<bool, String> {
        validate_name(name)?;
        if self.position(name).is_some() {
            return Ok(false);
        }
        self.save(name, peq, modified)?;
        Ok(true)
    }

    pub fn delete(&mut self, name: &str) -> Result<(), String> {
        match self.position(name) {
            Some(index) => {
                self.entries.remove(index);
                Ok(())
            }
            None => Err(format!("Profile not found: {name}")),
        }
    }

    pub fn rename(&mut self, from: &str, to: &str) -> Result<(), String> {
        validate_name(to)?;
        let Some(index) = self.position(from) else {
            return Err(format!("Profile not found: {from}"));
        };
        if let Some(other) = self.position(to) {
            if other != index {
                return Err(format!("A profile named \"{to}\" already exists"));
            }
        }
        self.entries[index].name = to.to_string();
        Ok(())
    }
}
pub fn validate_name(name: &str) -> Result<(), String> {
    if name.is_empty()
        || name.trim() != name
        || name.ends_with('.')
        || name.len() > 128
        || !name
            .chars()
            .all(|character| character.is_alphanumeric() || " _-@+&.()".contains(character))
    {
        Err(
            "Profile name contains invalid characters. Use letters, numbers, spaces, and _-@+&.()"
                .into(),
        )
    } else if name
        .split('.')
        .next()
        .is_some_and(|stem| stem.eq_ignore_ascii_case(DEFAULT_PROFILE_NAME))
    {
        // Compare the stem, not the whole name: a profile is stored as
        // `<stem>.txt` and read back by its stem, so "Default EQ.txt" *is*
        // the reserved identity wearing an extension. is_reserved_windows_name
        // below already works this way, and the web mirror's
        // isValidProfileName strips at the first dot too — the two backends
        // disagreed about which stored values survive a load.
        Err("Profile name is reserved for the built-in default profile".into())
    } else if is_reserved_windows_name(name) {
        Err("Profile name is a reserved system name and cannot be used".into())
    } else {
        Ok(())
    }
}

/// Reserved Windows device filenames (case-insensitive, ignoring extension),
/// which are illegal on Windows filesystems and break portable save/load.
fn is_reserved_windows_name(name: &str) -> bool {
    const RESERVED: &[&str] = &[
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
        "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    let stem = name.split('.').next().unwrap_or(name);
    let normalized = stem
        .replace('¹', "1")
        .replace('²', "2")
        .replace('³', "3")
        .to_uppercase();
    RESERVED.contains(&normalized.as_str())
}
pub fn storage_capabilities(num_bands: usize) -> DeviceCapabilities {
    let mut caps = DESKTOP_DAC_CAPS.clone();
    caps.num_bands = num_bands;
    caps.supported_filter_types = FilterType::ALL;
    caps.supports_per_band_enable = true;
    caps.integer_preamp = false;
    for device in SUPPORTED_DEVICES {
        caps.global_gain_range.0 = caps
            .global_gain_range
            .0
            .min(device.caps.global_gain_range.0);
        caps.global_gain_range.1 = caps
            .global_gain_range
            .1
            .max(device.caps.global_gain_range.1);
        caps.band_gain_range.0 = caps.band_gain_range.0.min(device.caps.band_gain_range.0);
        caps.band_gain_range.1 = caps.band_gain_range.1.max(device.caps.band_gain_range.1);
        caps.freq_range.0 = caps.freq_range.0.min(device.caps.freq_range.0);
        caps.freq_range.1 = caps.freq_range.1.max(device.caps.freq_range.1);
        caps.q_range.0 = caps.q_range.0.min(device.caps.q_range.0);
        caps.q_range.1 = caps.q_range.1.max(device.caps.q_range.1);
    }
    caps
}
#[cfg(test)]
mod tests {
    use super::*;

    fn peq() -> PEQData {
        PEQData::default()
    }

    #[test]
    fn profile_list_uses_one_case_insensitive_identity() {
        let mut list = ProfileList::default();
        list.save("Studio", &peq(), Some(1)).unwrap();
        assert!(!list.save_if_absent("studio", &peq(), Some(2)).unwrap());
        list.save("STUDIO", &peq(), Some(3)).unwrap();
        assert_eq!(list.entries().len(), 1);
        assert_eq!(list.entries()[0].name, "STUDIO");
        assert_eq!(list.entries()[0].modified, Some(3));
        assert_eq!(list.position("studio"), Some(0));
    }

    #[test]
    fn profile_list_rename_and_delete_keep_names_valid() {
        let mut list = ProfileList::default();
        list.save("Studio", &peq(), None).unwrap();
        assert!(list.rename("studio", "Daily").is_ok());
        assert_eq!(list.entries()[0].name, "Daily");
        assert!(list.rename("Daily", "Default EQ").is_err());
        assert!(list.rename("Daily", "Studio 2").is_ok());
        list.save("Studio 3", &peq(), None).unwrap();
        assert!(list.rename("Studio 2", "studio 3").is_err());
        assert!(list.delete("STUDIO 2").is_ok());
        assert!(list.delete("Studio 2").is_err());
        assert_eq!(list.entries().len(), 1);
    }
}
