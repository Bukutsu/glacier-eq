// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Pure EQ helpers for the GPUI desktop spike.
//!
//! Everything here is UI-agnostic and unit-tested. Response curves are computed
//! by `glacier-core`'s IIR math so the graph uses the same model as the previous
//! app, just called natively instead of through WASM.

use std::f64::consts::TAU;

use glacier_core::eq::iir_math::{
    EqResponseModel, accumulate_response_values_cos_for_model, validate_dsp_sample_rate,
};
use glacier_core::{Filter, FilterType, ISO_FREQUENCIES, PEQData};

pub const MIN_FREQ: f32 = 20.0;
pub const MAX_FREQ: f32 = 20_000.0;
pub const GRAPH_DB_MIN: f32 = -18.0;
pub const GRAPH_DB_MAX: f32 = 18.0;
// DESKTOP_DAC_CAPS in glacier-core/src/device/capabilities.rs.
pub const BAND_GAIN_MIN: f64 = -10.0;
pub const BAND_GAIN_MAX: f64 = 10.0;
pub const BAND_Q_MIN: f64 = 0.1;
pub const BAND_Q_MAX: f64 = 20.0;
pub const PREAMP_MIN: f64 = -16.0;
pub const PREAMP_MAX: f64 = 6.0;

#[cfg(test)]
pub const DSP_SAMPLE_RATE: f64 = 96_000.0;
#[cfg(test)]
pub const RESPONSE_MODEL: EqResponseModel = EqResponseModel::CanonicalQ;
pub const RESPONSE_POINTS: usize = 512;

pub type Point = (f32, f32);

/// Match the TS `formatDb`: one trailing zero trimmed, Unicode minus,
/// and a ` dB` suffix.
pub fn format_db(value: f64) -> String {
    let fixed = format!("{value:.2}");
    let mut text = match fixed.strip_suffix('0') {
        Some(stripped) => stripped.to_string(),
        None => fixed,
    };
    if text == "-0.0" {
        text = "0.0".to_string();
    }
    format!("{} dB", text.replace('-', "\u{2212}"))
}

/// The flat 10-band editor baseline (buildDefaultState in peq.ts).
pub fn default_peq() -> PEQData {
    const FREQS: [u16; 10] = [31, 62, 125, 250, 500, 1_000, 2_000, 4_000, 8_000, 16_000];
    PEQData {
        global_gain: 0.0,
        filters: FREQS
            .into_iter()
            .enumerate()
            .map(|(index, freq)| Filter {
                index: index as u8,
                enabled: false,
                freq,
                gain: 0.0,
                q: 1.0,
                filter_type: FilterType::Peak,
            })
            .collect(),
    }
}

/// Editor normalization for a loaded profile (normalizePeq with desktop
/// capabilities): pad to ten bands, clamp values, keep enabled state.
#[cfg(test)]
pub fn normalize_profile_peq(data: &PEQData) -> PEQData {
    let mut filters = Vec::with_capacity(10);
    for index in 0..10 {
        match data.filters.get(index) {
            Some(input) => filters.push(Filter {
                index: index as u8,
                enabled: input.enabled,
                filter_type: input.filter_type,
                freq: clamp_freq(input.freq as f32),
                gain: clamp_gain(input.gain),
                q: clamp_q(input.q),
            }),
            None => filters.push(Filter {
                index: index as u8,
                enabled: false,
                filter_type: FilterType::Peak,
                freq: default_band_freq(index, 10),
                gain: 0.0,
                q: 1.0,
            }),
        }
    }
    PEQData {
        filters,
        global_gain: clamp_preamp(data.global_gain),
    }
}

/// A deterministic 10-band demo preset for unit tests.
#[cfg(test)]
pub fn sample_peq() -> PEQData {
    // The demo preset shown in the README screenshot (AKG EO-IG955).
    let bands: [(FilterType, u16, f64, f64); 10] = [
        (FilterType::LowShelf, 28, 6.7, 0.52),
        (FilterType::Peak, 107, -1.0, 0.8),
        (FilterType::Peak, 196, -3.7, 1.5),
        (FilterType::Peak, 386, -0.4, 1.0),
        (FilterType::Peak, 779, 3.6, 1.10),
        (FilterType::Peak, 3_200, -2.8, 2.0),
        (FilterType::Peak, 3_400, -0.5, 1.0),
        (FilterType::Peak, 4_500, 4.7, 1.5),
        (FilterType::Peak, 11_000, 4.5, 2.0),
        (FilterType::Peak, 14_000, -2.4, 1.2),
    ];
    PEQData {
        global_gain: -5.0,
        filters: bands
            .into_iter()
            .enumerate()
            .map(|(index, (filter_type, freq, gain, q))| Filter {
                index: index as u8,
                enabled: true,
                freq,
                gain,
                q,
                filter_type,
            })
            .collect(),
    }
}

pub fn filter_type_key(filter_type: FilterType) -> &'static str {
    match filter_type {
        FilterType::Peak => "editor:bands.types.Peak",
        FilterType::LowShelf => "editor:bands.types.LowShelf",
        FilterType::HighShelf => "editor:bands.types.HighShelf",
        FilterType::HighPass => "editor:bands.types.HighPass",
        FilterType::LowPass => "editor:bands.types.LowPass",
    }
}

/// Factory centre frequency when a disabled band is added, mirroring the
/// TypeScript `defaultBandFreq` table (10/8/5-band spreads).
pub fn default_band_freq(index: usize, num_bands: usize) -> u16 {
    const DEFAULT_10: [u16; 10] = [31, 62, 125, 250, 500, 1_000, 2_000, 4_000, 8_000, 16_000];
    const SPREAD_5: [u16; 5] = [63, 250, 1_000, 4_000, 12_500];
    const SPREAD_8: [u16; 8] = [31, 80, 200, 500, 1_250, 3_150, 8_000, 16_000];
    match num_bands {
        5 => SPREAD_5.get(index).copied().unwrap_or(1_000),
        8 => SPREAD_8.get(index).copied().unwrap_or(1_000),
        _ => DEFAULT_10.get(index).copied().unwrap_or(1_000),
    }
}

pub fn filter_type_options() -> [FilterType; 5] {
    [
        FilterType::Peak,
        FilterType::HighShelf,
        FilterType::LowShelf,
        FilterType::HighPass,
        FilterType::LowPass,
    ]
}

/// Log-frequency position in `0..=1` (left = 20 Hz, right = 20 kHz).
pub fn freq_to_norm(freq: f32) -> f32 {
    let freq = freq.clamp(MIN_FREQ, MAX_FREQ) as f64;
    (((freq / MIN_FREQ as f64).ln()) / ((MAX_FREQ / MIN_FREQ) as f64).ln()) as f32
}

/// Inverse of `freq_to_norm`.
pub fn norm_to_freq(norm: f32) -> f32 {
    let t = norm.clamp(0.0, 1.0) as f64;
    (MIN_FREQ as f64 * (MAX_FREQ as f64 / MIN_FREQ as f64).powf(t)) as f32
}

/// Screen-normalised Y for a dB value: +18 dB at the top, -18 dB at the bottom.
pub fn db_to_norm(db: f32) -> f32 {
    1.0 - ((db.clamp(GRAPH_DB_MIN, GRAPH_DB_MAX) - GRAPH_DB_MIN) / (GRAPH_DB_MAX - GRAPH_DB_MIN))
}

/// Inverse of `db_to_norm`.
pub fn norm_to_db(norm: f32) -> f32 {
    GRAPH_DB_MAX - norm.clamp(0.0, 1.0) * (GRAPH_DB_MAX - GRAPH_DB_MIN)
}

pub fn clamp_freq(freq: f32) -> u16 {
    freq.round().clamp(MIN_FREQ, MAX_FREQ) as u16
}

/// `Math.round` semantics (ties toward +infinity) for non-negative use.
fn js_round(value: f64) -> f64 {
    (value + 0.5).floor()
}

pub fn nearest_iso(freq: i32) -> i32 {
    let mut closest = ISO_FREQUENCIES[0] as i32;
    let mut closest_distance = (freq - closest).abs();
    for &candidate in &ISO_FREQUENCIES[1..] {
        let candidate = candidate as i32;
        let distance = (freq - candidate).abs();
        // Strictly closer only: ties keep the lower frequency, like the TS
        // `snapFreqToIso` scan.
        if distance < closest_distance {
            closest = candidate;
            closest_distance = distance;
        }
    }
    closest
}

/// `constrainFreq` from Bands.tsx: round, clamp, optionally snap to a 1/3
/// octave ISO centre, then clamp again.
pub fn constrain_freq(freq: f64, snap: bool) -> u16 {
    if !freq.is_finite() {
        return MIN_FREQ as u16;
    }
    let rounded = js_round(freq).clamp(MIN_FREQ as f64, MAX_FREQ as f64) as i32;
    let constrained = if snap { nearest_iso(rounded) } else { rounded };
    constrained.clamp(MIN_FREQ as i32, MAX_FREQ as i32) as u16
}

/// One NumberInput frequency step (1/12 octave), including TS's loop that
/// keeps stepping until snapping produces a different ISO centre.
pub fn next_frequency(current: u16, direction: i8, snap: bool) -> u16 {
    let ratio = 2_f64.powf(1.0 / 12.0);
    let base = constrain_freq(current as f64, snap);
    let mut candidate = base as f64;
    let mut next = base;
    for _ in 0..400 {
        candidate = if direction > 0 {
            (candidate + 1.0).max(js_round(candidate * ratio))
        } else {
            (candidate - 1.0).min(js_round(candidate / ratio))
        };
        next = constrain_freq(candidate, snap);
        if candidate < MIN_FREQ as f64 || candidate > MAX_FREQ as f64 {
            break;
        }
        if next != base {
            break;
        }
    }
    next
}

/// Arrow-key frequency step from EqGraph.tsx (`2 ** (1 / 48)` octave),
/// including its snap fallback loop.
pub fn keyboard_step_frequency(current: u16, direction: i8, snap: bool) -> u16 {
    let ratio = 2_f64.powf(f64::from(direction) / 48.0);
    let scaled = js_round(current as f64 * ratio) as i32;
    let stepped = if direction < 0 {
        scaled.min(current as i32 - 1)
    } else {
        scaled.max(current as i32 + 1)
    };
    let mut snapped = if snap { nearest_iso(stepped) } else { stepped };
    if snap {
        let base = nearest_iso(current as i32);
        let mut candidate = stepped;
        for _ in 0..400 {
            if snapped != base {
                break;
            }
            let next = js_round(candidate as f64 * 2_f64.powf(f64::from(direction) / 48.0)) as i32;
            let bounded = if direction < 0 {
                next.min(current as i32 - 1)
            } else {
                next.max(current as i32 + 1)
            };
            if bounded == candidate {
                break;
            }
            candidate = bounded;
            snapped = nearest_iso(candidate);
        }
    }
    snapped.clamp(MIN_FREQ as i32, MAX_FREQ as i32) as u16
}

pub const FREQ_SLIDER_STEPS: f32 = 1_000.0;
pub const Q_SLIDER_STEPS: f32 = 1_000.0;

fn log_slider_position(value: f64, min: f64, max: f64, steps: f32) -> f32 {
    let low = min.log10();
    let high = max.log10();
    js_round(((value.clamp(min, max).log10() - low) / (high - low)) * f64::from(steps)) as f32
}

fn log_slider_value(position: f32, min: f64, max: f64, steps: f32) -> f64 {
    let low = min.log10();
    let high = max.log10();
    let t = f64::from(position) / f64::from(steps);
    10_f64.powf(low + t * (high - low))
}

pub fn freq_to_slider(freq: u16) -> f32 {
    log_slider_position(
        freq as f64,
        MIN_FREQ as f64,
        MAX_FREQ as f64,
        FREQ_SLIDER_STEPS,
    )
}

pub fn slider_to_freq(value: f32) -> u16 {
    js_round(log_slider_value(
        value,
        MIN_FREQ as f64,
        MAX_FREQ as f64,
        FREQ_SLIDER_STEPS,
    )) as u16
}

pub fn q_to_slider(q: f64) -> f32 {
    q_to_slider_range(q, BAND_Q_MIN, BAND_Q_MAX)
}

pub fn q_to_slider_range(q: f64, min: f64, max: f64) -> f32 {
    log_slider_position(q.clamp(min, max), min, max, Q_SLIDER_STEPS)
}

#[cfg(test)]
pub fn slider_to_q(value: f32) -> f64 {
    slider_to_q_range(value, BAND_Q_MIN, BAND_Q_MAX)
}

pub fn slider_to_q_range(value: f32, min: f64, max: f64) -> f64 {
    let q = log_slider_value(value, min, max, Q_SLIDER_STEPS);
    (q * 100.0).round() / 100.0
}

/// Compact frequency label used by band chips (4379 -> "4.4k").
pub fn format_freq_short(freq: u16) -> String {
    if freq < 1_000 {
        return freq.to_string();
    }
    if freq < 10_000 {
        let value = format!("{:.1}", freq as f32 / 1_000.0);
        return format!("{}k", value.trim_end_matches(".0"));
    }
    format!("{}k", (freq as f32 / 1_000.0).round() as u32)
}

/// Graph axis label: signed dB values with a Unicode minus, matching the app.
pub fn format_axis_db(db: i32) -> String {
    if db > 0 {
        format!("+{db}")
    } else if db < 0 {
        format!("\u{2212}{}", -db)
    } else {
        "0".to_string()
    }
}

#[cfg(test)]
pub fn clamp_gain(gain: f64) -> f64 {
    gain.clamp(BAND_GAIN_MIN, BAND_GAIN_MAX)
}

#[cfg(test)]
pub fn clamp_q(q: f64) -> f64 {
    q.clamp(BAND_Q_MIN, BAND_Q_MAX)
}

#[cfg(test)]
pub fn clamp_preamp(gain: f64) -> f64 {
    gain.clamp(PREAMP_MIN, PREAMP_MAX)
}

fn frequency_grid() -> Vec<f32> {
    (0..RESPONSE_POINTS)
        .map(|index| norm_to_freq(index as f32 / (RESPONSE_POINTS - 1) as f32))
        .collect()
}

fn accumulate_filters(
    filters: impl Iterator<Item = (FilterType, f64, f64, f64)>,
    freqs: &[f32],
    initial_db: f32,
    sample_rate: f64,
    model: EqResponseModel,
) -> Result<Vec<Point>, String> {
    validate_dsp_sample_rate(sample_rate)?;
    let factor = TAU / sample_rate;
    let cos_w: Vec<f64> = freqs
        .iter()
        .map(|freq| (*freq as f64 * factor).cos())
        .collect();
    let mut response = vec![initial_db; freqs.len()];
    for (filter_type, freq, gain, q) in filters {
        accumulate_response_values_cos_for_model(
            filter_type,
            freq,
            gain,
            q,
            sample_rate,
            model,
            &cos_w,
            &mut response,
        )
        .map_err(str::to_owned)?;
    }
    Ok(freqs.iter().copied().zip(response).collect())
}

/// Combined response for all enabled filters, including the global preamp.
#[cfg(test)]
pub fn compute_response(peq: &PEQData) -> Result<Vec<Point>, String> {
    let freqs = frequency_grid();
    accumulate_filters(
        peq.filters
            .iter()
            .filter(|filter| filter.enabled)
            .map(|filter| {
                (
                    filter.filter_type,
                    filter.freq as f64,
                    filter.gain,
                    filter.q,
                )
            }),
        &freqs,
        peq.global_gain as f32,
        DSP_SAMPLE_RATE,
        RESPONSE_MODEL,
    )
}

/// Response curve for the graph, matching EqGraph's view modes: Shape
/// normalizes the live EQ curve to 0 dB at 1 kHz; Level shows the absolute
/// response including the preamp.
pub fn compute_response_curve(
    peq: &PEQData,
    level: bool,
    sample_rate: f64,
    model: EqResponseModel,
) -> Result<Vec<Point>, String> {
    let freqs = frequency_grid();
    let filters: Vec<_> = peq
        .filters
        .iter()
        .filter(|filter| filter.enabled)
        .map(|filter| {
            (
                filter.filter_type,
                filter.freq as f64,
                filter.gain,
                filter.q,
            )
        })
        .collect();
    let mut response =
        accumulate_filters(filters.iter().copied(), &freqs, 0.0, sample_rate, model)?;
    if level {
        for (_, db) in &mut response {
            *db += peq.global_gain as f32;
        }
    } else {
        let reference = single_response_at(peq, 1_000.0, sample_rate, model)?;
        for (_, db) in &mut response {
            *db -= reference;
        }
    }
    Ok(response)
}

fn single_response_at(
    peq: &PEQData,
    freq: f64,
    sample_rate: f64,
    model: EqResponseModel,
) -> Result<f32, String> {
    validate_dsp_sample_rate(sample_rate)?;
    let factor = TAU / sample_rate;
    let cos_w = [(freq * factor).cos()];
    let mut response = [0.0_f32];
    for filter in peq.filters.iter().filter(|filter| filter.enabled) {
        accumulate_response_values_cos_for_model(
            filter.filter_type,
            filter.freq as f64,
            filter.gain,
            filter.q,
            sample_rate,
            model,
            &cos_w,
            &mut response,
        )
        .map_err(str::to_owned)?;
    }
    Ok(response[0])
}

/// Per-band responses aligned with `peq.filters`: one entry per filter,
/// `None` for disabled bands.
pub fn compute_band_responses(
    peq: &PEQData,
    sample_rate: f64,
    model: EqResponseModel,
) -> Result<Vec<Option<Vec<Point>>>, String> {
    validate_dsp_sample_rate(sample_rate)?;
    let freqs = frequency_grid();
    let factor = TAU / sample_rate;
    let cos_w: Vec<f64> = freqs
        .iter()
        .map(|freq| (*freq as f64 * factor).cos())
        .collect();
    let mut curves = Vec::with_capacity(peq.filters.len());
    for filter in &peq.filters {
        if !filter.enabled {
            curves.push(None);
            continue;
        }
        let mut response = vec![0.0_f32; freqs.len()];
        accumulate_response_values_cos_for_model(
            filter.filter_type,
            filter.freq as f64,
            filter.gain,
            filter.q,
            sample_rate,
            model,
            &cos_w,
            &mut response,
        )
        .map_err(str::to_owned)?;
        curves.push(Some(freqs.iter().copied().zip(response).collect()));
    }
    Ok(curves)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frequency_mapping_round_trips() {
        for freq in [20.0, 50.0, 100.0, 1_000.0, 4_000.0, 20_000.0] {
            let round_trip = norm_to_freq(freq_to_norm(freq));
            assert!(
                (round_trip - freq).abs() < freq * 1e-4,
                "{freq} Hz mapped to {round_trip}"
            );
        }
    }

    #[test]
    fn db_mapping_round_trips() {
        for db in [-18.0, -12.0, -6.0, 0.0, 6.0, 12.0, 18.0] {
            let round_trip = norm_to_db(db_to_norm(db));
            assert!(
                (round_trip - db).abs() < 1e-2,
                "{db} dB mapped to {round_trip}"
            );
        }
        assert!(db_to_norm(18.0) < db_to_norm(-18.0));
    }

    #[test]
    fn sample_response_is_finite_and_uses_core_math() {
        let peq = sample_peq();
        let response = compute_response(&peq).expect("sample response");
        assert_eq!(response.len(), RESPONSE_POINTS);
        assert!(
            response
                .iter()
                .all(|(freq, db)| freq.is_finite() && db.is_finite())
        );
        assert!(
            response
                .iter()
                .any(|(_, db)| (*db - peq.global_gain as f32).abs() > 0.5)
        );
    }

    #[test]
    fn disabled_bands_do_not_change_the_response() {
        let peq = sample_peq();
        let active = compute_response(&peq).unwrap();
        assert!(
            active
                .iter()
                .any(|(_, db)| (*db - peq.global_gain as f32).abs() > 0.1)
        );

        let mut muted = peq.clone();
        muted
            .filters
            .iter_mut()
            .for_each(|filter| filter.enabled = false);
        let response = compute_response(&muted).unwrap();
        for (_, db) in response {
            assert!((db - peq.global_gain as f32).abs() < 1e-3);
        }
    }

    #[test]
    fn band_responses_respect_enabled_state() {
        let mut peq = sample_peq();
        let curves = compute_band_responses(&peq, DSP_SAMPLE_RATE, RESPONSE_MODEL).unwrap();
        assert_eq!(curves.len(), peq.filters.len());
        assert!(curves[0].is_some());
        peq.filters[0].enabled = false;
        let curves = compute_band_responses(&peq, DSP_SAMPLE_RATE, RESPONSE_MODEL).unwrap();
        assert!(curves[0].is_none());
        assert!(curves[1].is_some());
    }

    #[test]
    fn short_frequency_and_axis_labels_match_the_app() {
        assert_eq!(format_freq_short(28), "28");
        assert_eq!(format_freq_short(4379), "4.4k");
        assert_eq!(format_freq_short(3_200), "3.2k");
        assert_eq!(format_freq_short(14_000), "14k");
        assert_eq!(format_axis_db(12), "+12");
        assert_eq!(format_axis_db(0), "0");
        assert_eq!(format_axis_db(-6), "\u{2212}6");
    }

    #[test]
    fn default_state_and_formatting_match_the_editor() {
        let flat = default_peq();
        assert_eq!(flat.global_gain, 0.0);
        assert_eq!(flat.filters.len(), 10);
        assert!(flat.filters.iter().all(|filter| !filter.enabled));
        assert_eq!(flat.filters[0].freq, 31);
        assert_eq!(flat.filters[9].freq, 16_000);
        assert_eq!(flat.filters[0].q, 1.0);
        assert_eq!(format_db(0.0), "0.0 dB");
        assert_eq!(format_db(-5.0), "\u{2212}5.0 dB");
        assert_eq!(format_db(-0.0001), "0.0 dB");
        assert_eq!(format_db(3.25), "3.25 dB");
        let normalized = normalize_profile_peq(&PEQData {
            filters: vec![Filter {
                index: 0,
                enabled: true,
                freq: 28,
                gain: 15.0,
                q: 25.0,
                filter_type: FilterType::LowShelf,
            }],
            global_gain: 9.0,
        });
        assert_eq!(normalized.filters.len(), 10);
        assert_eq!(normalized.filters[0].gain, 10.0);
        assert_eq!(normalized.filters[0].q, 20.0);
        assert_eq!(normalized.global_gain, 6.0);
        assert_eq!(normalized.filters[1].freq, 62);
        assert!(!normalized.filters[1].enabled);
    }

    #[test]
    fn shape_and_level_curves_match_the_view_modes() {
        let mut peq = default_peq();
        peq.global_gain = -5.0;
        let shape = compute_response_curve(&peq, false, DSP_SAMPLE_RATE, RESPONSE_MODEL).unwrap();
        let level = compute_response_curve(&peq, true, DSP_SAMPLE_RATE, RESPONSE_MODEL).unwrap();
        assert!(shape.iter().all(|(_, db)| db.abs() < 0.001));
        assert!(level.iter().all(|(_, db)| (db + 5.0).abs() < 0.001));
        peq.filters[0] = Filter {
            index: 0,
            enabled: true,
            freq: 1_000,
            gain: 6.0,
            q: 1.0,
            filter_type: FilterType::Peak,
        };
        let shape = compute_response_curve(&peq, false, DSP_SAMPLE_RATE, RESPONSE_MODEL).unwrap();
        let level = compute_response_curve(&peq, true, DSP_SAMPLE_RATE, RESPONSE_MODEL).unwrap();
        let at_1k = |curve: &[(f32, f32)]| {
            curve
                .iter()
                .min_by(|a, b| (a.0 - 1000.0).abs().total_cmp(&(b.0 - 1000.0).abs()))
                .unwrap()
                .1
        };
        assert!(at_1k(&shape).abs() < 0.2);
        assert!((at_1k(&level) - 1.0).abs() < 0.2);
    }

    #[test]
    fn iso_snapping_matches_the_typescript_tie_break() {
        assert_eq!(nearest_iso(28), 25);
        assert_eq!(nearest_iso(29), 31);
        assert_eq!(nearest_iso(1_125), 1_000);
        assert_eq!(constrain_freq(28.0, true), 25);
        assert_eq!(constrain_freq(28.0, false), 28);
        assert_eq!(constrain_freq(632.0, true), 630);
        assert_eq!(constrain_freq(632.0, false), 632);
    }

    #[test]
    fn frequency_stepping_matches_the_reference_mappings() {
        assert_eq!(next_frequency(28, 1, true), 31);
        assert_eq!(next_frequency(28, -1, true), 20);
        assert_eq!(next_frequency(28, 1, false), 30);
        assert_eq!(keyboard_step_frequency(28, 1, true), 31);
        assert_eq!(keyboard_step_frequency(28, -1, true), 25);
        assert_eq!(keyboard_step_frequency(1_000, 1, true), 1_250);
        assert_eq!(keyboard_step_frequency(1_000, -1, true), 800);
        assert_eq!(next_frequency(20, -1, true), 20);
    }

    #[test]
    fn slider_positions_use_the_1000_step_log_mapping() {
        assert_eq!(freq_to_slider(20), 0.0);
        assert_eq!(freq_to_slider(20_000), 1_000.0);
        assert_eq!(freq_to_slider(632), 500.0);
        assert_eq!(slider_to_freq(500.0), 632);
        assert_eq!(slider_to_q(500.0), 1.41);
        assert_eq!(q_to_slider(1.41), 499.0);
        assert_eq!(q_to_slider(1.0), 435.0);
        assert_eq!(default_band_freq(0, 10), 31);
        assert_eq!(default_band_freq(1, 8), 80);
        assert_eq!(default_band_freq(0, 5), 63);
    }
}
