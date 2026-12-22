// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Trace library rules: stored shape, point normalization and import limits.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One imported measurement or target curve.
#[derive(Clone, Debug, PartialEq)]
pub struct TraceData {
    pub id: String,
    pub name: String,
    pub points: Vec<(f32, f32)>,
}

pub const TRACE_LIBRARY_LIMIT: usize = 2000;
const MAX_PERSISTED_POINTS: usize = 100_000;

#[derive(Clone, Default)]
pub struct PersistedTraces {
    pub measurements: Vec<TraceData>,
    pub visible_measurement_ids: Vec<String>,
    pub user_targets: Vec<TraceData>,
    pub active_target_ids: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct LoadReport {
    pub malformed: bool,
    pub backed_up: bool,
    pub blocked: bool,
}

#[derive(Serialize, Deserialize)]
pub struct StoredFile {
    #[serde(default)]
    pub measurements: Vec<StoredMeasurement>,
    #[serde(rename = "userTargets", default)]
    pub user_targets: Vec<StoredTarget>,
    #[serde(rename = "activeTargetIds", default)]
    pub active_target_ids: Vec<String>,
}

#[derive(Serialize, Deserialize)]
pub struct StoredMeasurement {
    pub id: String,
    pub name: String,
    pub visible: bool,
    pub points: Vec<StoredPoint>,
}

#[derive(Serialize, Deserialize)]
pub struct StoredTarget {
    pub id: String,
    pub name: String,
    pub points: Vec<StoredPoint>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct StoredPoint {
    pub freq: f32,
    pub db: f32,
}

pub fn stored_points(points: &[(f32, f32)]) -> Vec<StoredPoint> {
    points
        .iter()
        .map(|&(freq, db)| StoredPoint { freq, db })
        .collect()
}

pub fn normalize_points(mut points: Vec<(f32, f32)>) -> (Vec<(f32, f32)>, bool) {
    points.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut normalized: Vec<(f32, f32)> = Vec::with_capacity(points.len());
    let mut damaged = false;
    for point in points {
        if !(20.0..=20_000.0).contains(&point.0) {
            damaged = true;
            continue;
        }
        if let Some(last) = normalized.last_mut()
            && last.0 == point.0
        {
            *last = point;
            damaged = true;
            continue;
        }
        normalized.push(point);
    }
    (normalized, damaged)
}

pub fn parse_points(value: Option<&Value>) -> Option<(Vec<(f32, f32)>, bool)> {
    let items = value?.as_array()?;
    if items.len() > MAX_PERSISTED_POINTS {
        return None;
    }
    let mut points: Vec<(f32, f32)> = Vec::with_capacity(items.len());
    for item in items {
        let freq = item.get("freq")?.as_f64()?;
        let db = item.get("db")?.as_f64()?;
        if !freq.is_finite() || !db.is_finite() {
            return None;
        }
        let (freq, db) = (freq as f32, db as f32);
        if !freq.is_finite() || !db.is_finite() {
            return None;
        }
        points.push((freq, db));
    }
    let (normalized, damaged) = normalize_points(points);
    if normalized.len() < 2 {
        return None;
    }
    // Persisted traces are stored 1 kHz-normalized; renormalizing on load
    // recovers traces whose reference offset drifted (TS parity).
    let reference = measurement_db_at(&normalized, 1_000.0);
    if !reference.is_finite() {
        return None;
    }
    let normalized: Vec<(f32, f32)> = normalized
        .into_iter()
        .map(|(freq, db)| (freq, db - reference))
        .collect();
    if normalized.iter().any(|(_, db)| !db.is_finite()) {
        return None;
    }
    Some((normalized, damaged))
}

pub fn measurement_db_at(points: &[(f32, f32)], frequency: f32) -> f32 {
    if points.is_empty() {
        return 0.0;
    }
    if frequency <= points[0].0 {
        return points[0].1;
    }
    let last = points.len() - 1;
    if frequency >= points[last].0 {
        return points[last].1;
    }
    let high = points.partition_point(|point| point.0 < frequency);
    let low = high - 1;
    let (low_freq, low_db) = points[low];
    let (high_freq, high_db) = points[high];
    if high_freq <= low_freq {
        return high_db;
    }
    let span = high_freq.log10() - low_freq.log10();
    if span <= 0.0 {
        return high_db;
    }
    let ratio = (frequency.log10() - low_freq.log10()) / span;
    low_db + (high_db - low_db) * ratio
}

pub fn validate_import_points(points: &[(f64, f64)]) -> Result<Vec<(f32, f32)>, String> {
    let mut converted: Vec<(f32, f32)> = Vec::with_capacity(points.len());
    for &(freq, db) in points {
        let (freq, db) = (freq as f32, db as f32);
        if !freq.is_finite() || !db.is_finite() || freq <= 0.0 {
            return Err("invalid point".to_string());
        }
        converted.push((freq, db));
    }
    let (normalized, _) = normalize_points(converted);
    if normalized.len() < 2 {
        return Err("at least two distinct frequencies required".to_string());
    }
    Ok(normalized)
}

pub fn parse_measurement(
    item: &Value,
    seen: &mut BTreeSet<String>,
) -> Option<(TraceData, bool, bool)> {
    let id = item.get("id")?.as_str()?;
    let name = item.get("name")?.as_str()?;
    let visible = item.get("visible")?.as_bool()?;
    let (points, damaged) = parse_points(item.get("points"))?;
    if id.is_empty() || !seen.insert(id.to_string()) {
        return None;
    }
    Some((
        TraceData {
            id: id.to_string(),
            name: name.to_string(),
            points,
        },
        visible,
        damaged,
    ))
}

pub fn parse_target(item: &Value, seen: &mut BTreeSet<String>) -> Option<(TraceData, bool)> {
    let id = item.get("id")?.as_str()?;
    let name = item.get("name")?.as_str()?;
    let (points, damaged) = parse_points(item.get("points"))?;
    if id.is_empty() || !seen.insert(id.to_string()) {
        return None;
    }
    Some((
        TraceData {
            id: id.to_string(),
            name: name.to_string(),
            points,
        },
        damaged,
    ))
}

const TARGET_KEYWORDS: &[&str] = &[
    "target",
    "harman",
    "ief",
    "diffuse field",
    "diffuse-field",
    "diffuse_field",
    "free field",
    "free-field",
    "free_field",
    "house curve",
    "house-curve",
    "house_curve",
    "housecurve",
    "preference",
    "tilt",
    "df-neutral",
    "df_neutral",
    "jm-1",
    "soundid",
    "reference",
    "bass boost",
    "bass-boost",
    "bass_boost",
    "autoeq target",
    "autoeq-target",
    "autoeq_target",
    "peqdb",
    "endgame",
    "hifiendgame",
    "compensation",
];

const MEASUREMENT_KEYWORDS: &[&str] = &[
    "measurement",
    "meas",
    "raw",
    "sample",
    "coupler",
    "coupled",
    "711",
    "5128",
    "iec",
    "spl",
    "sweep",
];

/// Guesses whether an imported curve is a target rather than a measurement:
/// from the file's header, then its name, then how sparse it is.
pub fn looks_like_target(name: &str, content: &str, point_count: usize) -> bool {
    let header: String = content
        .lines()
        .take(30)
        .filter(|line| {
            let trimmed = line.trim_start().to_lowercase();
            trimmed.starts_with("#")
                || trimmed.starts_with("/")
                || trimmed.starts_with("*")
                || trimmed.starts_with(";")
                || trimmed.starts_with("frequency")
                || trimmed.starts_with("freq")
        })
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    if TARGET_KEYWORDS.iter().any(|kw| header.contains(kw)) {
        return true;
    }
    if MEASUREMENT_KEYWORDS.iter().any(|kw| header.contains(kw)) {
        return false;
    }
    let lower_name = name.to_lowercase();
    let is_target_name = TARGET_KEYWORDS.iter().any(|kw| lower_name.contains(kw));
    let is_meas_name = MEASUREMENT_KEYWORDS
        .iter()
        .any(|kw| lower_name.contains(kw));
    if is_target_name && !is_meas_name {
        return true;
    }
    if is_meas_name {
        return false;
    }
    (2..=45).contains(&point_count)
}

#[cfg(test)]
mod classify_tests {
    use super::looks_like_target;

    #[test]
    fn classifier_matches_ts_precedence() {
        // Sparse curves default to target; measurement keywords in the
        // filename win over target keywords; header hints win over names.
        assert!(looks_like_target("flat", "", 3));
        assert!(!looks_like_target("raw-target", "", 3));
        assert!(!looks_like_target("raw", "", 100));
        assert!(looks_like_target("target", "", 100));
        assert!(looks_like_target("meas", "# Harman target\n", 100));
        assert!(!looks_like_target("target", "# measurement sweep\n", 100));
        assert!(!looks_like_target("curve", "", 100));
    }
}
