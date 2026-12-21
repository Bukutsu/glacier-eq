// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! EQ domain: filters, presets, and standard EQ parameters.
//!
//! UI-agnostic — usable from the GPUI desktop app, CLI, or headless services.

pub mod constants;
pub mod dac_filter;
pub mod filter;
pub mod graph;
pub mod iir_math;

pub use filter::{snap_freq_to_iso, Filter, FilterType, PEQData};
