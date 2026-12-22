// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Application behaviour shared by every Glacier EQ frontend.
//!
//! This crate has no UI and no I/O: frontends own rendering and the platform
//! crate owns persistence and transport.

pub mod connection;
pub mod controls;
pub mod draft;
pub mod editor;
pub mod history;
pub mod live;
pub mod online;
pub mod settings;
pub mod theme;
pub mod traces;
