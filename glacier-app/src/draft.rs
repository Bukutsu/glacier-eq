// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Editor draft shape and validation (editorDraft.ts).

use glacier_core::{Filter, PEQData};
use serde::{Deserialize, Serialize};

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

fn hidden_filter_is_valid(filter: &Filter) -> bool {
    filter.freq >= 20
        && filter.freq <= 20_000
        && filter.gain.is_finite()
        && filter.q.is_finite()
        && filter.q > 0.0
}

pub fn validate_draft(draft: &EditorDraft) -> Result<(), String> {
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
