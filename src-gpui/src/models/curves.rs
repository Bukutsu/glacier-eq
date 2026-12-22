// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Measurements and target curves, and which of them are drawn.

use std::collections::BTreeSet;

use glacier_app::traces::TraceData;
use glacier_core::autoeq::parse_curve_text;
use gpui_kit::*;

use crate::diagnostics::{Level, record};
use crate::i18n::tr;
use crate::traces_persist::{self, PersistedTraces, TRACE_LIBRARY_LIMIT};
use crate::ui::Notice;

const BUILTIN_TARGET_SOURCES: [(&str, &str); 11] = [
    (
        "∆ Harman MoA 2025",
        include_str!("../../../data/targets/∆ Harman MoA 2025.txt"),
    ),
    (
        "Diffuse Field",
        include_str!("../../../data/targets/Diffuse Field.txt"),
    ),
    (
        "Harman IE 2019",
        include_str!("../../../data/targets/Harman IE 2019.txt"),
    ),
    (
        "Harman OE 2018",
        include_str!("../../../data/targets/Harman OE 2018.txt"),
    ),
    (
        "HiFiEndgame",
        include_str!("../../../data/targets/HiFiEndgame.txt"),
    ),
    (
        "HiFiEndgame MKII",
        include_str!("../../../data/targets/HiFiEndgame MKII.txt"),
    ),
    (
        "HiFiEndgame MKIII",
        include_str!("../../../data/targets/HiFiEndgame MKIII.txt"),
    ),
    (
        "IEF Preference 2025",
        include_str!("../../../data/targets/IEF Preference 2025.txt"),
    ),
    (
        "PEQdB Diamond",
        include_str!("../../../data/targets/PEQdB Diamond.txt"),
    ),
    (
        "PEQdB Diamond β",
        include_str!("../../../data/targets/PEQdB Diamond β.txt"),
    ),
    (
        "PEQdB Ultra",
        include_str!("../../../data/targets/PEQdB Ultra.txt"),
    ),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CurveKind {
    Measurement,
    Target,
}

pub enum ImportError {
    /// The library is full.
    Full,
    /// The curve was added but the library could not be saved.
    Unsaved(String),
}

pub struct Curves {
    /// Built-in targets first, then the user's.
    targets: Vec<TraceData>,
    built_in: BTreeSet<String>,
    measurements: Vec<TraceData>,
    /// IDs of the curves drawn in the graph.
    shown: BTreeSet<String>,
    /// The stored library is damaged and could not be backed up, so it is
    /// never overwritten.
    keep_file: bool,
    load_problem: Option<SharedString>,
}

impl EventEmitter<Notice> for Curves {}

fn built_in_targets() -> Vec<TraceData> {
    BUILTIN_TARGET_SOURCES
        .iter()
        .map(|(name, text)| {
            let slug = name.to_lowercase().replace(' ', "-");
            let points = parse_curve_text(text)
                .unwrap_or_else(|error| panic!("built-in target {name}: {error}"));
            TraceData {
                id: format!("builtin-target:{}", slug),
                name: name.to_string(),
                points: points
                    .into_iter()
                    .map(|(freq, db)| (freq as f32, db as f32))
                    .collect(),
            }
        })
        .collect()
}

impl Curves {
    pub fn load() -> Self {
        let mut targets = built_in_targets();
        let built_in: BTreeSet<String> = targets.iter().map(|t| t.id.clone()).collect();
        let (stored, report) = traces_persist::load(&built_in);
        targets.extend(stored.user_targets);
        let load_problem = report.malformed.then(|| {
            let key = if report.backed_up {
                "library:traces.backupCreated"
            } else {
                "library:traces.backupFailed"
            };
            tr(key, &[("key", "traces")])
        });
        Self {
            targets,
            built_in,
            measurements: stored.measurements,
            shown: stored
                .visible_measurement_ids
                .into_iter()
                .chain(stored.active_target_ids)
                .collect(),
            keep_file: report.blocked,
            load_problem,
        }
    }

    /// What went wrong while loading, once.
    pub fn take_load_problem(&mut self) -> Option<SharedString> {
        self.load_problem.take()
    }

    pub fn list(&self, kind: CurveKind) -> &[TraceData] {
        match kind {
            CurveKind::Measurement => &self.measurements,
            CurveKind::Target => &self.targets,
        }
    }

    pub fn find(&self, kind: CurveKind, id: &str) -> Option<&TraceData> {
        self.list(kind).iter().find(|curve| curve.id == id)
    }

    pub fn is_built_in(&self, id: &str) -> bool {
        self.built_in.contains(id)
    }

    pub fn is_shown(&self, id: &str) -> bool {
        self.shown.contains(id)
    }

    pub fn shown(&self, kind: CurveKind) -> impl Iterator<Item = &TraceData> {
        self.list(kind)
            .iter()
            .filter(|curve| self.is_shown(&curve.id))
    }

    pub fn toggle(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.shown.remove(id) {
            self.shown.insert(id.to_string());
        }
        self.changed(cx);
    }

    /// Draws exactly these curves.
    pub fn show_only(&mut self, ids: impl IntoIterator<Item = String>, cx: &mut Context<Self>) {
        let shown: BTreeSet<String> = ids.into_iter().collect();
        if shown != self.shown {
            self.shown = shown;
            self.changed(cx);
        }
    }

    /// Adds a curve, draws it and returns its ID.
    pub fn add(
        &mut self,
        kind: CurveKind,
        name: String,
        points: Vec<(f32, f32)>,
        cx: &mut Context<Self>,
    ) -> Result<String, ImportError> {
        let (list, own, prefix) = match kind {
            CurveKind::Measurement => {
                let count = self.measurements.len();
                (&mut self.measurements, count, "measurement")
            }
            CurveKind::Target => {
                let count = self.targets.len() - self.built_in.len();
                (&mut self.targets, count, "custom-target")
            }
        };
        if own >= TRACE_LIBRARY_LIMIT {
            return Err(ImportError::Full);
        }
        let id = (1..)
            .map(|number| format!("{prefix}:{number}"))
            .find(|id| !list.iter().any(|curve| curve.id == *id))
            .expect("a finite list leaves numbers free");
        list.push(TraceData {
            id: id.clone(),
            name,
            points,
        });
        self.shown.insert(id.clone());
        cx.notify();
        self.save().map_err(ImportError::Unsaved)?;
        Ok(id)
    }

    /// The library holds this many curves of each kind at most.
    pub fn full_message() -> SharedString {
        let limit = TRACE_LIBRARY_LIMIT.to_string();
        tr("library:traces.collectionLimit", &[("limit", &limit)])
    }

    /// Removes one of the user's curves.
    pub fn remove(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.is_built_in(id) {
            return;
        }
        self.targets.retain(|curve| curve.id != id);
        self.measurements.retain(|curve| curve.id != id);
        self.shown.remove(id);
        self.changed(cx);
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        if let Err(error) = self.save() {
            let args = [("key", "traces"), ("error", error.as_str())];
            cx.emit(Notice::error(tr("library:traces.saveFailed", &args)));
        }
    }

    fn save(&self) -> Result<(), String> {
        if self.keep_file {
            record(
                Level::Warn,
                "traces",
                "Not saving over a damaged library that has no backup",
            );
            return Err("the damaged original has no backup and was kept".to_string());
        }
        let ids = |kind| self.shown(kind).map(|curve| curve.id.clone()).collect();
        traces_persist::save(&PersistedTraces {
            measurements: self.measurements.clone(),
            visible_measurement_ids: ids(CurveKind::Measurement),
            user_targets: self.targets[self.built_in.len()..].to_vec(),
            active_target_ids: ids(CurveKind::Target),
        })
    }
}
