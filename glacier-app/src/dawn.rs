// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! State of an original Dawn Pro's utility controls, shared by the real
//! device path and the simulator.

#[derive(Clone, Debug)]
pub struct DawnState {
    pub filter: i32,
    pub high_gain: bool,
    pub led: i32,
    pub volume_step: i32,
    pub volume_raw: i32,
}
