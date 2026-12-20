// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Editor draft persistence for crash recovery (editorDraft.ts).

use std::path::PathBuf;

use glacier_core::{Filter, PEQData};
use serde::{Deserialize, Serialize};

use crate::settings;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EditorDraft {
    pub version: u8,
    pub name: String,
    pub peq: PEQData,
}

#[derive(Clone, Debug)]
pub enum DraftRecovery {
    None,
    Pending(EditorDraft),
    Invalid,
}

impl DraftRecovery {
    pub fn pending(&self) -> Option<&EditorDraft> {
        match self {
            Self::Pending(draft) => Some(draft),
            _ => None,
        }
    }

    pub fn is_pending(&self) -> bool {
        !matches!(self, Self::None)
    }
}

fn draft_path() -> Result<PathBuf, String> {
    settings::data_dir().map(|dir| dir.join("editor-draft.json"))
}

fn hidden_filter_is_valid(filter: &Filter) -> bool {
    filter.freq >= 20
        && filter.freq <= 20_000
        && filter.gain.is_finite()
        && filter.q.is_finite()
        && filter.q > 0.0
}

fn validate_draft(draft: &EditorDraft) -> Result<(), String> {
    if draft.version != 1 {
        return Err("Unsupported editor draft version".into());
    }
    if draft.name.chars().count() > 256 {
        return Err("Editor draft name is too long".into());
    }
    if draft.peq.filters.is_empty() || draft.peq.filters.len() > 32 {
        return Err("Editor draft filter count is invalid".into());
    }
    if !draft.peq.global_gain.is_finite() {
        return Err("Editor draft preamp is not finite".into());
    }
    for (index, filter) in draft.peq.filters.iter().enumerate() {
        if usize::from(filter.index) != index || !hidden_filter_is_valid(filter) {
            return Err("Editor draft filter is invalid".into());
        }
    }
    Ok(())
}

/// Returns the recovery state and the raw last-seen value (used to avoid
/// rewriting unchanged drafts).
pub fn load() -> (DraftRecovery, String) {
    let path = match draft_path() {
        Ok(path) => path,
        Err(error) => {
            crate::diagnostics::record(
                crate::diagnostics::Level::Warn,
                "draft",
                format!("Cannot resolve draft path: {error}"),
            );
            return (DraftRecovery::None, "null".to_string());
        }
    };
    #[cfg(target_family = "wasm")]
    let raw = match crate::platform_fs::read(&path) {
        Ok(bytes) if bytes.len() <= 65_536 => match String::from_utf8(bytes) {
            Ok(raw) => raw,
            Err(_) => return (DraftRecovery::Invalid, "null".to_string()),
        },
        Ok(_) => return (DraftRecovery::Invalid, "null".to_string()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return (DraftRecovery::None, "null".to_string());
        }
        Err(error) => {
            crate::diagnostics::record(
                crate::diagnostics::Level::Error,
                "draft",
                format!("Failed to read editor draft: {error}"),
            );
            return (DraftRecovery::Invalid, "null".to_string());
        }
    };
    #[cfg(not(target_family = "wasm"))]
    let raw = {
        use std::io::Read as _;
        let file = match std::fs::File::open(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return (DraftRecovery::None, "null".to_string());
            }
            Err(error) => {
                crate::diagnostics::record(
                    crate::diagnostics::Level::Error,
                    "draft",
                    format!("Failed to read editor draft: {error}"),
                );
                return (DraftRecovery::Invalid, "null".to_string());
            }
        };
        let mut bytes = Vec::new();
        if file.take(65_537).read_to_end(&mut bytes).is_err() {
            crate::diagnostics::record(
                crate::diagnostics::Level::Error,
                "draft",
                "Failed to read editor draft".to_string(),
            );
            return (DraftRecovery::Invalid, "null".to_string());
        }
        if bytes.len() > 65_536 {
            return (DraftRecovery::Invalid, "null".to_string());
        }
        match String::from_utf8(bytes) {
            Ok(raw) => raw,
            Err(_) => return (DraftRecovery::Invalid, "null".to_string()),
        }
    };
    if raw == "null" || raw.trim().is_empty() {
        return (DraftRecovery::None, "null".to_string());
    }
    match serde_json::from_str::<EditorDraft>(&raw) {
        Ok(draft) => match validate_draft(&draft) {
            Ok(()) => (DraftRecovery::Pending(draft), raw),
            Err(_) => (DraftRecovery::Invalid, raw),
        },
        Err(_) => (DraftRecovery::Invalid, raw),
    }
}

pub fn write_value(value: &str) -> Result<(), String> {
    let path = draft_path()?;
    #[cfg(target_family = "wasm")]
    {
        if value == "null" {
            return match crate::platform_fs::remove(&path) {
                Ok(()) => Ok(()),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(error) => Err(format!("Failed to clear editor draft: {error}")),
            };
        }
        return crate::platform_fs::write(&path, value.as_bytes())
            .map_err(|error| format!("Failed to save editor draft: {error}"));
    }
    #[cfg(not(target_family = "wasm"))]
    {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("Failed to create data dir: {error}"))?;
    }
    if value == "null" {
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("Failed to clear editor draft: {error}")),
        }
        return Ok(());
    }
    crate::fsutil::atomic_write(&path, value.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_draft_shape() {
        let draft = EditorDraft {
            version: 1,
            name: "Draft".into(),
            peq: crate::eq::default_peq(),
        };
        assert!(validate_draft(&draft).is_ok());
        let mut bad = draft.clone();
        bad.version = 2;
        assert!(validate_draft(&bad).is_err());
        let mut bad_index = draft;
        bad_index.peq.filters[1].index = 7;
        assert!(validate_draft(&bad_index).is_err());
    }
}
