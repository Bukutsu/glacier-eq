// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Persisted measurement/target trace library, mirroring the TS app's
//! localStorage-backed useTraces semantics: per-entry validation,
//! quarantine backup of malformed data before any save overwrites it,
//! and a collection size limit for new additions. GPUI stores one JSON
//! file (traces.json) in the shared app data directory, written atomically.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::app::TraceData;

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
struct StoredFile {
    #[serde(default)]
    measurements: Vec<StoredMeasurement>,
    #[serde(rename = "userTargets", default)]
    user_targets: Vec<StoredTarget>,
    #[serde(rename = "activeTargetIds", default)]
    active_target_ids: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct StoredMeasurement {
    id: String,
    name: String,
    visible: bool,
    points: Vec<StoredPoint>,
}

#[derive(Serialize, Deserialize)]
struct StoredTarget {
    id: String,
    name: String,
    points: Vec<StoredPoint>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
struct StoredPoint {
    freq: f32,
    db: f32,
}

pub fn path() -> Result<PathBuf, String> {
    Ok(crate::settings::data_dir()?.join("traces.json"))
}

pub fn load(builtin_ids: &BTreeSet<String>) -> (PersistedTraces, LoadReport) {
    match path() {
        Ok(path) => load_from(&path, builtin_ids),
        Err(_) => (PersistedTraces::default(), LoadReport::default()),
    }
}

pub fn load_from(path: &Path, builtin_ids: &BTreeSet<String>) -> (PersistedTraces, LoadReport) {
    // Bound the read: a huge or damaged file must not be allocated and
    // parsed whole on the UI thread before recovery can run.
    const MAX_TRACES_BYTES: u64 = 64 * 1024 * 1024;
    let raw = match std::fs::File::open(path) {
        Ok(file) => {
            use std::io::Read as _;
            let mut raw = Vec::new();
            match file.take(MAX_TRACES_BYTES + 1).read_to_end(&mut raw) {
                Ok(_) if raw.len() as u64 > MAX_TRACES_BYTES => {
                    return (
                        PersistedTraces::default(),
                        LoadReport {
                            malformed: true,
                            backed_up: false,
                            blocked: true,
                        },
                    );
                }
                Ok(_) => raw,
                Err(_) => {
                    return (
                        PersistedTraces::default(),
                        LoadReport {
                            malformed: true,
                            backed_up: false,
                            blocked: true,
                        },
                    );
                }
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return (PersistedTraces::default(), LoadReport::default());
        }
        Err(_) => {
            return (
                PersistedTraces::default(),
                LoadReport {
                    malformed: true,
                    backed_up: false,
                    blocked: true,
                },
            );
        }
    };
    let mut malformed = false;
    let value: Value = match serde_json::from_slice(&raw) {
        Ok(value) => value,
        Err(_) => {
            malformed = true;
            Value::Null
        }
    };
    if !value.is_object() {
        malformed = true;
    }
    let mut measurements = Vec::new();
    let mut visible_ids = Vec::new();
    let mut seen_measurements: BTreeSet<String> = BTreeSet::new();
    match value.get("measurements") {
        None => {}
        Some(Value::Array(items)) => {
            for item in items {
                match parse_measurement(item, &mut seen_measurements) {
                    Some((trace, visible, damaged)) => {
                        if damaged {
                            malformed = true;
                        }
                        if visible {
                            visible_ids.push(trace.id.clone());
                        }
                        measurements.push(trace);
                    }
                    None => malformed = true,
                }
            }
        }
        Some(_) => malformed = true,
    }
    let mut user_targets = Vec::new();
    let mut seen_targets: BTreeSet<String> = builtin_ids.clone();
    match value.get("userTargets") {
        None => {}
        Some(Value::Array(items)) => {
            for item in items {
                match parse_target(item, &mut seen_targets) {
                    Some((trace, damaged)) => {
                        if damaged {
                            malformed = true;
                        }
                        user_targets.push(trace);
                    }
                    None => malformed = true,
                }
            }
        }
        Some(_) => malformed = true,
    }
    let existing: BTreeSet<String> = builtin_ids
        .iter()
        .chain(user_targets.iter().map(|target| &target.id))
        .cloned()
        .collect();
    let mut active_ids = Vec::new();
    match value.get("activeTargetIds") {
        None => {}
        Some(Value::Array(items)) => {
            for item in items {
                match item.as_str() {
                    Some(id) if existing.contains(id) => active_ids.push(id.to_string()),
                    _ => malformed = true,
                }
            }
        }
        Some(_) => malformed = true,
    }
    let traces = PersistedTraces {
        measurements,
        visible_measurement_ids: visible_ids,
        user_targets,
        active_target_ids: active_ids,
    };
    if !malformed {
        return (traces, LoadReport::default());
    }
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0);
    let backup = PathBuf::from(format!("{}.bak.{}", path.display(), stamp));
    let backed_up = std::fs::copy(path, &backup).is_ok();
    (
        traces,
        LoadReport {
            malformed: true,
            backed_up,
            blocked: !backed_up,
        },
    )
}

pub fn save(traces: &PersistedTraces) -> Result<(), String> {
    save_to(&path()?, traces)
}

pub fn save_to(path: &Path, traces: &PersistedTraces) -> Result<(), String> {
    let visible: BTreeSet<&str> = traces
        .visible_measurement_ids
        .iter()
        .map(String::as_str)
        .collect();
    let stored = StoredFile {
        measurements: traces
            .measurements
            .iter()
            .map(|trace| StoredMeasurement {
                id: trace.id.clone(),
                name: trace.name.clone(),
                visible: visible.contains(trace.id.as_str()),
                points: stored_points(&trace.points),
            })
            .collect(),
        user_targets: traces
            .user_targets
            .iter()
            .map(|trace| StoredTarget {
                id: trace.id.clone(),
                name: trace.name.clone(),
                points: stored_points(&trace.points),
            })
            .collect(),
        active_target_ids: traces.active_target_ids.clone(),
    };
    let bytes =
        serde_json::to_vec(&stored).map_err(|error| format!("serialize traces: {error}"))?;
    crate::fsutil::atomic_write(path, &bytes)
}

fn stored_points(points: &[(f32, f32)]) -> Vec<StoredPoint> {
    points
        .iter()
        .map(|&(freq, db)| StoredPoint { freq, db })
        .collect()
}

/// Log-domain interpolation of a trace's dB value at a frequency,
/// clamped to the end points (TS interpolateMeasurementDb semantics).
pub(super) fn measurement_db_at(points: &[(f32, f32)], frequency: f32) -> f32 {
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

fn normalize_points(mut points: Vec<(f32, f32)>) -> (Vec<(f32, f32)>, bool) {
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

fn parse_points(value: Option<&Value>) -> Option<(Vec<(f32, f32)>, bool)> {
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

/// Validate imported points as they will be stored: f32-representable,
/// finite, positive frequencies, at least two distinct frequencies.
pub(super) fn validate_import_points(points: &[(f64, f64)]) -> Result<Vec<(f32, f32)>, String> {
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

fn parse_measurement(item: &Value, seen: &mut BTreeSet<String>) -> Option<(TraceData, bool, bool)> {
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

fn parse_target(item: &Value, seen: &mut BTreeSet<String>) -> Option<(TraceData, bool)> {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "glacier-eq-traces-test-{}-{}.json",
            std::process::id(),
            tag
        ))
    }

    fn trace(id: &str, name: &str) -> TraceData {
        TraceData {
            id: id.to_string(),
            name: name.to_string(),
            points: vec![(20.0, 0.0), (1000.0, 1.0), (20000.0, 0.0)],
        }
    }

    #[test]
    fn roundtrip_preserves_traces_and_selections() {
        let path = temp_path("roundtrip");
        let _ = std::fs::remove_file(&path);
        let traces = PersistedTraces {
            measurements: vec![trace("m1", "Mic A")],
            visible_measurement_ids: vec!["m1".to_string()],
            user_targets: vec![trace("custom-target:1", "My Target")],
            active_target_ids: vec!["custom-target:1".to_string()],
        };
        save_to(&path, &traces).expect("save");
        let builtin: BTreeSet<String> = BTreeSet::from(["builtin-1".to_string()]);
        let (loaded, report) = load_from(&path, &builtin);
        assert!(!report.malformed);
        assert_eq!(loaded.measurements.len(), 1);
        assert_eq!(loaded.visible_measurement_ids, vec!["m1"]);
        assert_eq!(loaded.user_targets.len(), 1);
        assert_eq!(loaded.active_target_ids, vec!["custom-target:1"]);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn malformed_entries_drop_and_quarantine_backup() {
        let path = temp_path("malformed");
        std::fs::write(
            &path,
            "{\"measurements\":[{\"id\":\"m1\",\"name\":\"Mic\",\"visible\":true,\"points\":[{\"freq\":20,\"db\":0},{\"freq\":1000,\"db\":1}]},{\"id\":\"m1\",\"name\":\"Dup\",\"visible\":true,\"points\":[{\"freq\":20,\"db\":0},{\"freq\":1000,\"db\":1}]}],\"activeTargetIds\":[\"missing\"]}",
        )
        .expect("seed");
        let builtin: BTreeSet<String> = BTreeSet::from(["builtin-1".to_string()]);
        let (loaded, report) = load_from(&path, &builtin);
        assert_eq!(loaded.measurements.len(), 1);
        assert!(loaded.active_target_ids.is_empty());
        assert!(report.malformed);
        assert!(report.backed_up);
        assert!(!report.blocked);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn invalid_json_quarantines_and_defaults() {
        let path = temp_path("garbage");
        std::fs::write(&path, "not json").expect("seed");
        let (loaded, report) = load_from(&path, &BTreeSet::new());
        assert!(loaded.measurements.is_empty());
        assert!(report.malformed);
        assert!(report.backed_up);
        let _ = std::fs::remove_file(&path);
    }
}

#[cfg(test)]
mod recovery_tests {
    use super::*;

    fn temp_path(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "glacier-eq-traces-r6-{}-{}.json",
            std::process::id(),
            tag
        ))
    }

    #[test]
    fn non_object_root_quarantines() {
        let path = temp_path("root");
        std::fs::write(&path, "[1,2,3]").expect("seed");
        let (loaded, report) = load_from(&path, &BTreeSet::new());
        assert!(loaded.measurements.is_empty());
        assert!(report.malformed && report.backed_up && !report.blocked);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn invalid_entry_does_not_shadow_valid_duplicate() {
        let path = temp_path("mask");
        std::fs::write(
            &path,
            "{\"measurements\":[{\"id\":\"m1\",\"name\":\"Bad\",\"visible\":true,\"points\":[]},{\"id\":\"m1\",\"name\":\"Good\",\"visible\":true,\"points\":[{\"freq\":20,\"db\":0},{\"freq\":1000,\"db\":1}]}],\"activeTargetIds\":[]}",
        )
        .expect("seed");
        let (loaded, report) = load_from(&path, &BTreeSet::new());
        assert_eq!(loaded.measurements.len(), 1);
        assert_eq!(loaded.measurements[0].name, "Good");
        assert!(report.malformed);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn partial_damage_recovers_and_reports_malformed() {
        let path = temp_path("partial");
        std::fs::write(
            &path,
            "{\"measurements\":[{\"id\":\"m1\",\"name\":\"Mic\",\"visible\":true,\"points\":[{\"freq\":0,\"db\":9},{\"freq\":5,\"db\":9},{\"freq\":1000,\"db\":1},{\"freq\":20000,\"db\":0}]}]}",
        )
        .expect("seed");
        let (loaded, report) = load_from(&path, &BTreeSet::new());
        assert_eq!(loaded.measurements.len(), 1);
        assert_eq!(loaded.measurements[0].points.len(), 2);
        assert!(report.malformed && report.backed_up);
        let _ = std::fs::remove_file(&path);
    }
}

#[cfg(test)]
mod reference_tests {
    use super::*;

    #[test]
    fn persisted_points_renormalize_at_1khz() {
        let path = std::env::temp_dir().join(format!(
            "glacier-eq-traces-r7-{}-ref.json",
            std::process::id()
        ));
        std::fs::write(
            &path,
            "{\"measurements\":[{\"id\":\"m1\",\"name\":\"Mic\",\"visible\":true,\"points\":[{\"freq\":100,\"db\":0},{\"freq\":10000,\"db\":10}]}]}",
        )
        .expect("seed");
        let (loaded, _) = load_from(&path, &BTreeSet::new());
        assert_eq!(loaded.measurements.len(), 1);
        let points = &loaded.measurements[0].points;
        assert!(
            (points[0].1 + 5.0).abs() < 0.01,
            "low point: {}",
            points[0].1
        );
        assert!(
            (points[1].1 - 5.0).abs() < 0.01,
            "high point: {}",
            points[1].1
        );
        let _ = std::fs::remove_file(&path);
    }
}
