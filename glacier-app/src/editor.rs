// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! The EQ being edited: its bands, its identity, its undo history and the
//! limits of the DAC it is meant for. No UI and no I/O.

use glacier_core::device::capabilities::DESKTOP_DAC_CAPS;
use glacier_core::device::{DeviceCapabilities, DeviceProfile, Protocol, UNKNOWN};
use glacier_core::eq::graph::{
    clamp_freq, compute_response_curve, default_band_freq, default_peq, next_frequency,
};
use glacier_core::eq::iir_math::EqResponseModel;
use glacier_core::profiles::DEFAULT_PROFILE_NAME;
use glacier_core::{Filter, FilterType, PEQData};

use crate::history::History;

const MAX_HISTORY: usize = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Field {
    Frequency,
    Gain,
    Q,
    Preamp,
}

impl Field {
    pub const ALL: [Self; 4] = [Self::Frequency, Self::Gain, Self::Q, Self::Preamp];

    /// Values closer than this are the same.
    fn epsilon(self) -> f64 {
        match self {
            Self::Frequency => 0.5,
            _ => 1e-9,
        }
    }
}

/// What the EQ is designed for: the connected DAC, or a generic one.
#[derive(Clone)]
pub struct Target {
    pub caps: DeviceCapabilities,
    pub model: EqResponseModel,
    pub protocol: &'static Protocol,
}

impl Default for Target {
    fn default() -> Self {
        Self {
            caps: DESKTOP_DAC_CAPS.clone(),
            model: EqResponseModel::CanonicalQ,
            protocol: &UNKNOWN,
        }
    }
}

impl From<&DeviceProfile> for Target {
    fn from(profile: &DeviceProfile) -> Self {
        Self {
            caps: profile.caps.clone(),
            model: profile.protocol.eq.map_or_default(|eq| eq.response_model()),
            protocol: profile.protocol,
        }
    }
}

impl Target {
    /// Fits an EQ to this DAC's limits. Bands beyond its band count are kept,
    /// so that moving to a bigger DAC and back loses nothing.
    pub fn fit(&self, peq: &PEQData) -> PEQData {
        let mut fitted = peq.clone();
        let count = fitted.filters.len().min(self.caps.num_bands);
        let beyond = fitted.filters.split_off(count);
        fitted.clamp_to_capabilities(&self.caps);
        fitted.filters.extend(beyond);
        for (index, filter) in fitted.filters.iter_mut().enumerate() {
            filter.index = index as u8;
        }
        fitted
    }

    pub fn range(&self, field: Field) -> (f64, f64) {
        match field {
            Field::Frequency => (
                f64::from(self.caps.freq_range.0),
                f64::from(self.caps.freq_range.1),
            ),
            Field::Gain => self.caps.band_gain_range,
            Field::Q => self.caps.q_range,
            Field::Preamp => (
                f64::from(self.caps.global_gain_range.0),
                f64::from(self.caps.global_gain_range.1),
            ),
        }
    }

    pub fn clamp(&self, field: Field, value: f64) -> f64 {
        let (min, max) = self.range(field);
        value.clamp(min, max)
    }
}

/// An EQ together with the name it goes by and the version it is compared to.
#[derive(Clone, Debug, PartialEq)]
struct Snapshot {
    peq: PEQData,
    clean: PEQData,
    name: String,
}

pub struct Document {
    now: Snapshot,
    active_band: usize,
    target: Target,
    history: History<Snapshot>,
    /// Counts changes to the EQ, so slow work can tell whether it is stale.
    revision: u64,
    /// Keep the preamp just low enough that no boost can clip.
    pub auto_preamp: bool,
}

impl Default for Document {
    fn default() -> Self {
        let peq = default_peq();
        Self {
            now: Snapshot {
                clean: peq.clone(),
                peq,
                name: DEFAULT_PROFILE_NAME.to_string(),
            },
            active_band: 0,
            target: Target::default(),
            history: History::new(MAX_HISTORY),
            revision: 0,
            auto_preamp: true,
        }
    }
}

impl Document {
    pub fn peq(&self) -> &PEQData {
        &self.now.peq
    }

    pub fn name(&self) -> &str {
        &self.now.name
    }

    pub fn target(&self) -> &Target {
        &self.target
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn is_dirty(&self) -> bool {
        self.now.peq != self.now.clean
    }

    pub fn active_band(&self) -> usize {
        self.active_band
    }

    pub fn active_filter(&self) -> &Filter {
        &self.now.peq.filters[self.active_band]
    }

    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    /// Remembers the current state as one undo step. Call it once at the start
    /// of a gesture, however many changes the gesture then makes.
    pub fn checkpoint(&mut self) {
        self.history.push(self.now.clone());
    }

    pub fn undo(&mut self) -> bool {
        let Some(previous) = self.history.undo(&self.now) else {
            return false;
        };
        self.restore(previous);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.history.redo(&self.now) else {
            return false;
        };
        self.restore(next);
        true
    }

    fn restore(&mut self, snapshot: Snapshot) {
        self.now = snapshot;
        self.now.clean = self.target.fit(&self.now.clean);
        self.revision += 1;
        if !self
            .now
            .peq
            .filters
            .get(self.active_band)
            .is_some_and(|f| f.enabled)
        {
            self.active_band = self.first_enabled_band();
        }
    }

    fn first_enabled_band(&self) -> usize {
        let filters = &self.now.peq.filters;
        filters
            .iter()
            .position(|filter| filter.enabled)
            .unwrap_or(0)
    }

    /// Replaces the EQ with a stored one, as one undo step.
    pub fn load(&mut self, name: impl Into<String>, peq: &PEQData) {
        self.load_unsaved(name, peq);
        self.now.clean = self.now.peq.clone();
    }

    /// Replaces the EQ with a new one that is not stored anywhere yet.
    pub fn load_unsaved(&mut self, name: impl Into<String>, peq: &PEQData) {
        self.checkpoint();
        self.now.peq = self.target.fit(peq);
        self.now.name = name.into();
        self.active_band = self.first_enabled_band();
        self.revision += 1;
    }

    /// The EQ is now stored under this name.
    pub fn mark_saved(&mut self, name: impl Into<String>) {
        self.now.name = name.into();
        self.now.clean = self.now.peq.clone();
    }

    /// Same EQ, different name.
    pub fn rename(&mut self, name: impl Into<String>) {
        self.now.name = name.into();
    }

    /// Takes over what the DAC reports after a write, which can differ from
    /// what was sent by its rounding.
    pub fn adopt(&mut self, peq: &PEQData) -> bool {
        let peq = self.target.fit(peq);
        if peq == self.now.peq {
            return false;
        }
        self.checkpoint();
        self.now.peq = peq;
        self.active_band = self.first_enabled_band();
        self.revision += 1;
        true
    }

    /// Fits the EQ to another DAC. Returns whether that changed it.
    pub fn retarget(&mut self, target: Target) -> bool {
        self.target = target;
        let fitted = self.target.fit(&self.now.peq);
        let changed = fitted != self.now.peq;
        if changed {
            self.checkpoint();
            self.now.peq = fitted;
            self.revision += 1;
        }
        self.now.clean = self.target.fit(&self.now.clean);
        self.active_band = self.active_band.min(self.now.peq.filters.len() - 1);
        changed
    }

    pub fn select_band(&mut self, index: usize) -> bool {
        let enabled = self.now.peq.filters.get(index).is_some_and(|f| f.enabled);
        if !enabled || index == self.active_band {
            return false;
        }
        self.active_band = index;
        true
    }

    pub fn value(&self, field: Field) -> f64 {
        let filter = self.active_filter();
        match field {
            Field::Frequency => f64::from(filter.freq),
            Field::Gain => filter.gain,
            Field::Q => filter.q,
            Field::Preamp => self.now.peq.global_gain,
        }
    }

    /// Sets a value of the active band, or the preamp, within the DAC's
    /// limits. Returns whether anything changed.
    pub fn set(&mut self, field: Field, value: f64) -> bool {
        let value = match field {
            Field::Frequency => f64::from(clamp_freq(value as f32)),
            _ => self.target.clamp(field, value),
        };
        if (self.value(field) - value).abs() < field.epsilon() {
            return false;
        }
        let filter = &mut self.now.peq.filters[self.active_band];
        match field {
            Field::Frequency => filter.freq = value as u16,
            Field::Gain => filter.gain = value,
            Field::Q => filter.q = value,
            Field::Preamp => self.now.peq.global_gain = value,
        }
        self.edited(field != Field::Preamp);
        true
    }

    /// Where one press of a stepper button leads.
    pub fn stepped(&self, field: Field, direction: i8, snap: bool) -> f64 {
        let current = self.value(field);
        let step = match field {
            Field::Frequency => {
                return f64::from(next_frequency(self.active_filter().freq, direction, snap));
            }
            Field::Gain => 0.1,
            Field::Q | Field::Preamp => 0.05,
        };
        round2(
            self.target
                .clamp(field, current + f64::from(direction) * step),
        )
    }

    pub fn set_filter_type(&mut self, kind: FilterType) -> bool {
        if self.active_filter().filter_type == kind {
            return false;
        }
        self.checkpoint();
        self.now.peq.filters[self.active_band].filter_type = kind;
        self.edited(true);
        true
    }

    pub fn add_band(&mut self) -> bool {
        let filters = &mut self.now.peq.filters;
        let Some(index) = filters.iter().position(|filter| !filter.enabled) else {
            return false;
        };
        self.checkpoint();
        let filters = &mut self.now.peq.filters;
        let count = filters.len();
        let filter = &mut filters[index];
        filter.enabled = true;
        if filter.gain == 0.0 {
            filter.freq = default_band_freq(index, count);
        }
        self.active_band = index;
        self.edited(true);
        true
    }

    pub fn remove_active_band(&mut self) -> bool {
        if !self.active_filter().enabled {
            return false;
        }
        self.checkpoint();
        self.now.peq.filters[self.active_band].enabled = false;
        self.active_band = self.first_enabled_band();
        self.edited(true);
        true
    }

    fn edited(&mut self, band: bool) {
        self.revision += 1;
        if band && self.auto_preamp {
            self.now.peq.global_gain = self.clip_free_preamp();
        }
    }

    /// Turns auto preamp on or off. Turning it on applies it right away.
    pub fn set_auto_preamp(&mut self, auto: bool) -> bool {
        self.auto_preamp = auto;
        if !auto {
            return false;
        }
        let preamp = self.clip_free_preamp();
        if preamp == self.now.peq.global_gain {
            return false;
        }
        self.checkpoint();
        self.now.peq.global_gain = preamp;
        self.revision += 1;
        true
    }

    /// The highest preamp at which the loudest boost stays at 0 dB, on the
    /// DAC's grid. Keeps the current one if the response cannot be computed.
    fn clip_free_preamp(&self) -> f64 {
        let mut probe = self.now.peq.clone();
        probe.global_gain = 0.0;
        // Headroom needs the absolute response. The shape view is normalized
        // at 1 kHz, which would hide a boost centered there.
        let absolute = true;
        let rate = self.target.caps.dsp_sample_rate;
        let Ok(curve) = compute_response_curve(&probe, absolute, rate, self.target.model) else {
            return self.now.peq.global_gain;
        };
        let peak = curve.iter().map(|point| point.1).reduce(f32::max);
        let Some(peak) = peak.filter(|peak| peak.is_finite()) else {
            return self.now.peq.global_gain;
        };
        probe.global_gain = -f64::from(peak);
        // Adding zero turns -0 into 0.
        self.target.fit(&probe).global_gain + 0.0
    }
}

pub fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use glacier_core::SUPPORTED_DEVICES;

    fn target(name: &str) -> Target {
        let profile = SUPPORTED_DEVICES.iter().find(|p| p.name == name).unwrap();
        Target::from(profile)
    }

    fn with_one_band() -> Document {
        let mut doc = Document::default();
        doc.add_band();
        doc.mark_saved("One band");
        doc
    }

    #[test]
    fn a_gesture_is_one_undo_step() {
        let mut doc = with_one_band();
        let before = doc.peq().clone();
        doc.checkpoint();
        for gain in [1.0, 2.0, 3.0] {
            assert!(doc.set(Field::Gain, gain));
        }
        assert!(!doc.set(Field::Gain, 3.0));
        assert!(doc.is_dirty());
        assert!(doc.undo());
        assert_eq!(*doc.peq(), before);
        assert!(!doc.is_dirty());
        assert!(doc.redo());
        assert_eq!(doc.value(Field::Gain), 3.0);
    }

    #[test]
    fn undoing_a_load_brings_back_the_name() {
        let mut doc = Document::default();
        doc.set(Field::Gain, 2.0);
        doc.load("Bass", &default_peq());
        assert_eq!((doc.name(), doc.is_dirty()), ("Bass", false));
        doc.undo();
        assert_eq!((doc.name(), doc.is_dirty()), (DEFAULT_PROFILE_NAME, true));
    }

    #[test]
    fn auto_preamp_follows_the_loudest_boost() {
        let mut doc = with_one_band();
        doc.set(Field::Gain, 6.0);
        assert!(
            (doc.peq().global_gain + 6.0).abs() < 0.2,
            "{}",
            doc.peq().global_gain
        );
        doc.set_auto_preamp(false);
        let manual = doc.peq().global_gain;
        doc.set(Field::Gain, 1.0);
        assert_eq!(doc.peq().global_gain, manual);
        assert!(doc.set_auto_preamp(true));
        assert!(doc.peq().global_gain > manual);
    }

    #[test]
    fn values_stay_within_the_dac() {
        let mut doc = with_one_band();
        doc.retarget(target("FiiO JA11"));
        let (min, max) = doc.target().range(Field::Gain);
        doc.set(Field::Gain, 99.0);
        assert_eq!(doc.value(Field::Gain), max);
        doc.set(Field::Gain, -99.0);
        assert_eq!(doc.value(Field::Gain), min);
    }

    #[test]
    fn bands_survive_a_visit_to_a_smaller_dac() {
        let mut doc = Document::default();
        let count = doc.peq().filters.len();
        doc.retarget(target("FiiO JA11"));
        assert!(doc.target().caps.num_bands < count);
        assert_eq!(doc.peq().filters.len(), count);
        doc.retarget(Target::default());
        assert_eq!(doc.peq().filters.len(), count);
    }

    #[test]
    fn removing_and_adding_bands_moves_the_selection() {
        let mut doc = Document::default();
        assert!(!doc.remove_active_band());
        assert!(doc.add_band() && doc.add_band());
        assert_eq!(doc.active_band(), 1);
        assert!(doc.remove_active_band());
        assert_eq!(doc.active_band(), 0);
        assert!(!doc.select_band(5));
    }

    #[test]
    fn revision_changes_only_with_the_eq() {
        let mut doc = with_one_band();
        let revision = doc.revision();
        doc.checkpoint();
        doc.rename("Other");
        doc.mark_saved("Other");
        assert_eq!(doc.revision(), revision);
        doc.set(Field::Q, 2.0);
        assert_ne!(doc.revision(), revision);
    }
}
