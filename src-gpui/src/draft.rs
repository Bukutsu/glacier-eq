// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Editor draft persistence for crash recovery (editorDraft.ts).

use std::path::PathBuf;

use glacier_app::draft::validate_draft;
pub use glacier_app::draft::{DraftRecovery, EditorDraft};

fn draft_path() -> Result<PathBuf, String> {
    glacier_platform::dirs::data_dir().map(|dir| dir.join("editor-draft.json"))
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
    let raw = match glacier_platform::storage::read_bounded(&path, 65_536) {
        Ok(bytes) => match String::from_utf8(bytes) {
            Ok(raw) => raw,
            Err(_) => return (DraftRecovery::Invalid, "null".to_string()),
        },
        Err(error) if error.kind() == std::io::ErrorKind::InvalidData => {
            return (DraftRecovery::Invalid, "null".to_string());
        }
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
    #[cfg(not(target_family = "wasm"))]
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("Failed to create data dir: {error}"))?;
    }
    if value == "null" {
        return match glacier_platform::storage::remove(&path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(format!("Failed to clear editor draft: {error}")),
        };
    }
    glacier_platform::storage::write(&path, value.as_bytes())
        .map_err(|error| format!("Failed to save editor draft: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_draft_shape() {
        let draft = EditorDraft {
            version: 1,
            name: "Draft".into(),
            peq: glacier_core::eq::graph::default_peq(),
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
