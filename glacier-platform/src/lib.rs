// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Platform I/O for Glacier EQ frontends: storage, clock, directories and file
//! reads.
//!
//! Desktop uses the filesystem; the wasm build keeps the same paths as keys in
//! browser localStorage. UI code calls this crate instead of branching on the
//! target.

pub mod clock;
pub mod dirs;
pub mod files;
#[cfg(not(target_family = "wasm"))]
pub mod hid;
#[cfg(target_os = "linux")]
pub mod hid_elevated;
pub mod memory;
pub mod profiles;
pub mod storage;
pub mod udev;
