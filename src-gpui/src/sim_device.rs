// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only
#![allow(dead_code)]

//! Development DAC preview/simulation, ported from devDevice.ts.
//! Available only in debug builds, matching import.meta.env.DEV.

use std::collections::BTreeMap;

use glacier_core::device::capabilities::DeviceCapabilities;
use glacier_core::device::profile::SupportedDeviceInfo;
use glacier_core::device::{Controls, DacSpec, DeviceProfile};
use glacier_core::eq::iir_math::EqResponseModel;
use glacier_core::{Filter, FilterType, PEQData};

pub const DEV_DUMMY_DEVICE_PATH: &str = "glacier-dev://dummy-dac";

#[derive(Clone, Debug)]
pub struct UtilityState {
    pub supported: bool,
    pub filter_mode: String,
    pub amp_mode_class_ab: bool,
    pub high_gain_mode: bool,
    pub mic_volume_db: i32,
    pub channel_balance: i32,
}

#[derive(Clone, Debug)]
pub struct Ja11State {
    pub microphone: i32,
    pub uac: i32,
    pub volume: i32,
}

#[derive(Clone, Debug)]
pub struct CayinState {
    pub eq_mode: i32,
    pub volume: i32,
    pub work_mode: i32,
    pub output_mode: i32,
    pub gain: i32,
    pub balance: i32,
    pub filter: i32,
    pub brightness: i32,
    pub auto_off: i32,
    pub theme: i32,
    pub uac: i32,
}

impl Default for CayinState {
    fn default() -> Self {
        Self {
            eq_mode: 9,
            volume: 50,
            work_mode: 0,
            output_mode: 0,
            gain: 0,
            balance: 0,
            filter: 0,
            brightness: 5,
            auto_off: 2,
            theme: 0,
            uac: 1,
        }
    }
}

#[derive(Clone, Debug)]
pub struct MelodyState {
    pub preset: u8,
    pub names: BTreeMap<u8, String>,
    pub banks: BTreeMap<u8, PEQData>,
}

#[derive(Clone, Debug)]
pub struct DawnState {
    pub filter: i32,
    pub high_gain: bool,
    pub led: i32,
    pub volume_step: i32,
    pub volume_raw: i32,
}

#[derive(Clone, Debug)]
pub struct SimDevice {
    pub path: String,
    pub vendor_id: u16,
    pub product_id: u16,
    pub manufacturer: String,
    pub product_string: String,
    pub profile_name: String,
    pub hardware_eq: bool,
    pub controls: Option<Controls>,
    pub spec: Option<DacSpec>,
    pub user_eq_slots: Vec<u8>,
    pub is_dummy: bool,
    pub capabilities: DeviceCapabilities,
    pub response_model: EqResponseModel,
    pub peq: PEQData,
    pub saved_peq: PEQData,
    pub utility: UtilityState,
    pub ja11: Ja11State,
    pub cayin: CayinState,
    pub melody: MelodyState,
    pub dawn: DawnState,
}

const DUMMY_GAINS: [f64; 10] = [2.5, 1.5, -1.5, -3.5, -2.0, 0.5, 3.0, 2.0, -1.0, -4.0];
const DUMMY_Q: [f64; 10] = [0.7, 0.9, 1.1, 1.4, 1.0, 1.2, 1.5, 1.1, 0.9, 0.7];
const DEFAULT_FREQS_10: [u16; 10] = [31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];

fn dummy_capabilities() -> DeviceCapabilities {
    DeviceCapabilities {
        num_bands: 10,
        global_gain_range: (-16, 16),
        band_gain_range: (-16.0, 16.0),
        freq_range: (20, 20000),
        q_range: (0.1, 10.0),
        supported_filter_types: FilterType::ALL,
        supports_per_band_enable: false,
        supports_ram_apply: false,
        dsp_sample_rate: 96000.0,
        gain_tolerance: 0.15,
        freq_tolerance: 1,
        q_tolerance: 0.05,
        integer_preamp: true,
    }
}

pub fn default_peq(capabilities: &DeviceCapabilities) -> PEQData {
    let mut filters = Vec::with_capacity(capabilities.num_bands);
    for index in 0..capabilities.num_bands {
        let freq = if capabilities.num_bands == 10 {
            DEFAULT_FREQS_10[index]
        } else {
            let ratio = 16000.0_f64 / 31.0_f64;
            let exponent = index as f64 / capabilities.num_bands.saturating_sub(1).max(1) as f64;
            (31.0 * ratio.powf(exponent)).round() as u16
        };
        filters.push(Filter {
            index: index as u8,
            enabled: index < 8,
            filter_type: if index == 0 {
                FilterType::LowShelf
            } else if index + 1 == capabilities.num_bands {
                FilterType::HighShelf
            } else {
                FilterType::Peak
            },
            freq,
            gain: DUMMY_GAINS[index % DUMMY_GAINS.len()],
            q: DUMMY_Q[index % DUMMY_Q.len()],
        });
    }
    let mut peq = PEQData {
        global_gain: -4.0,
        filters,
    };
    peq = normalize_to_caps(peq, capabilities);
    peq
}

#[allow(clippy::needless_range_loop)]
pub fn normalize_to_caps(mut peq: PEQData, caps: &DeviceCapabilities) -> PEQData {
    let size = peq
        .filters
        .len()
        .max(caps.num_bands)
        .min(glacier_core::autoeq::MAX_FILTERS);
    let mut filters = Vec::with_capacity(size);
    for index in 0..size {
        let mut filter = peq.filters.get(index).cloned().unwrap_or(Filter {
            index: index as u8,
            enabled: false,
            filter_type: FilterType::Peak,
            freq: if index < 10 {
                DEFAULT_FREQS_10[index]
            } else {
                1000
            },
            gain: 0.0,
            q: 1.0,
        });
        filter.index = index as u8;
        if !caps.supported_filter_types.contains(&filter.filter_type) {
            filter.filter_type = caps
                .supported_filter_types
                .first()
                .copied()
                .unwrap_or(FilterType::Peak);
        }
        filter.freq = (filter.freq as f64)
            .clamp(caps.freq_range.0 as f64, caps.freq_range.1 as f64)
            .round() as u16;
        filter.gain = filter
            .gain
            .clamp(caps.band_gain_range.0, caps.band_gain_range.1);
        filter.q = filter.q.clamp(caps.q_range.0, caps.q_range.1);
        filters.push(filter);
    }
    peq.filters = filters;
    peq.global_gain = peq.global_gain.clamp(
        caps.global_gain_range.0 as f64,
        caps.global_gain_range.1 as f64,
    );
    if caps.integer_preamp {
        peq.global_gain = peq.global_gain.round();
    }
    peq
}

fn initial_state(device: &SimDevice) -> (PEQData, UtilityState, Ja11State, MelodyState, DawnState) {
    let peq = default_peq(&device.capabilities);
    let utility = UtilityState {
        supported: device.controls == Some(Controls::Walkplay),
        filter_mode: "FAST-LL".to_string(),
        amp_mode_class_ab: false,
        high_gain_mode: false,
        mic_volume_db: 0,
        channel_balance: 0,
    };
    let ja11 = Ja11State {
        microphone: 1,
        uac: 1,
        volume: 30,
    };
    let mut names = BTreeMap::new();
    names.insert(160, "USER1".to_string());
    names.insert(161, "USER2".to_string());
    names.insert(162, "USER3".to_string());
    let mut banks = BTreeMap::new();
    for slot in &device.user_eq_slots {
        banks.insert(*slot, peq.clone());
    }
    let melody = MelodyState {
        preset: device.user_eq_slots.first().copied().unwrap_or(160),
        names,
        banks,
    };
    let dawn = DawnState {
        filter: 2,
        high_gain: false,
        led: 0,
        volume_step: 45,
        volume_raw: 30,
    };
    (peq, utility, ja11, melody, dawn)
}

impl SimDevice {
    pub fn dummy() -> Self {
        let mut device = Self {
            path: DEV_DUMMY_DEVICE_PATH.to_string(),
            vendor_id: 0x3302,
            product_id: 0x43e6,
            manufacturer: "Glacier".to_string(),
            product_string: "Dev Dummy DAC".to_string(),
            profile_name: "Glacier Dummy DAC".to_string(),
            hardware_eq: true,
            controls: Some(Controls::Walkplay),
            spec: None,
            user_eq_slots: Vec::new(),
            is_dummy: true,
            capabilities: dummy_capabilities(),
            response_model: EqResponseModel::CanonicalQ,
            peq: PEQData::default(),
            saved_peq: PEQData::default(),
            utility: UtilityState {
                supported: false,
                filter_mode: String::new(),
                amp_mode_class_ab: false,
                high_gain_mode: false,
                mic_volume_db: 0,
                channel_balance: 0,
            },
            ja11: Ja11State {
                microphone: 0,
                uac: 0,
                volume: 0,
            },
            cayin: CayinState::default(),
            melody: MelodyState {
                preset: 160,
                names: BTreeMap::new(),
                banks: BTreeMap::new(),
            },
            dawn: DawnState {
                filter: 0,
                high_gain: false,
                led: 0,
                volume_step: 0,
                volume_raw: 0,
            },
        };
        let (peq, utility, ja11, melody, dawn) = initial_state(&device);
        device.peq = peq.clone();
        device.saved_peq = peq;
        device.utility = utility;
        device.ja11 = ja11;
        device.melody = melody;
        device.dawn = dawn;
        device
    }

    pub fn from_profile(profile: &DeviceProfile) -> Self {
        let info = SupportedDeviceInfo::from(profile);
        let encoded: String = profile
            .name
            .bytes()
            .map(|byte| {
                if byte.is_ascii_alphanumeric()
                    || matches!(
                        byte,
                        b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
                    )
                {
                    (byte as char).to_string()
                } else {
                    format!("%{byte:02X}")
                }
            })
            .collect();
        let pid = profile
            .product_id
            .map(|value| format!("{value:x}"))
            .unwrap_or_else(|| "*".to_string());
        let path = format!(
            "{DEV_DUMMY_DEVICE_PATH}/{encoded}/{:x}:{pid}",
            profile.vendor_id
        );
        let mut device = Self {
            path,
            vendor_id: profile.vendor_id,
            product_id: profile.product_id.unwrap_or(0),
            manufacturer: "Glacier preview".to_string(),
            product_string: profile.name.to_string(),
            profile_name: profile.name.to_string(),
            hardware_eq: info.hardware_eq,
            controls: profile.controls,
            spec: profile.spec,
            user_eq_slots: info.user_eq_slots,
            is_dummy: false,
            capabilities: profile.caps.clone(),
            response_model: profile
                .protocol
                .eq
                .map(|eq| eq.response_model())
                .unwrap_or_default(),
            peq: PEQData::default(),
            saved_peq: PEQData::default(),
            utility: UtilityState {
                supported: false,
                filter_mode: String::new(),
                amp_mode_class_ab: false,
                high_gain_mode: false,
                mic_volume_db: 0,
                channel_balance: 0,
            },
            ja11: Ja11State {
                microphone: 0,
                uac: 0,
                volume: 0,
            },
            cayin: CayinState::default(),
            melody: MelodyState {
                preset: 160,
                names: BTreeMap::new(),
                banks: BTreeMap::new(),
            },
            dawn: DawnState {
                filter: 0,
                high_gain: false,
                led: 0,
                volume_step: 0,
                volume_raw: 0,
            },
        };
        let (peq, utility, ja11, melody, dawn) = initial_state(&device);
        device.peq = peq.clone();
        device.saved_peq = peq;
        device.utility = utility;
        device.ja11 = ja11;
        device.melody = melody;
        device.dawn = dawn;
        device
    }

    pub fn catalog_previews() -> Vec<Self> {
        let mut keys: Vec<(String, String)> = Vec::new();
        let mut models: Vec<&DeviceProfile> = Vec::new();
        for profile in glacier_core::SUPPORTED_DEVICES {
            let key = (profile.name.to_string(), profile.protocol.id.to_string());
            if !keys.contains(&key) {
                keys.push(key);
                models.push(profile);
            }
        }
        models.sort_by_key(|profile| profile.name.to_lowercase());
        models.into_iter().map(Self::from_profile).collect()
    }

    pub fn is_dev_dummy_path(path: &str) -> bool {
        path == DEV_DUMMY_DEVICE_PATH || path.starts_with(&format!("{DEV_DUMMY_DEVICE_PATH}/"))
    }

    pub fn reconnect(&mut self) {
        self.peq = self.saved_peq.clone();
        self.ja11 = Ja11State {
            microphone: 1,
            uac: 1,
            volume: 30,
        };
        if let Some(slot) = self.user_eq_slots.first().copied() {
            self.melody.preset = slot;
            self.peq = self
                .melody
                .banks
                .get(&slot)
                .cloned()
                .unwrap_or(self.saved_peq.clone());
        }
    }

    pub fn read_eq(&self) -> PEQData {
        self.peq.clone()
    }

    pub fn write_eq(
        &mut self,
        peq: &PEQData,
        save: bool,
        destination_slot: Option<u8>,
    ) -> Result<PEQData, String> {
        let mut incoming = peq.clone();
        incoming.filters.truncate(self.capabilities.num_bands);
        let normalized = normalize_to_caps(incoming, &self.capabilities);
        let slot = if save && !self.user_eq_slots.is_empty() {
            let requested = match destination_slot {
                Some(slot) => {
                    if !self.user_eq_slots.contains(&slot) {
                        return Err("Invalid user EQ bank for this preview".to_string());
                    }
                    slot
                }
                None => {
                    if self.user_eq_slots.contains(&self.melody.preset) {
                        self.melody.preset
                    } else {
                        self.user_eq_slots[0]
                    }
                }
            };
            Some(requested)
        } else {
            None
        };
        self.peq = normalized.clone();
        if save {
            self.saved_peq = normalized.clone();
            if let Some(slot) = slot {
                self.melody.preset = slot;
                self.melody.banks.insert(slot, normalized.clone());
            }
        }
        Ok(normalized)
    }

    /// Volatile preview update; leaves the stored EQ and banks untouched.
    pub fn live_apply(&mut self, peq: &PEQData) -> PEQData {
        let mut incoming = peq.clone();
        incoming.filters.truncate(self.capabilities.num_bands);
        let normalized = normalize_to_caps(incoming, &self.capabilities);
        self.peq = normalized.clone();
        normalized
    }

    pub fn set_filter_mode(&mut self, mode: &str) -> Result<(), String> {
        if !self.utility.supported {
            return Err("walkplay controls required".into());
        }
        if !["FAST-LL", "FAST-PC", "Slow-LL", "Slow-PC", "NON-OS"].contains(&mode) {
            return Err("unknown reconstruction filter".into());
        }
        self.utility.filter_mode = mode.to_string();
        Ok(())
    }

    pub fn set_amp_mode(&mut self, class_ab: bool) -> Result<(), String> {
        if !self.utility.supported {
            return Err("walkplay controls required".into());
        }
        self.utility.amp_mode_class_ab = class_ab;
        Ok(())
    }

    pub fn set_output_gain(&mut self, high_gain: bool) -> Result<(), String> {
        if !self.utility.supported {
            return Err("walkplay controls required".into());
        }
        self.utility.high_gain_mode = high_gain;
        Ok(())
    }

    pub fn set_mic_volume(&mut self, volume_db: i32) -> Result<(), String> {
        if !self.utility.supported {
            return Err("walkplay controls required".into());
        }
        self.utility.mic_volume_db = volume_db.clamp(-15, 15);
        Ok(())
    }

    pub fn set_channel_balance(&mut self, balance: i32) -> Result<(), String> {
        if !self.utility.supported {
            return Err("walkplay controls required".into());
        }
        self.utility.channel_balance = balance.clamp(-15, 15);
        Ok(())
    }

    pub fn set_ja11(&mut self, control: &str, value: Option<i32>) -> Result<i32, String> {
        if self.controls != Some(Controls::Ja11) {
            return Err("ja11 required".into());
        }
        let target = match control {
            "microphone" => &mut self.ja11.microphone,
            "uac" => &mut self.ja11.uac,
            "volume" => &mut self.ja11.volume,
            _ => return Err("unknown ja11 control".into()),
        };
        if let Some(value) = value {
            *target = value.clamp(0, if control == "volume" { 60 } else { 1 });
        }
        Ok(*target)
    }

    pub fn cayin_control(
        &mut self,
        control: &str,
        value: Option<i32>,
    ) -> Result<Option<i32>, String> {
        if self.controls != Some(Controls::Cayin) {
            return Err("cayin required".into());
        }
        let ranges: [(&str, i32, i32); 11] = [
            ("eq_mode", 0, 9),
            ("volume", 0, 100),
            ("work_mode", 0, 1),
            ("output_mode", 0, 1),
            ("gain", 0, 1),
            ("balance", -10, 10),
            ("filter", 0, 7),
            ("brightness", 1, 9),
            ("auto_off", 0, 6),
            ("theme", 0, 2),
            ("uac", 0, 1),
        ];
        let (_, min, max) = *ranges
            .iter()
            .find(|(name, _, _)| *name == control)
            .ok_or_else(|| "unknown cayin control".to_string())?;
        let read = |state: &CayinState| match control {
            "eq_mode" => state.eq_mode,
            "volume" => state.volume,
            "work_mode" => state.work_mode,
            "output_mode" => state.output_mode,
            "gain" => state.gain,
            "balance" => state.balance,
            "filter" => state.filter,
            "brightness" => state.brightness,
            "auto_off" => state.auto_off,
            "theme" => state.theme,
            _ => state.uac,
        };
        if value.is_none() {
            if control == "work_mode" {
                return Err("work_mode cannot be read back".into());
            }
            return Ok(Some(read(&self.cayin)));
        }
        let value = value.unwrap().clamp(min, max);
        if control == "theme" && value == 1 {
            return Err("invalid theme".into());
        }
        match control {
            "eq_mode" => self.cayin.eq_mode = value,
            "volume" => self.cayin.volume = value,
            "work_mode" => self.cayin.work_mode = value,
            "output_mode" => self.cayin.output_mode = value,
            "gain" => self.cayin.gain = value,
            "balance" => self.cayin.balance = value,
            "filter" => self.cayin.filter = value,
            "brightness" => self.cayin.brightness = value,
            "auto_off" => self.cayin.auto_off = value,
            "theme" => self.cayin.theme = value,
            "uac" => self.cayin.uac = value,
            _ => {}
        }
        if control == "work_mode" || control == "uac" {
            Ok(None)
        } else {
            Ok(Some(value))
        }
    }

    pub fn melody_preset(&mut self, preset: Option<i32>) -> Result<i32, String> {
        if self.controls != Some(Controls::Melody) {
            return Err("melody required".into());
        }
        if let Some(preset) = preset {
            let preset = preset.clamp(0, 240);
            if ![0u8, 1, 2, 3, 4, 5, 6, 160, 161, 162, 240].contains(&(preset as u8)) {
                return Err("invalid melody preset".into());
            }
            self.melody
                .banks
                .insert(self.melody.preset, self.peq.clone());
            self.melody.preset = preset as u8;
            self.peq = self
                .melody
                .banks
                .get(&(preset as u8))
                .cloned()
                .unwrap_or_else(|| default_peq(&self.capabilities));
        }
        Ok(i32::from(self.melody.preset))
    }

    pub fn set_user_eq_bank(&mut self, slot: u8) -> Result<u8, String> {
        if self.controls == Some(Controls::Melody) || !self.user_eq_slots.contains(&slot) {
            return Err("invalid user EQ bank".into());
        }
        self.melody.preset = slot;
        if let Some(peq) = self.melody.banks.get(&slot) {
            self.peq = peq.clone();
        }
        Ok(slot)
    }

    pub fn melody_name(&mut self, slot: u8, name: Option<String>) -> Result<String, String> {
        if self.controls != Some(Controls::Melody) {
            return Err("melody required".into());
        }
        if !(160..=162).contains(&slot) {
            return Err("invalid melody slot".into());
        }
        if let Some(name) = name {
            let trimmed = name.trim();
            if trimmed.is_empty()
                || trimmed.len() > 8
                || !trimmed.chars().all(|c| c.is_ascii_alphanumeric())
            {
                return Err("invalid melody name".into());
            }
            self.melody.names.insert(slot, trimmed.to_ascii_uppercase());
        }
        Ok(self
            .melody
            .names
            .get(&slot)
            .cloned()
            .unwrap_or_else(|| format!("USER{}", slot - 159)))
    }

    const DAWN_VOLUME_CODES: [i32; 61] = [
        255, 200, 180, 170, 160, 150, 140, 130, 122, 116, 110, 106, 102, 98, 94, 90, 88, 86, 84,
        82, 80, 78, 76, 74, 72, 70, 68, 66, 64, 62, 60, 58, 56, 54, 52, 50, 48, 46, 44, 42, 40, 38,
        36, 34, 32, 30, 28, 26, 24, 22, 20, 18, 16, 14, 12, 10, 8, 6, 4, 2, 0,
    ];

    pub fn dawn_state(&self) -> Result<DawnState, String> {
        if self.controls != Some(Controls::DawnPro) {
            return Err("dawn preview required".into());
        }
        Ok(self.dawn.clone())
    }

    pub fn set_dawn_control(&mut self, control: &str, value: i32) -> Result<DawnState, String> {
        if self.controls != Some(Controls::DawnPro) {
            return Err("dawn preview required".into());
        }
        match control {
            "filter" => self.dawn.filter = value.clamp(0, 4),
            "gain" => self.dawn.high_gain = value.clamp(0, 1) == 1,
            "led" => self.dawn.led = value.clamp(0, 2),
            "volume" => {
                let step = value.clamp(0, 60);
                self.dawn.volume_step = step;
                self.dawn.volume_raw = Self::DAWN_VOLUME_CODES[step as usize];
            }
            _ => return Err("unknown dawn control".into()),
        }
        Ok(self.dawn.clone())
    }

    pub fn reset_eq(&mut self) -> Result<(), String> {
        self.reset_eq_with_slots(None, None)
    }

    pub fn reset_eq_with_slots(
        &mut self,
        melody_slot: Option<u8>,
        fiio_slot: Option<u8>,
    ) -> Result<(), String> {
        let destination_slot = if self.controls == Some(Controls::Melody) {
            let slot = melody_slot.unwrap_or(self.melody.preset);
            self.melody_preset(Some(i32::from(slot)))?;
            if self.user_eq_slots.contains(&slot) {
                Some(slot)
            } else {
                self.user_eq_slots.first().copied()
            }
        } else if let Some(slot) = fiio_slot {
            if !self.user_eq_slots.contains(&slot) {
                return Err("Invalid user EQ bank for this preview".to_string());
            }
            self.melody.preset = slot;
            let bank = self
                .melody
                .banks
                .get(&slot)
                .cloned()
                .unwrap_or_else(|| default_peq(&self.capabilities));
            self.peq = bank;
            Some(slot)
        } else {
            None
        };
        let mut peq = self.read_eq();
        peq.global_gain = 0.0;
        for filter in &mut peq.filters {
            filter.gain = 0.0;
        }
        self.write_eq(&peq, true, destination_slot)?;
        Ok(())
    }

    pub fn cayin_reset(&mut self, factory: bool) -> Result<(), String> {
        if self.controls != Some(Controls::Cayin) {
            return Err("cayin preview required".into());
        }
        if factory {
            self.reset_eq()?;
        }
        self.reset_controls();
        Ok(())
    }

    pub fn reset_controls(&mut self) {
        if self.controls == Some(Controls::Cayin) {
            self.cayin.filter = 0;
            self.cayin.work_mode = 0;
            self.cayin.gain = 0;
            self.cayin.balance = 0;
        } else {
            let (_, utility, ja11, melody, dawn) = initial_state(self);
            self.utility = utility;
            self.dawn = dawn;
            self.ja11 = ja11;
            self.melody = melody;
        }
    }

    pub fn factory_reset(&mut self) -> Result<(), String> {
        self.reset_eq_with_slots(None, None)?;
        self.reset_controls();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dummy_preview_matches_reference_defaults() {
        let device = SimDevice::dummy();
        assert_eq!(device.path, DEV_DUMMY_DEVICE_PATH);
        assert_eq!(device.capabilities.num_bands, 10);
        assert_eq!(device.capabilities.band_gain_range, (-16.0, 16.0));
        assert_eq!(device.capabilities.q_range, (0.1, 10.0));
        assert!(device.peq.global_gain == -4.0);
        assert_eq!(device.peq.filters.iter().filter(|f| f.enabled).count(), 8);
        assert_eq!(device.peq.filters[0].filter_type, FilterType::LowShelf);
        assert_eq!(device.peq.filters[9].filter_type, FilterType::HighShelf);
        assert!(device.utility.supported);
        assert_eq!(device.utility.filter_mode, "FAST-LL");
        assert_eq!(device.melody.preset, 160);
        assert_eq!(device.dawn.volume_step, 45);
        assert_eq!(device.dawn.volume_raw, 30);
    }

    #[test]
    fn dummy_writes_normalize_and_reset() {
        let mut device = SimDevice::dummy();
        let mut peq = device.read_eq();
        peq.filters[0].gain = 30.0;
        peq.filters[0].q = 40.0;
        peq.global_gain = 30.0;
        let written = device.write_eq(&peq, true, None).unwrap();
        assert_eq!(written.filters[0].gain, 16.0);
        assert_eq!(written.filters[0].q, 10.0);
        assert_eq!(written.global_gain, 16.0);
        assert_eq!(device.saved_peq, written);
        device.reset_eq().unwrap();
        assert_eq!(device.read_eq().global_gain, 0.0);
        assert!(device.read_eq().filters.iter().all(|f| f.gain == 0.0));
    }

    #[test]
    fn dummy_utility_and_reconnect_behavior() {
        let mut device = SimDevice::dummy();
        device.set_filter_mode("NON-OS").unwrap();
        device.set_amp_mode(true).unwrap();
        device.set_output_gain(true).unwrap();
        device.set_channel_balance(-4).unwrap();
        device.set_mic_volume(5).unwrap();
        assert_eq!(device.utility.filter_mode, "NON-OS");
        assert!(device.utility.amp_mode_class_ab);
        assert!(device.utility.high_gain_mode);
        assert_eq!(device.utility.channel_balance, -4);
        assert_eq!(device.utility.mic_volume_db, 5);
        device.reset_controls();
        assert_eq!(device.utility.filter_mode, "FAST-LL");
        assert!(!device.utility.amp_mode_class_ab);
        assert_eq!(device.utility.channel_balance, 0);
    }

    #[test]
    fn live_apply_is_volatile_until_reconnect() {
        let mut device = SimDevice::dummy();
        let saved = device.saved_peq.clone();
        let mut modified = device.peq.clone();
        modified.global_gain = 3.0;
        modified.filters[0].gain = 4.5;
        let applied = device.live_apply(&modified);
        assert_eq!(device.read_eq(), applied);
        assert_ne!(device.read_eq(), saved);
        assert_eq!(device.saved_peq, saved);
        device.reconnect();
        assert_eq!(device.read_eq(), saved);
    }

    #[test]
    fn melody_banks_names_and_reset_work_on_preview() {
        let mut device = SimDevice::catalog_previews()
            .into_iter()
            .find(|device| device.profile_name == "SNOWSKY Melody")
            .expect("Melody preview");
        assert_eq!(device.user_eq_slots, vec![160, 161, 162]);
        assert_eq!(device.melody_name(160, None).unwrap(), "USER1");
        assert_eq!(
            device.melody_name(161, Some("studio".into())).unwrap(),
            "STUDIO"
        );
        assert!(device.melody_name(161, Some("bad name".into())).is_err());
        let mut modified = device.peq.clone();
        modified.global_gain = 1.0;
        modified.filters[0].gain = 5.0;
        let committed = device.write_eq(&modified, true, Some(161)).unwrap();
        assert_eq!(device.melody.preset, 161);
        device.melody_preset(Some(162)).unwrap();
        assert_eq!(device.melody.preset, 162);
        device.melody_preset(Some(161)).unwrap();
        assert_eq!(device.read_eq(), committed);
        device.reset_eq_with_slots(Some(161), None).unwrap();
        assert!(
            device
                .read_eq()
                .filters
                .iter()
                .all(|filter| filter.gain == 0.0)
        );
        assert_eq!(device.read_eq().global_gain, 0.0);
    }

    #[test]
    fn melody_reset_flattens_target_bank_and_rejects_invalid_slots() {
        let mut device = SimDevice::catalog_previews()
            .into_iter()
            .find(|device| device.profile_name == "SNOWSKY Melody")
            .expect("Melody preview");
        let mut bank161 = device.read_eq();
        bank161.filters[0].freq = 777;
        bank161.filters[0].gain = 5.0;
        device.write_eq(&bank161, true, Some(161)).unwrap();
        device.melody_preset(Some(160)).unwrap();
        device.reset_eq_with_slots(Some(161), None).unwrap();
        let stored = device.melody.banks.get(&161).unwrap();
        assert_eq!(stored.filters[0].freq, 777);
        assert_eq!(stored.filters[0].gain, 0.0);
        let before = device.melody.banks.get(&160).cloned();
        assert!(device.write_eq(&device.read_eq(), true, Some(7)).is_err());
        assert_eq!(device.melody.banks.get(&160), before.as_ref());
    }

    #[test]
    fn preview_paths_are_grouped_and_prefixed() {
        let previews = SimDevice::catalog_previews();
        assert!(!previews.is_empty());
        let mut keys: Vec<_> = previews
            .iter()
            .map(|device| (device.profile_name.clone(), device.path.clone()))
            .collect();
        keys.sort();
        keys.dedup_by(|a, b| a.0 == b.0);
        assert_eq!(keys.len(), previews.len());
        assert!(
            previews
                .iter()
                .all(|device| SimDevice::is_dev_dummy_path(&device.path))
        );
    }
}
