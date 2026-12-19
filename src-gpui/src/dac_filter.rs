// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! DAC reconstruction-filter metadata and response curves, ported from
//! `DacFilterVisual.tsx` and `dacFilterModes.ts`.

pub const TIME_RANGE_MS: (f32, f32) = (-0.8, 0.8);
pub const FREQ_RANGE_KHZ: (f32, f32) = (10.0, 24.0);
pub const DEFAULT_POINTS: usize = 181;

pub const TIME_Y: (f32, f32) = (-0.5, 1.1);
pub const FREQ_Y: (f32, f32) = (-60.0, 0.0);
pub const TIME_Y_TICKS: [f32; 4] = [1.0, 0.5, 0.0, -0.5];
pub const FREQ_Y_TICKS: [f32; 6] = [0.0, -12.0, -24.0, -36.0, -48.0, -60.0];
pub const TIME_X_TICKS: [f32; 5] = [-0.6, -0.3, 0.0, 0.3, 0.6];
pub const FREQ_X_TICKS: [f32; 6] = [10.0, 14.0, 18.0, 20.0, 22.0, 24.0];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhaseType {
    Linear,
    Minimum,
    Nos,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RollOff {
    Fast,
    Slow,
    None,
}

#[derive(Clone, Copy, Debug)]
pub struct FilterModeMeta {
    pub name_key: &'static str,
    pub badge_key: &'static str,
    pub sound_key: &'static str,
    pub description_key: &'static str,
    pub phase: PhaseType,
    pub roll_off: RollOff,
}

const FAST_LL: FilterModeMeta = FilterModeMeta {
    name_key: "device:dacFilterModes.fastRollOffLowLatency",
    badge_key: "device:dacFilterModes.noPreRinging",
    sound_key: "device:dacFilterModes.minimumPhase",
    description_key: "device:dacFilterModes.fastMinimumDescription",
    phase: PhaseType::Minimum,
    roll_off: RollOff::Fast,
};

const FAST_PC: FilterModeMeta = FilterModeMeta {
    name_key: "device:dacFilterModes.fastRollOffPhaseCompensated",
    badge_key: "device:dacFilterModes.symmetric",
    sound_key: "device:dacFilterModes.linearPhase",
    description_key: "device:dacFilterModes.fastLinearDescription",
    phase: PhaseType::Linear,
    roll_off: RollOff::Fast,
};

const SLOW_LL: FilterModeMeta = FilterModeMeta {
    name_key: "device:dacFilterModes.slowRollOffLowLatency",
    badge_key: "device:dacFilterModes.gentleSlope",
    sound_key: "device:dacFilterModes.minimumPhase",
    description_key: "device:dacFilterModes.slowMinimumDescription",
    phase: PhaseType::Minimum,
    roll_off: RollOff::Slow,
};

const SLOW_PC: FilterModeMeta = FilterModeMeta {
    name_key: "device:dacFilterModes.slowRollOffPhaseCompensated",
    badge_key: "device:dacFilterModes.softTreble",
    sound_key: "device:dacFilterModes.linearPhase",
    description_key: "device:dacFilterModes.slowLinearDescription",
    phase: PhaseType::Linear,
    roll_off: RollOff::Slow,
};

const NON_OS: FilterModeMeta = FilterModeMeta {
    name_key: "device:dacFilterModes.nonOversamplingNos",
    badge_key: "device:dacFilterModes.zeroRinging",
    sound_key: "device:dacFilterModes.directNos",
    description_key: "device:dacFilterModes.nosDescription",
    phase: PhaseType::Nos,
    roll_off: RollOff::None,
};

const DEFAULT_META: FilterModeMeta = FilterModeMeta {
    name_key: "device:dacFilterModes.standardInterpolation",
    badge_key: "device:dacFilterModes.standard",
    sound_key: "device:dacFilterModes.default",
    description_key: "device:dacFilterModes.defaultDescription",
    phase: PhaseType::Linear,
    roll_off: RollOff::Fast,
};

pub fn filter_mode_meta(mode: &str) -> FilterModeMeta {
    match mode {
        "FAST-LL" => FAST_LL,
        "FAST-PC" => FAST_PC,
        "Slow-LL" => SLOW_LL,
        "Slow-PC" => SLOW_PC,
        "NON-OS" => NON_OS,
        _ => DEFAULT_META,
    }
}

pub fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-6 {
        1.0
    } else {
        let pix = std::f64::consts::PI * x;
        pix.sin() / pix
    }
}

pub fn time_curve(mode: &str, length: usize) -> Vec<f32> {
    let meta = filter_mode_meta(mode);
    let sample_period_ms = 1.0 / 48.0;
    let (start_ms, end_ms) = (f64::from(TIME_RANGE_MS.0), f64::from(TIME_RANGE_MS.1));
    let step_ms = if length > 1 {
        (end_ms - start_ms) / (length - 1) as f64
    } else {
        0.0
    };
    let mut curve = Vec::with_capacity(length);
    for i in 0..length {
        let t = start_ms + i as f64 * step_ms;
        let n = t / sample_period_ms;
        let y = match meta.phase {
            PhaseType::Nos => {
                if t.abs() <= sample_period_ms * 0.75 {
                    1.0
                } else {
                    0.0
                }
            }
            PhaseType::Minimum => {
                if t < -0.015 {
                    0.0
                } else if meta.roll_off == RollOff::Fast {
                    sinc(n) * (-0.065 * n).exp()
                } else {
                    sinc(0.65 * n) * (-0.16 * n).exp()
                }
            }
            PhaseType::Linear => {
                if meta.roll_off == RollOff::Fast {
                    sinc(n) * (-0.0032 * n * n).exp()
                } else {
                    sinc(0.65 * n) * (-0.022 * n * n).exp()
                }
            }
        };
        curve.push(y as f32);
    }
    curve
}

pub fn freq_curve(mode: &str, length: usize) -> Vec<f32> {
    let meta = filter_mode_meta(mode);
    let (start_khz, end_khz) = (f64::from(FREQ_RANGE_KHZ.0), f64::from(FREQ_RANGE_KHZ.1));
    let step_khz = if length > 1 {
        (end_khz - start_khz) / (length - 1) as f64
    } else {
        0.0
    };
    let mut curve = Vec::with_capacity(length);
    for i in 0..length {
        let f = start_khz + i as f64 * step_khz;
        let mut db = match meta.roll_off {
            RollOff::None => {
                let sinc_val = sinc(f / 48.0).abs();
                if sinc_val > 1e-4 {
                    20.0 * sinc_val.log10()
                } else {
                    -40.0
                }
            }
            RollOff::Slow => {
                if f <= 15.0 {
                    0.0
                } else {
                    let delta = f - 15.0;
                    -((delta / 2.8).powf(2.2))
                }
            }
            RollOff::Fast => {
                if f <= 20.0 {
                    0.0
                } else if f <= 22.05 {
                    let norm = (f - 20.0) / 2.05;
                    -(norm.powf(2.5)) * 60.0
                } else {
                    -60.0
                }
            }
        };
        if !db.is_finite() {
            db = -60.0;
        }
        curve.push(db.clamp(-60.0, 0.0) as f32);
    }
    curve
}

/// Resample by linear interpolation to count points spanning the same
/// domain. Painting per-pixel points avoids visible gaps between the
/// sparse (181-point) curve samples on wide plots.
pub fn densify(curve: &[f32], count: usize) -> Vec<f32> {
    if curve.is_empty() || count == 0 {
        return Vec::new();
    }
    if curve.len() == 1 || count == 1 {
        return vec![curve[0]; count];
    }
    let last_index = curve.len() - 1;
    (0..count)
        .map(|i| {
            let pos = i as f32 * last_index as f32 / (count - 1) as f32;
            let lo = pos.floor() as usize;
            let hi = (lo + 1).min(last_index);
            let t = pos - lo as f32;
            curve[lo] * (1.0 - t) + curve[hi] * t
        })
        .collect()
}

#[allow(dead_code)]
pub fn lerp_curve(a: &[f32], b: &[f32], t: f32) -> Vec<f32> {
    a.iter()
        .zip(b.iter())
        .map(|(a, b)| a + (b - a) * t)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_metadata_covers_all_modes_and_fallback() {
        assert_eq!(filter_mode_meta("FAST-LL").phase, PhaseType::Minimum);
        assert_eq!(filter_mode_meta("FAST-PC").roll_off, RollOff::Fast);
        assert_eq!(filter_mode_meta("Slow-LL").roll_off, RollOff::Slow);
        assert_eq!(filter_mode_meta("Slow-PC").phase, PhaseType::Linear);
        assert_eq!(filter_mode_meta("NON-OS").phase, PhaseType::Nos);
        assert_eq!(filter_mode_meta("unknown").name_key, DEFAULT_META.name_key);
    }

    #[test]
    fn impulse_curves_match_reference_shape_and_domain() {
        let nos = time_curve("NON-OS", DEFAULT_POINTS);
        assert_eq!(nos.len(), DEFAULT_POINTS);
        // ZOH plateau around t=0, zero far away.
        let centre = DEFAULT_POINTS / 2;
        assert!((nos[centre] - 1.0).abs() < 1e-6);
        assert_eq!(nos[0], 0.0);
        assert_eq!(nos[DEFAULT_POINTS - 1], 0.0);

        let fast = time_curve("FAST-LL", DEFAULT_POINTS);
        // Minimum-phase filters have no pre-ringing (t < -0.015 ms).
        let negative_index = (0.45 * DEFAULT_POINTS as f64) as usize;
        assert_eq!(fast[negative_index], 0.0);
        assert!(fast.iter().all(|v| v.is_finite()));

        let linear = time_curve("FAST-PC", DEFAULT_POINTS);
        assert!((linear[centre] - 1.0).abs() < 1e-4);
        // Symmetric around the peak for linear phase.
        for offset in 1..20 {
            let left = linear[centre - offset];
            let right = linear[centre + offset];
            assert!((left - right).abs() < 1e-5);
        }
    }

    #[test]
    fn frequency_curves_match_reference_rolloff() {
        let fast = freq_curve("FAST-LL", DEFAULT_POINTS);
        assert_eq!(fast.len(), DEFAULT_POINTS);
        assert_eq!(fast[0], 0.0);
        // 20 kHz grid point is flat; 24 kHz is clamped to -60 dB.
        let at_20k = ((20.0f32 - 10.0) / 14.0 * (DEFAULT_POINTS - 1) as f32).round() as usize;
        assert!(fast[at_20k].abs() < 0.5);
        assert_eq!(*fast.last().unwrap(), -60.0);

        let slow = freq_curve("Slow-LL", DEFAULT_POINTS);
        assert_eq!(slow[0], 0.0);
        assert!(slow.iter().all(|v| *v >= -60.0 && *v <= 0.0));

        let nos = freq_curve("NON-OS", DEFAULT_POINTS);
        assert!(nos.iter().all(|v| *v >= -60.0 && *v <= 0.0));
    }

    #[test]
    fn densify_preserves_endpoints_and_interpolates() {
        let curve = [0.0, 10.0, 20.0];
        assert_eq!(densify(&curve, 5), vec![0.0, 5.0, 10.0, 15.0, 20.0]);
        assert_eq!(densify(&curve, 3), vec![0.0, 10.0, 20.0]);
        assert!(densify(&[], 4).is_empty());
        assert_eq!(densify(&[1.5], 3), vec![1.5, 1.5, 1.5]);
    }

    #[test]
    fn interpolation_blends_point_by_point() {
        let a = [0.0, 2.0, 4.0];
        let b = [2.0, 4.0, 6.0];
        assert_eq!(lerp_curve(&a, &b, 0.5), vec![1.0, 3.0, 5.0]);
    }
}
