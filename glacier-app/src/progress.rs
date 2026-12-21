// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Shared progress sink for long device operations.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

/// Core emits English phase/band messages with a 0..1 fraction; the UI
/// localizes at its boundary.
#[derive(Default)]
pub struct OpProgress {
    fraction: AtomicU32,
    message: Mutex<String>,
}

impl OpProgress {
    pub fn new() -> Self {
        Self {
            fraction: AtomicU32::new(0f32.to_bits()),
            message: Mutex::new(String::new()),
        }
    }

    pub fn set(&self, message: &str, fraction: f32) {
        self.fraction
            .store(fraction.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
        if let Ok(mut slot) = self.message.lock() {
            *slot = message.to_string();
        }
    }

    pub fn snapshot(&self) -> (String, f32) {
        let message = self
            .message
            .lock()
            .map(|slot| slot.clone())
            .unwrap_or_default();
        let fraction = f32::from_bits(self.fraction.load(Ordering::Relaxed));
        (message, fraction)
    }
}
