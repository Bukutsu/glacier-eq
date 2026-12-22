// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Online measurement database: parsing, validation, ranking and search.
//! Downloading and caching live in the frontend platform layer.

use std::collections::{BTreeMap, HashMap};
use std::io::Read;

use serde::{Deserialize, Serialize};
#[cfg(test)]
use serde_json::Value;

pub const DATABASE_URL: &str =
    "https://raw.githubusercontent.com/PEQHUB/Squig-Rank/main/public/data/curves.json";
pub const MAX_DATABASE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_DEVICE_COUNT: usize = 100_000;
const MAX_DEVICE_ID_LENGTH: usize = 1024;
const MAX_FREQUENCY_COUNT: usize = 100_000;
const MIN_FREQUENCY: f64 = 20.0;
const MAX_FREQUENCY: f64 = 20_000.0;

pub const MIN_MEASUREMENTS_TO_RANK: usize = 3;
pub const MIN_MEASUREMENTS_FOR_PICK: usize = 5;
pub const UNUSUAL_AGREEMENT_DB: f64 = 1.0;
const LEVEL_BAND: (f64, f64) = (200.0, 2000.0);
const COMPARE_BAND: (f64, f64) = (20.0, 8000.0);
const SMOOTHING_WINDOW: usize = 5;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Quality {
    pub rank: usize,
    pub of: usize,
    pub agreement: f64,
    pub confident: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OnlineDevice {
    pub id: String,
    pub brand: String,
    pub name: String,
    pub price: Option<f64>,
    pub source: String,
    pub quality: Option<Quality>,
}

#[derive(Clone, Debug)]
struct CurveEntry {
    values: Vec<f32>,
    price: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct OnlineDatabase {
    raw_frequencies: Vec<f64>,
    curves: HashMap<String, CurveEntry>,
    order: Vec<String>,
    pub devices: Vec<OnlineDevice>,
    pub total_count: usize,
    /// Entries left out because they were damaged.
    pub skipped: usize,
}

fn invalid(section: &str, reason: impl AsRef<str>) -> String {
    format!("Invalid online database {section}: {}", reason.as_ref())
}

#[derive(Deserialize)]
struct RawDatabase {
    meta: RawMeta,
    curves: BTreeMap<String, Lenient<RawCurve>>,
}

/// One damaged entry must not cost the user the other thousands.
#[derive(Deserialize)]
#[serde(untagged)]
enum Lenient<T> {
    Usable(T),
    Unusable(serde::de::IgnoredAny),
}

impl<T> Lenient<T> {
    fn usable(self) -> Option<T> {
        match self {
            Self::Usable(value) => Some(value),
            Self::Unusable(_) => None,
        }
    }
}

#[derive(Deserialize)]
struct RawMeta {
    frequencies: Vec<f64>,
}

#[derive(Deserialize)]
struct RawCurve {
    d: Vec<f64>,
    #[serde(default)]
    p: Option<Lenient<f64>>,
}

fn validate_device_id(id: &str) -> Result<(), String> {
    if id.trim().is_empty() || id.len() > MAX_DEVICE_ID_LENGTH || id.starts_with("meta:") {
        return Err(invalid("manifest", format!("unusable device ID {id:?}")));
    }
    let Some(separator) = id.find("::") else {
        return Err(invalid(
            "manifest",
            format!("device ID {id:?} must contain a source and name"),
        ));
    };
    if separator == 0
        || separator + 2 >= id.len()
        || id[..separator].trim().is_empty()
        || id[separator + 2..].trim().is_empty()
    {
        return Err(invalid(
            "manifest",
            format!("device ID {id:?} must contain a source and name"),
        ));
    }
    Ok(())
}

fn validate_frequencies(frequencies: Vec<f64>) -> Result<Vec<f64>, String> {
    if frequencies.len() < 2 || frequencies.len() > MAX_FREQUENCY_COUNT {
        return Err(invalid(
            "curves",
            format!("frequencies must contain between 2 and {MAX_FREQUENCY_COUNT} values"),
        ));
    }
    let mut previous = f64::NEG_INFINITY;
    let mut previous_f32 = f32::NEG_INFINITY;
    for frequency in &frequencies {
        if !frequency.is_finite() || !(MIN_FREQUENCY..=MAX_FREQUENCY).contains(frequency) {
            return Err(invalid(
                "curves",
                format!("frequencies must be finite and within {MIN_FREQUENCY}-{MAX_FREQUENCY} Hz"),
            ));
        }
        if *frequency <= previous {
            return Err(invalid("curves", "frequencies must be strictly increasing"));
        }
        // Points are stored as f32: frequencies that collapse to the same
        // f32 would produce duplicate-frequency curves that cannot persist.
        let as_f32 = *frequency as f32;
        if !as_f32.is_finite() || as_f32 <= previous_f32 {
            return Err(invalid("curves", "frequencies must be strictly increasing"));
        }
        previous_f32 = as_f32;
        previous = *frequency;
    }
    Ok(frequencies)
}

fn parse_curve_values(
    values: Vec<f64>,
    expected_len: usize,
    device_id: &str,
) -> Result<Vec<f32>, String> {
    if values.len() != expected_len {
        return Err(invalid(
            "curves",
            format!("curve {device_id:?} must contain {expected_len} values"),
        ));
    }
    let mut converted = Vec::with_capacity(expected_len);
    for db in values {
        if !db.is_finite() {
            return Err(invalid(
                "curves",
                format!("curve {device_id:?} must contain only finite numbers"),
            ));
        }
        let value = db as f32;
        if !value.is_finite() {
            return Err(invalid(
                "curves",
                format!("curve {device_id:?} contains a value outside the supported range"),
            ));
        }
        converted.push(value);
    }
    Ok(converted)
}

type ParsedDatabase = (Vec<f64>, Vec<(String, CurveEntry)>, usize);

fn parse_database(raw: RawDatabase) -> Result<ParsedDatabase, String> {
    let frequencies = validate_frequencies(raw.meta.frequencies)?;
    if raw.curves.is_empty() || raw.curves.len() > MAX_DEVICE_COUNT {
        return Err(invalid(
            "curves",
            format!("curves must contain between 1 and {MAX_DEVICE_COUNT} devices"),
        ));
    }
    let total = raw.curves.len();
    let entries: Vec<(String, CurveEntry)> = raw
        .curves
        .into_iter()
        .filter_map(|(id, curve)| {
            let curve = curve.usable()?;
            validate_device_id(&id).ok()?;
            let values = parse_curve_values(curve.d, frequencies.len(), &id).ok()?;
            let price = curve.p.and_then(Lenient::usable).filter(|p| p.is_finite());
            Some((id, CurveEntry { values, price }))
        })
        .collect();
    if entries.is_empty() {
        return Err(invalid("curves", "no usable measurements"));
    }
    let skipped = total - entries.len();
    Ok((frequencies, entries, skipped))
}

fn model_key(device_id: &str) -> String {
    let Some(separator) = device_id.find("::") else {
        return device_id.to_string();
    };
    let source = &device_id[..separator];
    let rig = if source.ends_with("5128") {
        "5128:"
    } else {
        ""
    };
    let name = &device_id[separator + 2..];
    let normalized: String = name
        .to_lowercase()
        .chars()
        .filter(|ch| ch.is_alphanumeric() || *ch == '(' || *ch == ')')
        .collect();
    format!("{rig}{normalized}")
}

fn median(values: &mut [f64]) -> f64 {
    values.sort_by(|a, b| a.total_cmp(b));
    let mid = values.len() / 2;
    if values.len() % 2 == 1 {
        values[mid]
    } else {
        (values[mid - 1] + values[mid]) / 2.0
    }
}

fn rms(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    (values.iter().map(|value| value * value).sum::<f64>() / values.len() as f64).sqrt()
}

fn in_band(frequencies: &[f64], (lo, hi): (f64, f64)) -> Vec<usize> {
    frequencies
        .iter()
        .enumerate()
        .filter_map(|(index, frequency)| (*frequency >= lo && *frequency <= hi).then_some(index))
        .collect()
}

fn roughness(curve: &[f64]) -> f64 {
    let half = SMOOTHING_WINDOW / 2;
    if curve.len() <= half * 2 {
        return 0.0;
    }
    let mut residuals = Vec::with_capacity(curve.len() - half * 2);
    for index in half..curve.len() - half {
        let sum: f64 = curve[index - half..=index + half].iter().sum();
        residuals.push(curve[index] - sum / SMOOTHING_WINDOW as f64);
    }
    rms(&residuals)
}

fn rank_measurements(
    frequencies: &[f64],
    curves: &HashMap<String, CurveEntry>,
) -> HashMap<String, Quality> {
    let level_band = in_band(frequencies, LEVEL_BAND);
    let compare_band = in_band(frequencies, COMPARE_BAND);
    if level_band.is_empty() || compare_band.is_empty() {
        return HashMap::new();
    }
    let mut groups: HashMap<String, Vec<String>> = HashMap::new();
    for id in curves.keys() {
        groups.entry(model_key(id)).or_default().push(id.clone());
    }
    let mut ranked = HashMap::new();
    for mut ids in groups.into_values() {
        if ids.len() < MIN_MEASUREMENTS_TO_RANK {
            continue;
        }
        ids.sort();
        let mut by_shape: HashMap<Vec<u32>, Vec<String>> = HashMap::new();
        for id in &ids {
            let shape = curves[id]
                .values
                .iter()
                .map(|value| value.to_bits())
                .collect::<Vec<_>>();
            by_shape.entry(shape).or_default().push(id.clone());
        }
        if by_shape.len() < MIN_MEASUREMENTS_TO_RANK {
            continue;
        }
        let mut copies: Vec<Vec<String>> = by_shape.into_values().collect();
        copies.sort_by(|left, right| left[0].cmp(&right[0]));
        let distinct: Vec<String> = copies.iter().map(|group| group[0].clone()).collect();
        let aligned: Vec<Vec<f64>> = distinct
            .iter()
            .map(|id| {
                let curve = &curves[id].values;
                let level = level_band
                    .iter()
                    .map(|index| f64::from(curve[*index]))
                    .sum::<f64>()
                    / level_band.len() as f64;
                curve
                    .iter()
                    .map(|value| f64::from(*value) - level)
                    .collect()
            })
            .collect();
        let consensus: Vec<f64> = (0..frequencies.len())
            .map(|index| {
                let mut values: Vec<f64> = aligned.iter().map(|curve| curve[index]).collect();
                median(&mut values)
            })
            .collect();
        let mut scored: Vec<(usize, String, f64, f64)> = distinct
            .iter()
            .enumerate()
            .map(|(position, id)| {
                let agreement = rms(&compare_band
                    .iter()
                    .map(|index| aligned[position][*index] - consensus[*index])
                    .collect::<Vec<_>>());
                let score = agreement + roughness(&aligned[position]);
                (position, id.clone(), agreement, score)
            })
            .collect();
        scored.sort_by(|left, right| {
            left.3
                .total_cmp(&right.3)
                .then_with(|| left.1.cmp(&right.1))
        });
        let confident = scored.len() >= MIN_MEASUREMENTS_FOR_PICK
            && scored
                .first()
                .is_some_and(|entry| entry.2 <= UNUSUAL_AGREEMENT_DB);
        let of = scored.len();
        for (index, (position, _id, agreement, _score)) in scored.into_iter().enumerate() {
            let quality = Quality {
                rank: index + 1,
                of,
                agreement,
                confident,
            };
            for copy in &copies[position] {
                ranked.insert(copy.clone(), quality.clone());
            }
        }
    }
    ranked
}

/// Rank same-model measurement curves by agreement with their group
/// consensus. Curves are (frequency axis, per-id dB values); ids too
/// few in their model group are absent from the result, as are exact
/// duplicates beyond their shared rank.
pub fn rank_measurement_curves(
    frequencies: &[f64],
    curves: &BTreeMap<String, Vec<f32>>,
) -> HashMap<String, Quality> {
    let entries: HashMap<String, CurveEntry> = curves
        .iter()
        .map(|(id, values)| {
            (
                id.clone(),
                CurveEntry {
                    values: values.clone(),
                    price: None,
                },
            )
        })
        .collect();
    rank_measurements(frequencies, &entries)
}

fn split_source(id: &str) -> (String, String, String) {
    let Some(separator) = id.find("::") else {
        return (id.to_string(), id.to_string(), String::new());
    };
    let source = id[..separator].to_string();
    let full_name = &id[separator + 2..];
    match full_name.find(' ') {
        Some(index) if index > 0 => (
            source,
            full_name[..index].to_string(),
            full_name[index + 1..].to_string(),
        ),
        _ => (source.clone(), source, full_name.to_string()),
    }
}

impl OnlineDatabase {
    fn from_raw(raw: RawDatabase) -> Result<Self, String> {
        let (frequencies, entries, skipped) = parse_database(raw)?;
        let mut curves = HashMap::with_capacity(entries.len());
        let mut order = Vec::with_capacity(entries.len());
        for (id, entry) in entries {
            order.push(id.clone());
            curves.insert(id, entry);
        }
        let quality = rank_measurements(&frequencies, &curves);
        let mut devices = Vec::with_capacity(order.len());
        for id in &order {
            let (source, brand, name) = split_source(id);
            devices.push(OnlineDevice {
                id: id.clone(),
                brand,
                name,
                price: curves[id].price,
                source,
                quality: quality.get(id).cloned(),
            });
        }
        devices.sort_by(|a, b| {
            format!("{} {}", a.brand, a.name)
                .to_lowercase()
                .cmp(&format!("{} {}", b.brand, b.name).to_lowercase())
                .then_with(|| {
                    let rank_a = a.quality.as_ref().map_or(usize::MAX, |q| q.rank);
                    let rank_b = b.quality.as_ref().map_or(usize::MAX, |q| q.rank);
                    rank_a.cmp(&rank_b)
                })
                .then_with(|| a.source.cmp(&b.source))
        });
        let total_count = devices.len();
        Ok(Self {
            raw_frequencies: frequencies,
            curves,
            order,
            devices,
            total_count,
            skipped,
        })
    }

    #[cfg(test)]
    pub fn from_json_bytes(bytes: &[u8]) -> Result<Self, String> {
        Self::from_reader(bytes)
    }

    pub fn from_reader(reader: impl Read) -> Result<Self, String> {
        Self::read_bounded(reader, MAX_DATABASE_BYTES)
    }

    fn read_bounded(reader: impl Read, max: u64) -> Result<Self, String> {
        // Probe one byte past the limit so a valid JSON prefix isn't accepted.
        let mut reader = reader.take(max + 1);
        let result = serde_json::from_reader(&mut reader);
        if reader.limit() == 0 {
            return Err(invalid("curves", format!("exceeds {max} bytes")));
        }
        let raw = result.map_err(|error| invalid("curves", format!("invalid JSON: {error}")))?;
        Self::from_raw(raw)
    }

    /// A database carrying only an already-parsed device list (no curve
    /// payloads). Search and ranking metadata ride on the devices, so
    /// find() works unchanged; curve loading still needs a full parse.
    pub fn from_devices(devices: Vec<OnlineDevice>) -> Self {
        let order = devices.iter().map(|device| device.id.clone()).collect();
        let total_count = devices.len();
        Self {
            raw_frequencies: Vec::new(),
            curves: HashMap::new(),
            order,
            devices,
            total_count,
            skipped: 0,
        }
    }

    pub fn load_points(&self, id: &str) -> Result<Vec<(f32, f32)>, String> {
        let curve = self.curves.get(id).ok_or_else(|| {
            "Curve not found in local cache. Please download the database.".to_string()
        })?;
        let mut points: Vec<(f32, f32)> = self
            .raw_frequencies
            .iter()
            .zip(curve.values.iter())
            .map(|(frequency, db)| (*frequency as f32, *db))
            .collect();
        if points.len() < 2 {
            return Ok(points);
        }
        let reference = interpolate_db(&points, 1000.0);
        if !reference.is_finite() {
            return Err("Curve normalization produced non-finite dB values".into());
        }
        for point in &mut points {
            point.1 -= reference;
            if !point.0.is_finite() || !point.1.is_finite() {
                return Err("Curve normalization produced non-finite dB values".into());
            }
        }
        Ok(points)
    }

    pub fn find(
        &self,
        query: &str,
        owner: Option<&str>,
    ) -> (Vec<&OnlineDevice>, usize, Vec<String>) {
        const LIMIT: usize = 50;
        let normalized = query.trim().to_lowercase();
        let tokens: Vec<&str> = if normalized.is_empty() {
            Vec::new()
        } else {
            normalized.split_whitespace().collect()
        };
        let mut buckets: [Vec<&OnlineDevice>; 3] = [Vec::new(), Vec::new(), Vec::new()];
        let mut owners: Vec<String> = Vec::new();
        let mut total = 0usize;
        for device in &self.devices {
            let name = format!("{} {}", device.brand, device.name).to_lowercase();
            let source = device.source.to_lowercase();
            let matches_name = !normalized.is_empty() && fuzzy_match(&normalized, &name);
            let matches_source = !normalized.is_empty() && fuzzy_match(&normalized, &source);
            let matches_both =
                !normalized.is_empty() && fuzzy_match(&normalized, &format!("{name} {source}"));
            if !normalized.is_empty() && !matches_name && !matches_source && !matches_both {
                continue;
            }
            if !owners.iter().any(|item| item == &device.source) {
                owners.push(device.source.clone());
            }
            if !normalized.is_empty() && owner.is_some_and(|selected| device.source != selected) {
                continue;
            }
            let words: Vec<&str> = name.split_whitespace().collect();
            let rank = if !matches_name {
                2
            } else if tokens.iter().all(|token| name.contains(token)) {
                0
            } else if tokens
                .iter()
                .all(|token| words.iter().any(|word| fuzzy_match(token, word)))
            {
                1
            } else {
                2
            };
            total += 1;
            if buckets[rank].len() < LIMIT {
                buckets[rank].push(device);
            }
        }
        owners.sort();
        let mut results = Vec::new();
        for bucket in buckets {
            for device in bucket {
                if results.len() >= LIMIT {
                    break;
                }
                results.push(device);
            }
        }
        (results, total, owners)
    }

    pub fn curve_count(&self) -> usize {
        self.order.len()
    }
}

fn interpolate_db(points: &[(f32, f32)], frequency: f32) -> f32 {
    if points.is_empty() {
        return 0.0;
    }
    if frequency <= points[0].0 {
        return points[0].1;
    }
    if frequency >= points[points.len() - 1].0 {
        return points[points.len() - 1].1;
    }
    let mut low = 0usize;
    let mut high = points.len() - 1;
    while high - low > 1 {
        let mid = (low + high) / 2;
        if points[mid].0 < frequency {
            low = mid;
        } else {
            high = mid;
        }
    }
    let low_point = points[low];
    let high_point = points[high];
    let span = f64::from(high_point.0).log10() - f64::from(low_point.0).log10();
    if span <= 0.0 {
        return low_point.1;
    }
    let ratio = (f64::from(frequency).log10() - f64::from(low_point.0).log10()) / span;
    low_point.1 + (high_point.1 - low_point.1) * ratio as f32
}

pub fn fuzzy_match(query: &str, target: &str) -> bool {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return true;
    }
    let target = target.to_lowercase();
    query.split_whitespace().all(|token| {
        let mut start = 0usize;
        for ch in token.chars() {
            let Some(offset) = target[start..].find(ch) else {
                return false;
            };
            start += offset + ch.len_utf8();
        }
        true
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn database_limit_includes_trailing_whitespace() {
        let mut bytes = serde_json::to_vec(&sample_database()).unwrap();
        let max = bytes.len() as u64;
        OnlineDatabase::read_bounded(bytes.as_slice(), max).unwrap();
        bytes.push(b' ');
        let error = OnlineDatabase::read_bounded(bytes.as_slice(), max).unwrap_err();
        assert!(error.contains("exceeds"));
    }

    fn sample_database() -> Value {
        serde_json::json!({
            "meta": {"frequencies": [20.0, 200.0, 1000.0, 2000.0, 5000.0, 8000.0]},
            "curves": {
                "rig1::Acme Phone": {"d": [0.0, 0.0, 0.0, 0.0, 0.0, 0.0], "p": 99.0},
                "rig2::Acme Phone": {"d": [0.1, 0.0, 0.0, 0.0, 0.1, 0.0], "p": 99.0},
                "rig3::Acme Phone": {"d": [-0.1, 0.0, 0.0, 0.0, -0.1, 0.0], "p": 99.0},
                "rig1::Other": {"d": [0.0, 1.0, 2.0, 1.0, 0.0, 0.0]}
            }
        })
    }

    #[test]
    fn parses_validates_and_ranks_curves() {
        let value = sample_database();
        let bytes = serde_json::to_vec(&value).unwrap();
        let db = OnlineDatabase::from_json_bytes(&bytes).unwrap();
        assert_eq!(db.total_count, 4);
        let phone = db
            .devices
            .iter()
            .find(|device| device.id == "rig1::Acme Phone")
            .unwrap();
        assert_eq!(phone.brand, "Acme");
        assert_eq!(phone.name, "Phone");
        assert_eq!(phone.price, Some(99.0));
        let quality = phone.quality.as_ref().unwrap();
        assert_eq!(quality.of, 3);
        assert!(!quality.confident);
        assert!(quality.rank <= 3);
    }

    #[test]
    fn damaged_entries_are_skipped_and_counted() {
        let mut value = sample_database();
        value["curves"]["rig1::Short"] = serde_json::json!({"d": [0.0]});
        value["curves"]["rig1::Null"] = serde_json::json!({"d": [null, 0, 0, 0, 0, 0]});
        value["curves"]["no separator"] = value["curves"]["rig1::Other"].clone();
        value["curves"]["rig1::Other"]["p"] = "free".into();
        let db = OnlineDatabase::from_json_bytes(value.to_string().as_bytes()).unwrap();
        assert_eq!((db.total_count, db.skipped), (4, 3));
        let other = db.devices.iter().find(|d| d.id == "rig1::Other").unwrap();
        assert_eq!(other.price, None);
    }

    #[test]
    fn rejects_values_that_overflow_f32() {
        let value = serde_json::json!({
            "meta": {"frequencies": [20.0, 1000.0, 20000.0]},
            "curves": {"rig::Huge": {"d": [0.0, 1.0, 1e40]}}
        });
        assert!(OnlineDatabase::from_json_bytes(value.to_string().as_bytes()).is_err());
    }

    #[test]
    fn rejects_invalid_ids_and_frequencies() {
        let bad_id = serde_json::json!({
            "meta": {"frequencies": [20.0, 1000.0]},
            "curves": {"badid": {"d": [0.0, 0.0]}}
        });
        assert!(OnlineDatabase::from_json_bytes(&serde_json::to_vec(&bad_id).unwrap()).is_err());
        let bad_freq = serde_json::json!({
            "meta": {"frequencies": [20.0, 20.0]},
            "curves": {"rig::Name": {"d": [0.0, 0.0]}}
        });
        assert!(OnlineDatabase::from_json_bytes(&serde_json::to_vec(&bad_freq).unwrap()).is_err());
    }

    #[test]
    fn search_ranks_literal_matches_and_supports_owner() {
        let value = sample_database();
        let db = OnlineDatabase::from_json_bytes(&serde_json::to_vec(&value).unwrap()).unwrap();
        let (results, total, owners) = db.find("acme", None);
        assert_eq!(total, 3);
        assert_eq!(results.len(), 3);
        assert_eq!(owners, vec!["rig1", "rig2", "rig3"]);
        let (filtered, total, _) = db.find("acme", Some("rig2"));
        assert_eq!(total, 1);
        assert_eq!(filtered[0].source, "rig2");
        let (_, total, _) = db.find("zzzz", None);
        assert_eq!(total, 0);
    }

    #[test]
    fn curve_points_are_normalized_at_one_khz() {
        let value = sample_database();
        let db = OnlineDatabase::from_json_bytes(&serde_json::to_vec(&value).unwrap()).unwrap();
        let points = db.load_points("rig1::Other").unwrap();
        assert_eq!(points.len(), 6);
        assert!((points[2].1 - 0.0).abs() < 1e-5);
    }
}
