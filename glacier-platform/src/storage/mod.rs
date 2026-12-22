// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Persisted app data. Desktop uses the filesystem; the wasm build maps the
//! same paths to browser localStorage keys.

mod atomic;
#[cfg_attr(target_family = "wasm", path = "web.rs")]
#[cfg_attr(not(target_family = "wasm"), path = "native.rs")]
mod imp;

pub use atomic::AtomicFile;
#[cfg(not(target_family = "wasm"))]
pub(crate) use atomic::replace_file;
pub use imp::*;
