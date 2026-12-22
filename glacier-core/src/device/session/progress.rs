// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! What a session is doing right now, as data. Frontends translate it.

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    PreparingRead,
    ReadingPreamp,
    /// `index` counts from zero.
    ReadingBand {
        index: usize,
        total: usize,
    },
    ReadComplete,
    PreparingWrite,
    WritingBand {
        index: usize,
        total: usize,
    },
    WritingPreamp,
    Saving {
        restarts: bool,
    },
    WriteComplete,
    TemporaryApplied,
}

impl Progress {
    /// How far along the operation is, from 0 to 1.
    pub fn fraction(self) -> f32 {
        let band = |index: usize, total: usize| index as f32 / total.max(1) as f32;
        match self {
            Self::PreparingRead => 0.05,
            Self::ReadingPreamp => 0.10,
            Self::ReadingBand { index, total } => 0.10 + band(index, total) * 0.75,
            Self::PreparingWrite => 0.10,
            Self::WritingBand { index, total } => 0.15 + band(index, total) * 0.60,
            Self::WritingPreamp => 0.75,
            Self::Saving { .. } => 0.80,
            Self::ReadComplete | Self::WriteComplete | Self::TemporaryApplied => 1.0,
        }
    }
}

impl fmt::Display for Progress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PreparingRead => f.write_str("Preparing EQ read…"),
            Self::ReadingPreamp => f.write_str("Reading device preamp…"),
            Self::ReadingBand { index, total } => {
                write!(f, "Reading band {}/{total}…", index + 1)
            }
            Self::ReadComplete => f.write_str("Read complete"),
            Self::PreparingWrite => f.write_str("Preparing EQ write…"),
            Self::WritingBand { index, total } => {
                write!(f, "Writing band {}/{total}…", index + 1)
            }
            Self::WritingPreamp => f.write_str("Writing preamp…"),
            Self::Saving { restarts: false } => f.write_str("Saving EQ to DAC…"),
            Self::Saving { restarts: true } => f.write_str("Saving EQ to DAC (restart expected)…"),
            Self::WriteComplete => f.write_str("Write complete"),
            Self::TemporaryApplied => f.write_str("Temporary EQ applied"),
        }
    }
}
