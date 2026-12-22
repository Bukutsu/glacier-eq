// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! What live apply should do next, given what the DAC is known to have.

use glacier_core::PEQData;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveStep {
    /// The DAC already plays and keeps the editor's EQ.
    Idle,
    /// Send the editor's EQ to the DAC's memory so it is heard.
    Apply,
    /// It is heard but would be lost on unplugging: save it.
    Save,
}

/// `playing` is what the DAC plays and `saved` what it keeps, as far as we
/// know. `auto_save` is off where saving is the user's decision.
pub fn next_step(
    editor: &PEQData,
    playing: Option<&PEQData>,
    saved: Option<&PEQData>,
    auto_save: bool,
) -> LiveStep {
    if playing != Some(editor) {
        LiveStep::Apply
    } else if auto_save && saved != Some(editor) {
        LiveStep::Save
    } else {
        LiveStep::Idle
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applies_before_saving_and_then_rests() {
        let eq = |global_gain| PEQData {
            global_gain,
            ..PEQData::default()
        };
        let (old, new) = (eq(0.0), eq(-1.0));
        assert_eq!(next_step(&new, None, None, true), LiveStep::Apply);
        assert_eq!(
            next_step(&new, Some(&old), Some(&old), true),
            LiveStep::Apply
        );
        assert_eq!(
            next_step(&new, Some(&new), Some(&old), true),
            LiveStep::Save
        );
        assert_eq!(
            next_step(&new, Some(&new), Some(&old), false),
            LiveStep::Idle
        );
        assert_eq!(
            next_step(&new, Some(&new), Some(&new), true),
            LiveStep::Idle
        );
    }
}
