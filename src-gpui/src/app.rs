// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop EQ workspace.
//!
//! Layout, control anatomy and tokens mirror DesktopWorkspace, Header,
//! EqEditorControls, Preamp, Bands, EqGraph and EqCurves. The web/Android
//! implementations remain the reference until the remaining tabs are ported.

mod controls_view;
mod curves_view;
mod device_view;
mod diagnostics_view;
mod draft_view;
mod live_apply;
mod melody_view;
mod profiles_view;
mod simulation_view;
mod trace_modal_view;
mod tuning_view;
mod update_view;

use crate::clock::{Duration, Instant};
use std::borrow::BorrowMut as _;
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::rc::Rc;

use glacier_core::eq::iir_math::EqResponseModel;
use glacier_core::profiles::StoredProfile;
use glacier_core::{Filter, FilterType, PEQData};
use gpui_kit::assets::IconName as AssetIcon;
use gpui_kit::base::{Disableable as _, FocusTrapElement as _, Selectable as _};
use gpui_kit::component::{
    ActiveTheme, Icon, IndexPath, Sizable as _, Size, StyledExt as _,
    button::{Button, ButtonVariants},
    h_flex,
    input::{Input, InputEvent, InputState},
    popover::Popover,
    scroll::ScrollableElement as _,
    select::{Select, SelectEvent, SelectState},
    slider::{Slider, SliderEvent, SliderState},
    switch::Switch,
    v_flex,
};
use gpui_kit::*;

use crate::dac_filter;
use crate::design::{self, TYPE_BODY, TYPE_CAPTION, TYPE_LABEL, TYPE_SMALL, TYPE_TITLE};
use crate::draft;
use crate::eq::{
    BAND_GAIN_MAX, BAND_GAIN_MIN, FREQ_SLIDER_STEPS, MAX_FREQ, MIN_FREQ, PREAMP_MAX, PREAMP_MIN,
    Q_SLIDER_STEPS, clamp_freq, compute_band_responses, compute_response_curve, constrain_freq,
    db_to_norm, default_band_freq, default_peq, filter_type_key, filter_type_options,
    format_freq_short, freq_to_norm, freq_to_slider, keyboard_step_frequency, next_frequency,
    norm_to_db, norm_to_freq, q_to_slider, slider_to_freq,
};
use crate::graph::{self, GraphColors, GraphScene};
use crate::i18n::{LANGUAGES, SYSTEM_LANGUAGE, Translator};
use crate::online_db;
use crate::settings::{self, AppSettings};
use crate::sim_device::{self, SimDevice};
use crate::theme;
use crate::updater;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NumField {
    Frequency = 0,
    Gain = 1,
    Q = 2,
    Preamp = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ActiveTab {
    Eq,
    Tuning,
    Profiles,
    Device,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DeviceSection {
    Overview,
    Controls,
    Maintenance,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SettingsSection {
    General,
    Appearance,
    Diagnostics,
    About,
}

impl SettingsSection {
    const ALL: [Self; 4] = [
        Self::General,
        Self::Appearance,
        Self::Diagnostics,
        Self::About,
    ];

    fn index(self) -> usize {
        match self {
            Self::General => 0,
            Self::Appearance => 1,
            Self::Diagnostics => 2,
            Self::About => 3,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SettingToggle {
    AutoPullOnConnect,
    VerifyAfterWrite,
    LiveApply,
    SnapFrequency,
    FloatingGraphPreview,
    ShowGraph,
    DebugAutoDiscard,
}

impl SettingToggle {
    fn id(self) -> &'static str {
        match self {
            Self::AutoPullOnConnect => "auto-pull",
            Self::VerifyAfterWrite => "verify-write",
            Self::LiveApply => "live-apply",
            Self::SnapFrequency => "snap-iso",
            Self::FloatingGraphPreview => "floating-graph",
            Self::ShowGraph => "show-graph",
            Self::DebugAutoDiscard => "debug-auto-discard",
        }
    }
}

#[derive(Clone)]
struct DragGesture {
    index: usize,
    start_pos: Point<Pixels>,
    ref_pos: Point<Pixels>,
    base_freq: u16,
    base_gain: f64,
    base_q: f64,
    shift: bool,
    dragging: bool,
    current: Filter,
}

const MAX_HISTORY: usize = 50;
const DRAG_THRESHOLD_PX: f32 = 4.0;
const WHEEL_GESTURE_MS: u64 = 250;
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const DEFAULT_PROFILE_NAME: &str = "Default EQ";
const PULLED_PROFILE_NAME: &str = "Pulled from device";

#[derive(Clone)]
enum ConfirmAction {
    UdevInstall,
    UdevRemove,
    DeleteProfile(String),
    ResetEq,
    LoadProfile(String),
    UseProfileOnDac(String),
    ApplyProfileToRam { name: String, data: PEQData },
    RunAutoEq,
    OverwriteProfile,
    ImportOverwriteProfile,
    SimPull,
    SimPush,
    PushToBank { slot: u8, melody: bool },
    SaveEditorToBank { slot: u8, melody: bool },
    MelodyBankSwitch(u8),
    MelodyPreset(i32),
    CayinControl { control: String, target: i32 },
    Ja11Control { key: String, target: i32 },
    ClearTraceCache,
    InstallUpdate,
    SimResetEq,
    SimResetControls,
    SimFactoryReset,
    SwitchPreview(String),
    ConnectReal(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DiagFilter {
    All,
    Error,
    Warn,
    Info,
}

impl DiagFilter {
    const ALL: [Self; 4] = [Self::All, Self::Error, Self::Warn, Self::Info];

    fn matches(self, level: crate::diagnostics::Level) -> bool {
        match self {
            Self::All => true,
            Self::Error => level == crate::diagnostics::Level::Error,
            Self::Warn => level == crate::diagnostics::Level::Warn,
            Self::Info => level == crate::diagnostics::Level::Info,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ToastKind {
    Success,
    Error,
    Info,
}

#[derive(Clone)]
pub(super) struct ProfileImportState {
    pub peq: PEQData,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug)]
pub(super) struct ConfirmBinding {
    pub selected_device: Option<String>,
    pub identity: Option<crate::hardware::DeviceIdentity>,
    pub generation: u64,
    pub connected: bool,
}

#[derive(Clone, Debug)]
pub(super) struct ReconnectTarget {
    pub identity: crate::hardware::DeviceIdentity,
    pub deadline: Instant,
    pub expected_revision: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TraceImportKind {
    General,
    Measurement,
}

#[derive(Clone)]
pub(super) struct CompareHeld {
    pub playing: PEQData,
    pub generation: u64,
    pub was_live_active: bool,
}

pub(super) struct ToastState {
    pub id: u64,
    pub message: SharedString,
    pub kind: ToastKind,
    pub action: Option<(SharedString, String)>,
}

#[derive(Clone)]
pub(super) struct TraceData {
    pub id: String,
    pub name: String,
    pub points: Vec<(f32, f32)>,
}

/// Undo/redo snapshot: PEQ plus the profile metadata it belongs to, so
/// restoring a load also restores the preset name and clean baseline
/// (mirrors TS HistoryMetadata; without it Save after undo writes the
/// restored EQ into whichever profile is currently selected).
#[derive(Clone, PartialEq)]
pub(super) struct HistoryEntry {
    pub peq: PEQData,
    pub preset: String,
    pub clean: PEQData,
    pub is_saved_preset: bool,
}

#[derive(Clone, Debug, Default)]
pub(super) struct ControlField {
    pub value: Option<i32>,
    pub draft: Option<i32>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub(super) struct DawnUiState {
    pub loaded: bool,
    pub loading: bool,
    pub working: bool,
    pub error: Option<String>,
    pub snapshot: Option<sim_device::DawnState>,
    pub volume_draft: Option<i32>,
}

#[derive(Clone, Debug, Default)]
pub(super) struct ControlsUiState {
    pub dawn: DawnUiState,
    pub ja11: BTreeMap<String, ControlField>,
    pub ja11_loading: bool,
    pub ja11_working: bool,
    pub ja11_error: Option<String>,
    pub cayin: BTreeMap<String, ControlField>,
    pub cayin_loading: bool,
    pub cayin_working: bool,
    pub cayin_error: Option<String>,
}

#[derive(Clone, Debug)]
pub(super) struct BankChooserState {
    pub peq: PEQData,
    pub slots: Vec<u8>,
    pub is_melody: bool,
    pub selected_slot: u8,
}

#[derive(Clone, Debug)]
pub(super) struct MelodyUiState {
    pub names: BTreeMap<u8, String>,
    pub names_loaded: bool,
    pub names_loading: bool,
    pub names_error: Option<String>,
    pub preset: Option<u8>,
    pub bank: Option<u8>,
    pub switching: bool,
    pub error: Option<String>,
    pub live_enabled: bool,
    pub rename_slot: Option<u8>,
    pub rename_busy: bool,
    pub rename_error: Option<String>,
    pub chooser: Option<BankChooserState>,
}

impl Default for MelodyUiState {
    fn default() -> Self {
        Self {
            names: BTreeMap::new(),
            names_loaded: false,
            names_loading: false,
            names_error: None,
            preset: None,
            bank: None,
            switching: false,
            error: None,
            live_enabled: true,
            rename_slot: None,
            rename_busy: false,
            rename_error: None,
            chooser: None,
        }
    }
}

pub(super) struct OnlineUiState {
    pub downloaded: bool,
    pub database: Option<online_db::OnlineDatabase>,
    pub loading_index: bool,
    pub downloading: bool,
    pub progress: Option<online_db::DownloadProgress>,
    pub selected_owner: String,
    pub loaded_ids: BTreeSet<String>,
    pub loading_device: Option<String>,
    pub search_applied: String,
    pub results: Vec<online_db::OnlineDevice>,
    pub result_total: usize,
    pub result_owners: Vec<String>,
    pub cache_open: bool,
    pub focus_search: bool,
    pub download_epoch: u64,
}

impl OnlineUiState {
    fn new() -> Self {
        Self {
            downloaded: online_db::OnlineDatabase::is_downloaded(),
            database: None,
            loading_index: false,
            downloading: false,
            progress: None,
            selected_owner: String::new(),
            loaded_ids: BTreeSet::new(),
            loading_device: None,
            search_applied: String::new(),
            results: Vec::new(),
            result_total: 0,
            result_owners: Vec::new(),
            cache_open: false,
            focus_search: false,
            download_epoch: 0,
        }
    }
}

#[derive(Clone)]
struct ConfirmState {
    title: SharedString,
    message: SharedString,
    confirm_label: SharedString,
    cancel_label: SharedString,
    danger: bool,
    action: ConfirmAction,
}

pub struct GlacierApp {
    active_tab: ActiveTab,
    settings_section: SettingsSection,
    settings: AppSettings,
    show_graph: bool,
    show_preamp: bool,
    compare_held: Option<CompareHeld>,
    compare_pending_end: bool,
    compare_starting: bool,
    compare_focus: FocusHandle,
    debug_auto_discard: bool,
    pub(super) op_progress: Option<std::sync::Arc<crate::hardware::OpProgress>>,
    pub(super) op_progress_text: Option<(String, f32)>,
    graph_hover: Option<(usize, Point<Pixels>)>,
    udev_status: settings::UdevStatus,
    udev_note: Option<String>,
    sim_devices: Vec<SimDevice>,
    real_devices: Vec<SimDevice>,
    device_paths: Vec<String>,
    selected_device: Option<String>,
    connected: bool,
    connection_generation: u64,
    reconnecting: Option<ReconnectTarget>,
    hardware_busy: bool,
    last_pushed_peq: Option<PEQData>,
    firmware_version: Option<String>,
    device_section: DeviceSection,
    device_chooser_open: bool,
    device_choice: Option<String>,
    preview_select: Entity<SelectState<Vec<SharedString>>>,
    utility_filter_select: Entity<SelectState<Vec<SharedString>>>,
    device_balance_slider: Entity<SliderState>,
    device_mic_slider: Entity<SliderState>,
    filter_response_open: bool,
    filter_response_freq: bool,
    filter_response_hover: Option<f32>,
    controls_ui: ControlsUiState,
    melody_ui: MelodyUiState,
    melody_rename_input: Entity<InputState>,
    bank_chooser_select: Entity<SelectState<Vec<SharedString>>>,
    dawn_filter_select: Entity<SelectState<Vec<SharedString>>>,
    dawn_led_select: Entity<SelectState<Vec<SharedString>>>,
    dawn_volume_slider: Entity<SliderState>,
    ja11_volume_slider: Entity<SliderState>,
    melody_preset_select: Entity<SelectState<Vec<SharedString>>>,
    cayin_eq_mode_select: Entity<SelectState<Vec<SharedString>>>,
    cayin_filter_select: Entity<SelectState<Vec<SharedString>>>,
    cayin_auto_off_select: Entity<SelectState<Vec<SharedString>>>,
    cayin_volume_slider: Entity<SliderState>,
    cayin_balance_slider: Entity<SliderState>,
    cayin_brightness_slider: Entity<SliderState>,
    profiles: Vec<StoredProfile>,
    selected_preset: String,
    editor_clean_peq: PEQData,
    builtin_targets: Vec<TraceData>,
    builtin_target_ids: std::collections::BTreeSet<String>,
    tuning_measurements: Vec<TraceData>,
    visible_measurement_ids: Vec<String>,
    active_target_ids: Vec<String>,
    traces_save_blocked: bool,
    curves_popover_open: bool,
    curves_search_input: Entity<InputState>,
    trace_modal_kind: Option<TraceImportKind>,
    trace_search_input: Entity<InputState>,
    trace_owner_select: Entity<SelectState<Vec<SharedString>>>,
    trace_search_seq: u64,
    pub(super) online: OnlineUiState,
    trace_error: Option<SharedString>,
    tuning_measurement_id: Option<String>,
    tuning_reference_measurement_id: Option<String>,
    tuning_warnings: Vec<String>,
    tuning_error: Option<String>,
    tuning_target_id: String,
    tuning_bands: usize,
    tuning_request_seq: u64,
    tuning_optimizing: bool,
    next_measurement_id: u64,
    next_target_id: u64,
    tuning_steps: usize,
    tuning_smooth: String,
    tuning_fs: usize,
    tuning_advanced_open: bool,
    tuning_measurement_select: Entity<SelectState<Vec<SharedString>>>,
    tuning_target_select: Entity<SelectState<Vec<SharedString>>>,
    tuning_smooth_select: Entity<SelectState<Vec<SharedString>>>,
    tuning_steps_select: Entity<SelectState<Vec<SharedString>>>,
    tuning_fs_select: Entity<SelectState<Vec<SharedString>>>,
    tuning_bands_input: Entity<InputState>,
    profile_search_input: Entity<InputState>,
    profile_name_input: Entity<InputState>,
    profile_import: Option<ProfileImportState>,
    profile_import_name_input: Entity<InputState>,
    profile_import_overwrite_select: Entity<SelectState<Vec<SharedString>>>,
    profile_import_temporary: bool,
    rename_input: Entity<InputState>,
    rename_from: Option<String>,
    save_as_open: bool,
    confirm_dialog: Option<ConfirmState>,
    confirm_binding: Option<ConfirmBinding>,
    toast: Option<ToastState>,
    toast_seq: u64,
    diagnostics_open: bool,
    diag_filter: DiagFilter,
    diag_follow: bool,
    diag_log_scroll: ScrollHandle,
    diag_seen_events: usize,
    diag_search_input: Entity<InputState>,
    draft_recovery: draft::DraftRecovery,
    draft_popover_open: bool,
    draft_last_value: String,
    draft_warned: bool,
    pub(super) pending_draft_error: Option<SharedString>,
    peq: PEQData,
    last_recomputed_peq: PEQData,
    editor_revision: u64,
    active_band: usize,
    collapsed_bands: bool,
    drag: Option<DragGesture>,
    past: Vec<HistoryEntry>,
    future: Vec<HistoryEntry>,
    redo_base: Option<HistoryEntry>,
    input_edit: Option<NumField>,
    slider_gesture: Option<NumField>,
    last_wheel: Option<(usize, Instant)>,
    last_activity: Instant,
    idle_reclaimed: bool,
    snap_to_iso: bool,
    translator: Translator,
    pub(super) graph_bounds: Rc<Cell<Bounds<Pixels>>>,
    left_pane_scroll: ScrollHandle,
    profiles_scroll: ScrollHandle,
    pub(super) root_focus: FocusHandle,
    graph_focus: FocusHandle,
    freq_input: Entity<InputState>,
    gain_input: Entity<InputState>,
    q_input: Entity<InputState>,
    preamp_input: Entity<InputState>,
    freq_slider: Entity<SliderState>,
    gain_slider: Entity<SliderState>,
    q_slider: Entity<SliderState>,
    preamp_slider: Entity<SliderState>,
    filter_select: Entity<SelectState<Vec<SharedString>>>,
    language_select: Entity<SelectState<Vec<SharedString>>>,
    theme_select: Entity<SelectState<Vec<SharedString>>>,
    curve: Vec<(f32, f32)>,
    band_curves: Vec<Option<Vec<(f32, f32)>>>,
    graph_error: Option<String>,
    live_apply_generation: u64,
    live_apply_seq: u64,
    live_apply_save_seq: u64,
    live_apply_running: bool,
    live_apply_again: bool,
    live_apply_saving: bool,
    live_apply_diverged: bool,
    window_handle: AnyWindowHandle,
    compact: bool,
    window_width: Pixels,
    floating_preview_shown: bool,
    floating_preview_seq: u64,
    confirm_focus: FocusHandle,
    trace_modal_focus: FocusHandle,
    profile_import_focus: FocusHandle,
    rename_focus: FocusHandle,
    device_chooser_focus: FocusHandle,
    diagnostics_focus: FocusHandle,
    bank_chooser_focus: FocusHandle,
    melody_rename_focus: FocusHandle,
    draft_popover_focus: FocusHandle,
    last_modal_focus: Option<&'static str>,
    modal_opener_focus: Option<FocusHandle>,
    update_support: updater::UpdateSupport,
    update_state: updater::UpdateState,
    update_available: Option<updater::AvailableUpdate>,
    update_progress: Option<updater::UpdateProgress>,
    update_downloaded_path: Option<PathBuf>,
    _appearance_subscription: Subscription,
    _slider_subscriptions: Vec<Subscription>,
    _subscriptions: Vec<Subscription>,
}

impl GlacierApp {
    pub(super) fn run_background_task<T, F, D>(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        work: F,
        done: D,
    ) where
        T: Send + 'static,
        F: FnOnce() -> T + Send + 'static,
        D: FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    {
        let task = cx.background_executor().spawn(async move { work() });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                done(this, result, window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    #[cfg(not(target_family = "wasm"))]
    pub(super) fn run_hardware_task<T, Fut, F, D>(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
        work: F,
        done: D,
    ) where
        T: Send + 'static,
        Fut: std::future::Future<Output = T> + Send + 'static,
        F: FnOnce() -> Fut + Send + 'static,
        D: FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    {
        let _ = self.spawn_hardware_task(cx, work, done);
    }

    #[cfg(target_family = "wasm")]
    pub(super) fn run_hardware_task<T, Fut, F, D>(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
        work: F,
        done: D,
    ) where
        T: 'static,
        Fut: std::future::Future<Output = T> + 'static,
        F: FnOnce() -> Fut + 'static,
        D: FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    {
        let _ = self.spawn_hardware_task(cx, work, done);
    }

    pub(super) fn spawn_background_task<T, F, D>(
        &mut self,
        cx: &mut Context<Self>,
        work: F,
        done: D,
    ) where
        T: Send + 'static,
        F: FnOnce() -> T + Send + 'static,
        D: FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    {
        let task = cx.background_executor().spawn(async move { work() });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            // One entity update: never reacquire the App inside an update.
            let _ = this.update_in(cx, |this, window, cx| {
                done(this, result, window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    #[cfg(not(target_family = "wasm"))]
    pub(super) fn spawn_background_task_async<T, Fut, F, D>(
        &mut self,
        cx: &mut Context<Self>,
        work: F,
        done: D,
    ) where
        T: Send + 'static,
        Fut: std::future::Future<Output = T> + Send + 'static,
        F: FnOnce() -> Fut + Send + 'static,
        D: FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    {
        let task = cx.background_executor().spawn(async move { work().await });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                done(this, result, window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    #[cfg(target_family = "wasm")]
    pub(super) fn spawn_background_task_async<T, Fut, F, D>(
        &mut self,
        cx: &mut Context<Self>,
        work: F,
        done: D,
    ) where
        T: 'static,
        Fut: std::future::Future<Output = T> + 'static,
        F: FnOnce() -> Fut + 'static,
        D: FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    {
        cx.spawn(async move |this, cx| {
            let result = work().await;
            let _ = this.update_in(cx, |this, window, cx| {
                done(this, result, window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    #[cfg(not(target_family = "wasm"))]
    pub(super) fn spawn_hardware_task<T, Fut, F, D>(
        &mut self,
        cx: &mut Context<Self>,
        work: F,
        done: D,
    ) -> bool
    where
        T: Send + 'static,
        Fut: std::future::Future<Output = T> + Send + 'static,
        F: FnOnce() -> Fut + Send + 'static,
        D: FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    {
        if self.hardware_busy {
            return false;
        }
        self.hardware_busy = true;
        let task = cx.background_executor().spawn(async move { work().await });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.hardware_busy = false;
                done(this, result, window, cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
        true
    }

    // WebHID futures are not Send, so browser hardware work runs on the
    // foreground executor instead of the background one.
    #[cfg(target_family = "wasm")]
    pub(super) fn spawn_hardware_task<T, Fut, F, D>(
        &mut self,
        cx: &mut Context<Self>,
        work: F,
        done: D,
    ) -> bool
    where
        T: 'static,
        Fut: std::future::Future<Output = T> + 'static,
        F: FnOnce() -> Fut + 'static,
        D: FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    {
        if self.hardware_busy {
            return false;
        }
        self.hardware_busy = true;
        cx.spawn(async move |this, cx| {
            let result = work().await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.hardware_busy = false;
                done(this, result, window, cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
        true
    }

    pub(super) fn fresh_measurement_id(&mut self) -> String {
        loop {
            let id = format!("measurement:{}", self.next_measurement_id);
            self.next_measurement_id = self.next_measurement_id.wrapping_add(1);
            if self.next_measurement_id == 0 {
                self.next_measurement_id = 1;
            }
            if !self
                .tuning_measurements
                .iter()
                .any(|measurement| measurement.id == id)
            {
                return id;
            }
        }
    }

    pub(super) fn fresh_target_id(&mut self) -> String {
        loop {
            let id = format!("custom-target:{}", self.next_target_id);
            self.next_target_id = self.next_target_id.wrapping_add(1);
            if self.next_target_id == 0 {
                self.next_target_id = 1;
            }
            if !self.builtin_targets.iter().any(|target| target.id == id) {
                return id;
            }
        }
    }

    pub fn new(window: &mut Window, mut settings: AppSettings, cx: &mut Context<Self>) -> Self {
        crate::diagnostics::record(
            crate::diagnostics::Level::Info,
            "app",
            format!(
                "GPUI desktop workspace ready (settings language={:?})",
                settings.language_preference()
            ),
        );
        let translator = Translator::from_preference_or_env(settings.language_preference());
        let real_devices: Vec<SimDevice> = Vec::new();
        let mut device_paths: Vec<String> = Vec::new();
        let (sim_devices, selected_device) = if cfg!(debug_assertions) {
            let dummy = SimDevice::dummy();
            let path = dummy.path.clone();
            let mut devices = vec![dummy];
            devices.extend(SimDevice::catalog_previews());
            device_paths.push(path);
            let selected = device_paths.first().cloned();
            (devices, selected)
        } else {
            let selected = device_paths.first().cloned();
            (Vec::new(), selected)
        };
        let mut preview_items =
            vec![translator.t("device:devProtocolPreview.walkplayDefaultDummyDac")];
        preview_items.extend(
            sim_devices
                .iter()
                .skip(1)
                .map(|device| SharedString::from(device.profile_name.clone())),
        );
        let preview_select = cx.new(|cx| {
            SelectState::new(preview_items, Some(IndexPath::default().row(0)), window, cx)
        });
        let utility_filter_items = vec![
            translator.t("device:deviceView.filterFastLowLatency"),
            translator.t("device:deviceView.filterFastPhaseCompensated"),
            translator.t("device:deviceView.filterSlowLowLatency"),
            translator.t("device:deviceView.filterSlowPhaseCompensated"),
            translator.t("device:deviceView.filterNonOversampling"),
        ];
        let utility_filter_select = cx.new(|cx| {
            SelectState::new(
                utility_filter_items,
                Some(IndexPath::default().row(0)),
                window,
                cx,
            )
        });
        let device_balance_slider = cx.new(|_| {
            SliderState::new()
                .min(-15.0)
                .max(15.0)
                .step(1.0)
                .default_value(0.0)
        });
        let device_mic_slider = cx.new(|_| {
            SliderState::new()
                .min(-15.0)
                .max(15.0)
                .step(1.0)
                .default_value(0.0)
        });
        let dawn_filter_select = cx.new(|cx| {
            SelectState::new(
                simulation_view::dawn_filter_items(&translator),
                Some(IndexPath::default().row(2)),
                window,
                cx,
            )
        });
        let dawn_led_select = cx.new(|cx| {
            SelectState::new(
                simulation_view::dawn_led_items(&translator),
                Some(IndexPath::default().row(0)),
                window,
                cx,
            )
        });
        let dawn_volume_slider = cx.new(|_| {
            SliderState::new()
                .min(0.0)
                .max(60.0)
                .step(1.0)
                .default_value(45.0)
        });
        let ja11_volume_slider = cx.new(|_| {
            SliderState::new()
                .min(0.0)
                .max(60.0)
                .step(1.0)
                .default_value(30.0)
        });
        let melody_preset_select = cx.new(|cx| {
            SelectState::new(
                simulation_view::melody_preset_items(&translator),
                Some(IndexPath::default().row(7)),
                window,
                cx,
            )
        });
        let cayin_eq_mode_select = cx.new(|cx| {
            SelectState::new(
                simulation_view::cayin_eq_mode_items(&translator),
                Some(IndexPath::default().row(9)),
                window,
                cx,
            )
        });
        let cayin_filter_select = cx.new(|cx| {
            SelectState::new(
                simulation_view::cayin_filter_items(&translator),
                Some(IndexPath::default().row(0)),
                window,
                cx,
            )
        });
        let cayin_auto_off_select = cx.new(|cx| {
            SelectState::new(
                simulation_view::cayin_auto_off_items(&translator),
                Some(IndexPath::default().row(2)),
                window,
                cx,
            )
        });
        let cayin_volume_slider = cx.new(|_| {
            SliderState::new()
                .min(0.0)
                .max(100.0)
                .step(1.0)
                .default_value(50.0)
        });
        let cayin_balance_slider = cx.new(|_| {
            SliderState::new()
                .min(-10.0)
                .max(10.0)
                .step(1.0)
                .default_value(0.0)
        });
        let cayin_brightness_slider = cx.new(|_| {
            SliderState::new()
                .min(1.0)
                .max(9.0)
                .step(1.0)
                .default_value(5.0)
        });
        #[cfg(not(target_family = "wasm"))]
        crate::legacy_import::migrate(&mut settings);
        let (draft_recovery, draft_last_value) = draft::load();
        let profiles = profiles_view::load_profile_list().unwrap_or_else(|error| {
            crate::diagnostics::record(
                crate::diagnostics::Level::Error,
                "profiles",
                format!("Failed to load profiles at startup: {error}"),
            );
            profiles_view::default_profile_list()
        });
        let selected_preset = DEFAULT_PROFILE_NAME.to_string();
        let peq = default_peq();
        let editor_clean_peq = peq.clone();
        let active = &peq.filters[0];
        let freq_input =
            cx.new(|cx| InputState::new(window, cx).default_value(active.freq.to_string()));
        let gain_input =
            cx.new(|cx| InputState::new(window, cx).default_value(format!("{:.2}", active.gain)));
        let q_input =
            cx.new(|cx| InputState::new(window, cx).default_value(format!("{:.2}", active.q)));
        let preamp_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(format!("{:.2}", normalize_zero(peq.global_gain)))
        });
        let profile_search_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(translator.t("library:profilesView.searchPlaceholder"))
        });
        let profile_name_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(translator.t("library:profilesView.namePlaceholder"))
        });
        let profile_import_name_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(translator.t("library:profilesView.namePlaceholder"))
        });
        let profile_import_overwrite_select =
            cx.new(|cx| SelectState::new(Vec::new(), None, window, cx));
        let rename_input = cx.new(|cx| InputState::new(window, cx));
        let mut builtin_targets = tuning_view::load_builtin_targets();
        let builtin_id_set: std::collections::BTreeSet<String> = builtin_targets
            .iter()
            .map(|target| target.id.clone())
            .collect();
        let (mut persisted_traces, traces_load_report) =
            crate::traces_persist::load(&builtin_id_set);
        builtin_targets.append(&mut persisted_traces.user_targets);
        let builtin_target_ids = builtin_id_set.clone();
        let next_measurement_id = persisted_traces
            .measurements
            .iter()
            .filter_map(|trace| trace.id.strip_prefix("measurement:"))
            .filter_map(|suffix| suffix.parse::<u64>().ok())
            .max()
            .map(|max| max.saturating_add(1))
            .unwrap_or(1);
        let next_target_id = builtin_targets
            .iter()
            .filter_map(|trace| trace.id.strip_prefix("custom-target:"))
            .filter_map(|suffix| suffix.parse::<u64>().ok())
            .max()
            .map(|max| max.saturating_add(1))
            .unwrap_or(1);
        let tuning_measurement_id = persisted_traces
            .measurements
            .iter()
            .find(|measurement| {
                persisted_traces
                    .visible_measurement_ids
                    .contains(&measurement.id)
            })
            .or_else(|| persisted_traces.measurements.first())
            .map(|measurement| measurement.id.clone());
        let show_preamp = settings.show_preamp.unwrap_or(false);
        let tuning_target_id = persisted_traces
            .active_target_ids
            .first()
            .cloned()
            .unwrap_or_else(|| {
                builtin_targets
                    .first()
                    .map(|target| target.id.clone())
                    .unwrap_or_default()
            });
        let trace_search_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(translator.t("library:addTraceModal.searchPlaceholder"))
        });
        let trace_owner_select = cx.new(|cx| SelectState::new(Vec::new(), None, window, cx));
        let melody_rename_input = cx.new(|cx| InputState::new(window, cx));
        let bank_chooser_select = cx.new(|cx| SelectState::new(Vec::new(), None, window, cx));
        let diag_search_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(translator.t("editor:diagnostics.searchPlaceholder"))
        });
        let curves_search_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(translator.t("editor:curves.searchPlaceholder"))
        });
        let tuning_measurement_items =
            tuning_view::measurement_select_items(&persisted_traces.measurements);
        let tuning_measurement_selected = tuning_measurement_id.as_ref().and_then(|id| {
            persisted_traces
                .measurements
                .iter()
                .position(|measurement| &measurement.id == id)
        });
        let tuning_measurement_select = cx.new(|cx| {
            SelectState::new(
                tuning_measurement_items,
                tuning_measurement_selected.map(|index| IndexPath::default().row(index)),
                window,
                cx,
            )
        });
        let tuning_reference_options = tuning_view::reference_options_for(
            &builtin_targets,
            &persisted_traces.measurements,
            tuning_measurement_id.as_deref(),
            &translator,
        );
        let tuning_target_items: Vec<SharedString> = tuning_reference_options
            .iter()
            .map(|(_, _, label)| label.clone())
            .collect();
        let tuning_target_selected = tuning_reference_options
            .iter()
            .position(|(is_measurement, id, _)| !is_measurement && id == &tuning_target_id)
            .unwrap_or(0);
        let tuning_target_select = cx.new(|cx| {
            SelectState::new(
                tuning_target_items,
                Some(IndexPath::default().row(tuning_target_selected)),
                window,
                cx,
            )
        });
        let tuning_smooth_items = tuning_view::smooth_select_items(&translator);
        let tuning_smooth_select = cx.new(|cx| {
            SelectState::new(
                tuning_smooth_items,
                Some(IndexPath::default().row(0)),
                window,
                cx,
            )
        });
        let tuning_steps_items = tuning_view::steps_select_items(&translator);
        let tuning_steps_select = cx.new(|cx| {
            SelectState::new(
                tuning_steps_items,
                Some(IndexPath::default().row(2)),
                window,
                cx,
            )
        });
        let tuning_fs_items = tuning_view::fs_select_items(
            &translator,
            glacier_core::device::capabilities::DESKTOP_DAC_CAPS.dsp_sample_rate as usize,
        );
        let tuning_fs_select = cx.new(|cx| {
            SelectState::new(
                tuning_fs_items,
                Some(IndexPath::default().row(2)),
                window,
                cx,
            )
        });
        let tuning_bands_input = cx.new(|cx| InputState::new(window, cx).default_value("10"));

        let freq_slider = cx.new(|_| {
            SliderState::new()
                .min(0.0)
                .max(FREQ_SLIDER_STEPS)
                .step(1.0)
                .default_value(freq_to_slider(active.freq))
        });
        let gain_slider = cx.new(|_| {
            SliderState::new()
                .min(BAND_GAIN_MIN as f32)
                .max(BAND_GAIN_MAX as f32)
                .step(0.1)
                .default_value(active.gain as f32)
        });
        let q_slider = cx.new(|_| {
            SliderState::new()
                .min(0.0)
                .max(Q_SLIDER_STEPS)
                .step(1.0)
                .default_value(q_to_slider(active.q))
        });
        let preamp_slider = cx.new(|_| {
            SliderState::new()
                .min(PREAMP_MIN as f32)
                .max(PREAMP_MAX as f32)
                .step(0.05)
                .default_value(peq.global_gain as f32)
        });

        let type_options: Vec<SharedString> = filter_type_options()
            .into_iter()
            .map(|kind| translator.t(filter_type_key(kind)))
            .collect();
        let selected_type = filter_type_options()
            .iter()
            .position(|kind| *kind == active.filter_type)
            .unwrap_or(0);
        let filter_select = cx.new(|cx| {
            SelectState::new(
                type_options,
                Some(IndexPath::default().row(selected_type)),
                window,
                cx,
            )
        });
        let language_items = language_select_items(&translator);
        let language_index = language_preference_index(translator.preference());
        let language_select = cx.new(|cx| {
            SelectState::new(
                language_items,
                Some(IndexPath::default().row(language_index)),
                window,
                cx,
            )
        });
        let theme_items = theme_select_items(&translator);
        let theme_index = theme_preference_index(&settings.theme);
        let theme_select = cx.new(|cx| {
            SelectState::new(
                theme_items,
                Some(IndexPath::default().row(theme_index)),
                window,
                cx,
            )
        });
        let appearance_subscription = window.observe_window_appearance(|window, cx| {
            if theme::active_preference() == theme::THEME_PREFERENCE_AUTO {
                theme::reapply(window.appearance(), cx);
            }
        });

        let snap_to_iso = settings.snap_to_iso_frequencies;
        let mut this = Self {
            active_tab: ActiveTab::Eq,
            settings_section: SettingsSection::General,
            settings,
            show_graph: true,
            show_preamp,
            compare_held: None,
            compare_pending_end: false,
            compare_starting: false,
            compare_focus: cx.focus_handle(),
            debug_auto_discard: false,
            op_progress: None,
            op_progress_text: None,
            graph_hover: None,
            udev_status: settings::udev_status(),
            udev_note: None,
            sim_devices,
            real_devices,
            device_paths,
            selected_device,
            connected: false,
            connection_generation: 0,
            reconnecting: None,
            hardware_busy: false,
            last_pushed_peq: None,
            firmware_version: None,
            device_section: DeviceSection::Overview,
            device_chooser_open: false,
            device_choice: None,
            preview_select,
            utility_filter_select,
            device_balance_slider,
            device_mic_slider,
            filter_response_open: false,
            filter_response_freq: false,
            filter_response_hover: None,
            controls_ui: ControlsUiState::default(),
            melody_ui: MelodyUiState::default(),
            melody_rename_input,
            bank_chooser_select,
            dawn_filter_select,
            dawn_led_select,
            dawn_volume_slider,
            ja11_volume_slider,
            melody_preset_select,
            cayin_eq_mode_select,
            cayin_filter_select,
            cayin_auto_off_select,
            cayin_volume_slider,
            cayin_balance_slider,
            cayin_brightness_slider,
            builtin_targets,
            builtin_target_ids,
            tuning_measurements: persisted_traces.measurements,
            visible_measurement_ids: persisted_traces.visible_measurement_ids,
            active_target_ids: persisted_traces.active_target_ids,
            traces_save_blocked: traces_load_report.blocked,
            curves_popover_open: false,
            curves_search_input,
            trace_modal_kind: None,
            trace_search_input,
            trace_owner_select,
            trace_search_seq: 0,
            online: OnlineUiState::new(),
            trace_error: None,
            tuning_measurement_id: tuning_measurement_id.clone(),
            tuning_reference_measurement_id: None,
            tuning_warnings: Vec::new(),
            tuning_error: None,
            tuning_target_id,
            tuning_bands: 10,
            tuning_request_seq: 0,
            tuning_optimizing: false,
            next_measurement_id,
            next_target_id,
            tuning_steps: 2000,
            tuning_smooth: "IE".to_string(),
            tuning_fs: 96_000,
            tuning_advanced_open: false,
            tuning_measurement_select,
            tuning_target_select,
            tuning_smooth_select,
            tuning_steps_select,
            tuning_fs_select,
            tuning_bands_input,
            profiles,
            selected_preset,
            editor_clean_peq,
            profile_search_input,
            profile_name_input,
            profile_import: None,
            profile_import_name_input,
            profile_import_overwrite_select,
            profile_import_temporary: false,
            rename_input,
            rename_from: None,
            save_as_open: false,
            confirm_dialog: None,
            confirm_binding: None,
            toast: None,
            toast_seq: 0,
            diagnostics_open: false,
            diag_filter: DiagFilter::All,
            diag_follow: true,
            diag_log_scroll: ScrollHandle::new(),
            diag_seen_events: 0,
            diag_search_input,
            draft_recovery,
            draft_popover_open: false,
            draft_last_value,
            draft_warned: false,
            pending_draft_error: None,
            peq,
            last_recomputed_peq: PEQData::default(),
            editor_revision: 0,
            active_band: 0,
            collapsed_bands: false,
            drag: None,
            past: Vec::new(),
            future: Vec::new(),
            redo_base: None,
            input_edit: None,
            slider_gesture: None,
            last_wheel: None,
            last_activity: Instant::now(),
            idle_reclaimed: false,
            snap_to_iso,
            translator,
            graph_bounds: Rc::new(Cell::new(Bounds::default())),
            left_pane_scroll: ScrollHandle::new(),
            profiles_scroll: ScrollHandle::new(),
            root_focus: cx.focus_handle().tab_stop(false),
            graph_focus: cx.focus_handle().tab_stop(true),
            freq_input,
            gain_input,
            q_input,
            preamp_input,
            freq_slider,
            gain_slider,
            q_slider,
            preamp_slider,
            filter_select,
            language_select,
            theme_select,
            curve: Vec::new(),
            band_curves: Vec::new(),
            graph_error: None,
            live_apply_generation: 0,
            live_apply_seq: 0,
            live_apply_save_seq: 0,
            live_apply_running: false,
            live_apply_again: false,
            live_apply_saving: false,
            live_apply_diverged: false,
            window_handle: window.window_handle(),
            compact: false,
            window_width: px(1280.),
            floating_preview_shown: false,
            floating_preview_seq: 0,
            confirm_focus: cx.focus_handle(),
            trace_modal_focus: cx.focus_handle(),
            profile_import_focus: cx.focus_handle(),
            rename_focus: cx.focus_handle(),
            device_chooser_focus: cx.focus_handle(),
            diagnostics_focus: cx.focus_handle(),
            bank_chooser_focus: cx.focus_handle(),
            melody_rename_focus: cx.focus_handle(),
            draft_popover_focus: cx.focus_handle(),
            last_modal_focus: None,
            modal_opener_focus: None,
            update_support: updater::detect_support(),
            update_state: match updater::detect_support() {
                updater::UpdateSupport {
                    supported: true, ..
                } => updater::UpdateState::Idle,
                updater::UpdateSupport {
                    reason: Some(reason),
                    ..
                } => updater::UpdateState::Unsupported(reason),
                _ => updater::UpdateState::Unsupported(updater::UnsupportedReason::Unpackaged),
            },
            update_available: None,
            update_progress: None,
            update_downloaded_path: None,
            _appearance_subscription: appearance_subscription,
            _slider_subscriptions: Vec::new(),
            _subscriptions: Vec::new(),
        };
        this.recompute(cx);
        if traces_load_report.malformed {
            let key = if traces_load_report.backed_up {
                "library:traces.backupCreated"
            } else {
                "library:traces.backupFailed"
            };
            let message = this.tr_args(key, &[("key", "traces")]);
            this.show_toast(message, ToastKind::Error, cx);
        }
        // Return startup transient allocations (font/catalog parsing) to
        // the OS instead of retaining them in glibc arenas.
        #[cfg(unix)]
        unsafe {
            libc::malloc_trim(0);
        }

        let mut subscriptions = Vec::new();
        let inputs = [
            (NumField::Frequency, this.freq_input.clone()),
            (NumField::Gain, this.gain_input.clone()),
            (NumField::Q, this.q_input.clone()),
            (NumField::Preamp, this.preamp_input.clone()),
        ];
        for (field, input) in inputs {
            subscriptions.push(cx.subscribe_in(
                &input,
                window,
                move |this, _, event: &InputEvent, window, cx| {
                    this.on_input_event(field, event, window, cx);
                },
            ));
        }

        let mut slider_subscriptions = Vec::new();
        let sliders = [
            (NumField::Frequency, this.freq_slider.clone()),
            (NumField::Gain, this.gain_slider.clone()),
            (NumField::Q, this.q_slider.clone()),
            (NumField::Preamp, this.preamp_slider.clone()),
        ];
        for (field, slider) in sliders {
            slider_subscriptions.push(cx.subscribe_in(
                &slider,
                window,
                move |this, _, event: &SliderEvent, window, cx| {
                    this.on_slider_event(field, event, window, cx);
                },
            ));
        }

        subscriptions.push(cx.subscribe(
            &this.filter_select,
            |this, _, event: &SelectEvent<Vec<SharedString>>, cx| {
                if let SelectEvent::Confirm(Some(label)) = event
                    && let Some(kind) = filter_type_options().into_iter().find(|kind| {
                        this.translator.text(filter_type_key(*kind), &[]) == label.as_ref()
                    })
                {
                    this.set_active_filter_type(kind, cx);
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &this.language_select,
            window,
            |this, _, event: &SelectEvent<Vec<SharedString>>, window, cx| {
                if let SelectEvent::Confirm(Some(label)) = event
                    && let Some(preference) =
                        language_preference_from_label(label.as_ref(), &this.translator)
                    && preference != this.translator.preference()
                {
                    this.set_language_preference(preference, window, cx);
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &this.theme_select,
            window,
            |this, _, event: &SelectEvent<Vec<SharedString>>, window, cx| {
                if let SelectEvent::Confirm(Some(label)) = event
                    && let Some(theme_id) = theme_id_from_label(label.as_ref(), &this.translator)
                {
                    this.set_theme_preference(theme_id, window, cx);
                }
            },
        ));
        subscriptions.push(cx.subscribe(
            &this.profile_search_input,
            |_this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &this.profile_name_input,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. } => {
                    this.try_save_new_profile(window, cx);
                }
                _ => {}
            },
        ));
        subscriptions.push(cx.subscribe(
            &this.profile_import_name_input,
            |_this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &this.preview_select,
            window,
            |this, _, event: &SelectEvent<Vec<SharedString>>, window, cx| {
                if let SelectEvent::Confirm(Some(label)) = event
                    && let Some(index) = simulation_view::preview_index_from_label(
                        label.as_ref(),
                        &this.sim_devices,
                        &this.translator,
                    )
                {
                    this.select_preview(index, window, cx);
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &this.utility_filter_select,
            window,
            |this, _, event: &SelectEvent<Vec<SharedString>>, window, cx| {
                if let SelectEvent::Confirm(Some(label)) = event
                    && let Some(mode) =
                        simulation_view::utility_filter_from_label(label.as_ref(), &this.translator)
                {
                    this.set_sim_filter_mode(mode, window, cx);
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &this.device_balance_slider,
            window,
            |this, _, event: &SliderEvent, window, cx| {
                let real = this.selected_real_device_index().is_some();
                match event {
                    SliderEvent::Change(value) if !real => {
                        this.set_sim_balance(value.start().round() as i32, window, cx);
                    }
                    SliderEvent::Release(value) => {
                        this.set_sim_balance(value.start().round() as i32, window, cx);
                    }
                    _ => {}
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &this.device_mic_slider,
            window,
            |this, _, event: &SliderEvent, window, cx| {
                let real = this.selected_real_device_index().is_some();
                match event {
                    SliderEvent::Change(value) if !real => {
                        this.set_sim_mic_volume(value.start().round() as i32, window, cx);
                    }
                    SliderEvent::Release(value) => {
                        this.set_sim_mic_volume(value.start().round() as i32, window, cx);
                    }
                    _ => {}
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &this.dawn_filter_select,
            window,
            |this, _, event: &SelectEvent<Vec<SharedString>>, window, cx| {
                if let SelectEvent::Confirm(Some(label)) = event {
                    let items = simulation_view::dawn_filter_items(&this.translator);
                    if let Some(index) = items.iter().position(|item| item == label) {
                        this.request_dawn_control("filter", index as i32, window, cx);
                    }
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &this.dawn_led_select,
            window,
            |this, _, event: &SelectEvent<Vec<SharedString>>, window, cx| {
                if let SelectEvent::Confirm(Some(label)) = event {
                    let items = simulation_view::dawn_led_items(&this.translator);
                    if let Some(index) = items.iter().position(|item| item == label) {
                        this.request_dawn_control("led", index as i32, window, cx);
                    }
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &this.melody_preset_select,
            window,
            |this, _, event: &SelectEvent<Vec<SharedString>>, window, cx| {
                if let SelectEvent::Confirm(Some(label)) = event {
                    let items = simulation_view::melody_preset_items(&this.translator);
                    if let Some(index) = items.iter().position(|item| item == label)
                        && let Some(preset) = simulation_view::MELODY_PRESETS.get(index)
                    {
                        this.request_melody_preset(*preset, cx);
                    } else if label.as_ref()
                        == this
                            .translator
                            .text("device:melodyControls.unknownPreset", &[])
                    {
                        this.sync_melody_ui(window, cx);
                    }
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &this.cayin_eq_mode_select,
            window,
            |this, _, event: &SelectEvent<Vec<SharedString>>, window, cx| {
                if let SelectEvent::Confirm(Some(label)) = event {
                    let items = simulation_view::cayin_eq_mode_items(&this.translator);
                    if let Some(index) = items.iter().position(|item| item == label) {
                        this.request_cayin_change("eq_mode", index as i32, window, cx);
                    }
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &this.cayin_filter_select,
            window,
            |this, _, event: &SelectEvent<Vec<SharedString>>, window, cx| {
                if let SelectEvent::Confirm(Some(label)) = event {
                    let items = simulation_view::cayin_filter_items(&this.translator);
                    if let Some(index) = items.iter().position(|item| item == label) {
                        this.request_cayin_change("filter", index as i32, window, cx);
                    }
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &this.cayin_auto_off_select,
            window,
            |this, _, event: &SelectEvent<Vec<SharedString>>, window, cx| {
                if let SelectEvent::Confirm(Some(label)) = event {
                    let items = simulation_view::cayin_auto_off_items(&this.translator);
                    if let Some(index) = items.iter().position(|item| item == label) {
                        this.request_cayin_change("auto_off", index as i32, window, cx);
                    }
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &this.dawn_volume_slider,
            window,
            |this, _, event: &SliderEvent, window, cx| match event {
                SliderEvent::Change(value) => {
                    this.set_dawn_volume_draft(value.start().round() as i32, cx);
                }
                SliderEvent::Release(value) => {
                    this.request_dawn_control("volume", value.start().round() as i32, window, cx);
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &this.ja11_volume_slider,
            window,
            |this, _, event: &SliderEvent, window, cx| match event {
                SliderEvent::Change(value) => {
                    this.set_ja11_draft("volume", value.start().round() as i32, cx);
                }
                SliderEvent::Release(value) => {
                    this.request_ja11_change(
                        "volume",
                        value.start().round() as i32,
                        Some(window),
                        cx,
                    );
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &this.cayin_volume_slider,
            window,
            |this, _, event: &SliderEvent, window, cx| match event {
                SliderEvent::Change(value) => {
                    this.set_cayin_draft("volume", value.start().round() as i32, cx);
                }
                SliderEvent::Release(value) => {
                    this.request_cayin_change("volume", value.start().round() as i32, window, cx);
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &this.cayin_balance_slider,
            window,
            |this, _, event: &SliderEvent, window, cx| match event {
                SliderEvent::Change(value) => {
                    this.set_cayin_draft("balance", value.start().round() as i32, cx);
                }
                SliderEvent::Release(value) => {
                    this.request_cayin_change("balance", value.start().round() as i32, window, cx);
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &this.cayin_brightness_slider,
            window,
            |this, _, event: &SliderEvent, window, cx| match event {
                SliderEvent::Change(value) => {
                    this.set_cayin_draft("brightness", value.start().round() as i32, cx);
                }
                SliderEvent::Release(value) => {
                    this.request_cayin_change(
                        "brightness",
                        value.start().round() as i32,
                        window,
                        cx,
                    );
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &this.bank_chooser_select,
            window,
            |this, _, event: &SelectEvent<Vec<SharedString>>, window, cx| {
                if let SelectEvent::Confirm(Some(label)) = event {
                    let Some(chooser) = this.melody_ui.chooser.clone() else {
                        return;
                    };
                    let slots = chooser.slots.clone();
                    let mut selected = None;
                    for (index, slot) in slots.iter().copied().enumerate() {
                        if this.bank_chooser_label(slot, index, chooser.is_melody) == *label {
                            selected = Some(slot);
                            break;
                        }
                    }
                    if let Some(slot) = selected {
                        if let Some(chooser) = this.melody_ui.chooser.as_mut() {
                            chooser.selected_slot = slot;
                        }
                        this.sync_bank_chooser_select(window, cx);
                        cx.notify();
                    }
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &this.melody_rename_input,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. } => {
                    this.submit_melody_rename(window, cx);
                }
                _ => {}
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &this.profile_import_overwrite_select,
            window,
            |this, _, event: &SelectEvent<Vec<SharedString>>, window, cx| {
                if let SelectEvent::Confirm(Some(label)) = event
                    && !label.is_empty()
                    && label.as_ref()
                        != this
                            .translator
                            .text("library:profilesView.selectProfile", &[])
                {
                    this.profile_import_name_input.update(cx, |input, cx| {
                        input.set_value(label.as_ref(), window, cx);
                    });
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &this.rename_input,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. } => {
                    this.try_rename_profile(window, cx);
                }
                _ => {}
            },
        ));
        subscriptions.push(cx.subscribe(
            &this.diag_search_input,
            |_this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &this.curves_search_input,
            window,
            |this, _, event: &InputEvent, _window, cx| match event {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. } => this.toggle_first_visible_curve(cx),
                _ => {}
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &this.trace_search_input,
            window,
            |this, _, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.on_trace_search_changed(cx);
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &this.trace_owner_select,
            window,
            |this, _, event: &SelectEvent<Vec<SharedString>>, _window, cx| {
                if let SelectEvent::Confirm(Some(label)) = event {
                    let all = this.translator.text("library:addTraceModal.allOwners", &[]);
                    this.online.selected_owner = if label.as_ref() == all {
                        String::new()
                    } else {
                        label.to_string()
                    };
                    this.apply_trace_search(cx);
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &this.tuning_measurement_select,
            window,
            |this, _, event: &SelectEvent<Vec<SharedString>>, window, cx| {
                if let SelectEvent::Confirm(Some(label)) = event
                    && let Some(id) = tuning_view::measurement_id_from_label(
                        label.as_ref(),
                        &this.tuning_measurements,
                    )
                {
                    this.tuning_measurement_id = Some(id.clone());
                    if this.tuning_reference_measurement_id.as_deref() == Some(id.as_str()) {
                        this.tuning_reference_measurement_id = None;
                        if !this.tuning_target_id.is_empty() {
                            this.active_target_ids = vec![this.tuning_target_id.clone()];
                        }
                    }
                    let mut visible = vec![id];
                    if let Some(reference) = this.tuning_reference_measurement() {
                        visible.push(reference.id.clone());
                    }
                    this.visible_measurement_ids = visible;
                    this.invalidate_tuning_request();
                    this.persist_traces_or_toast(cx);
                    this.sync_tuning_target_select(window, cx);
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &this.tuning_target_select,
            window,
            |this, _, event: &SelectEvent<Vec<SharedString>>, _, cx| {
                if let SelectEvent::Confirm(Some(label)) = event {
                    let options = this.tuning_reference_options();
                    if let Some((is_measurement, id, _)) = options
                        .iter()
                        .find(|(_, _, option_label)| option_label.as_ref() == label.as_ref())
                        .cloned()
                    {
                        if is_measurement {
                            this.tuning_reference_measurement_id = Some(id);
                            this.active_target_ids.clear();
                            let mut visible = Vec::new();
                            if let Some(measurement_id) = &this.tuning_measurement_id {
                                visible.push(measurement_id.clone());
                            }
                            if let Some(reference) = this.tuning_reference_measurement()
                                && !visible.contains(&reference.id)
                            {
                                visible.push(reference.id.clone());
                            }
                            this.visible_measurement_ids = visible;
                        } else {
                            this.tuning_reference_measurement_id = None;
                            this.tuning_target_id = id.clone();
                            this.active_target_ids = vec![id];
                            if let Some(measurement_id) = &this.tuning_measurement_id {
                                this.visible_measurement_ids = vec![measurement_id.clone()];
                            }
                        }
                        this.invalidate_tuning_request();
                        this.persist_traces_or_toast(cx);
                        cx.notify();
                    }
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &this.tuning_smooth_select,
            window,
            |this, _, event: &SelectEvent<Vec<SharedString>>, _, cx| {
                if let SelectEvent::Confirm(Some(label)) = event
                    && let Some(value) =
                        tuning_view::smooth_from_label(label.as_ref(), &this.translator)
                {
                    this.tuning_smooth = value.to_string();
                    this.invalidate_tuning_request();
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe(
            &this.tuning_steps_select,
            |this, _, event: &SelectEvent<Vec<SharedString>>, cx| {
                if let SelectEvent::Confirm(Some(label)) = event
                    && let Some(value) =
                        tuning_view::steps_from_label(label.as_ref(), &this.translator)
                {
                    this.tuning_steps = value;
                    this.invalidate_tuning_request();
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe(
            &this.tuning_fs_select,
            |this, _, event: &SelectEvent<Vec<SharedString>>, cx| {
                if let SelectEvent::Confirm(Some(label)) = event
                    && let Some(value) =
                        tuning_view::fs_from_label(label.as_ref(), &this.translator)
                {
                    this.tuning_fs = value;
                    this.invalidate_tuning_request();
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &this.tuning_bands_input,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    let value = this.tuning_bands_input.read(cx).value();
                    if let Ok(parsed) = value.trim().parse::<usize>() {
                        let max_bands = this.active_caps().num_bands.max(1);
                        let clamped = parsed.clamp(1, max_bands);
                        if clamped != this.tuning_bands {
                            this.tuning_bands = clamped;
                            this.invalidate_tuning_request();
                        }
                        cx.notify();
                    }
                }
                InputEvent::Blur | InputEvent::PressEnter { .. } => {
                    let value = this.tuning_bands.to_string();
                    this.tuning_bands_input.update(cx, |input, cx| {
                        input.set_value(value, window, cx);
                    });
                }
                _ => {}
            },
        ));
        this._slider_subscriptions = slider_subscriptions;
        this._subscriptions = subscriptions;
        window.focus(&this.root_focus, cx);
        let weak = cx.entity().downgrade();
        let keystroke_subscription = {
            let app: &mut App = cx.borrow_mut();
            app.intercept_keystrokes(move |event, window, cx| {
                let handled = weak
                    .update(cx, |this, cx| this.on_global_key(event, window, cx))
                    .unwrap_or(false);
                if handled {
                    cx.stop_propagation();
                }
            })
        };
        this._subscriptions.push(keystroke_subscription);
        if matches!(this.draft_recovery, draft::DraftRecovery::Invalid) {
            let message = this.t("editor:draft.recoverFailed");
            this.show_toast(message, ToastKind::Error, cx);
        }
        if !cx.is_test() {
            #[cfg(not(target_family = "wasm"))]
            {
                this.start_initial_device_scan(window, cx);
                this.start_device_poll(cx);
                this.start_idle_reclaim(cx);
            }
        }
        // gpui-kit's wasm asset source fetches icons on demand and has no
        // completion signal, so the first frame can draw before they arrive.
        // Repaint once after startup; desktop assets are embedded and instant.
        #[cfg(target_family = "wasm")]
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(600))
                .await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
        this.check_update_on_launch(cx);
        this
    }

    fn active_filter(&self) -> &Filter {
        self.peq
            .filters
            .get(self.active_band)
            .unwrap_or(&self.peq.filters[0])
    }

    fn text_input_focused(&self, window: &Window, cx: &App) -> bool {
        let Some(focused) = window.focused(cx) else {
            return false;
        };
        [
            &self.freq_input,
            &self.gain_input,
            &self.q_input,
            &self.preamp_input,
            &self.profile_search_input,
            &self.profile_name_input,
            &self.profile_import_name_input,
            &self.rename_input,
            &self.curves_search_input,
            &self.diag_search_input,
            &self.trace_search_input,
            &self.tuning_bands_input,
        ]
        .iter()
        .any(|input| input.read(cx).focus_handle(cx) == focused)
    }

    fn on_global_key(
        &mut self,
        event: &KeystrokeEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        if key == "escape" {
            if self.confirm_dialog.is_some() {
                self.cancel_confirm(cx);
                return true;
            }
            if self.rename_from.is_some() {
                self.cancel_rename_dialog(cx);
                return true;
            }
            if self.melody_ui.rename_slot.is_some() {
                self.close_melody_rename(cx);
                return true;
            }
            if self.trace_modal_kind.is_some() {
                self.close_trace_modal_for_key(cx);
                return true;
            }
            if self.melody_ui.chooser.is_some() {
                self.close_bank_chooser(cx);
                return true;
            }
            if self.profile_import.is_some() {
                self.close_profile_import(cx);
                return true;
            }
            if self.diagnostics_open {
                self.diagnostics_open = false;
                cx.notify();
                return true;
            }
            if self.device_chooser_open {
                self.device_chooser_open = false;
                self.device_choice = None;
                cx.notify();
                return true;
            }
            if self.draft_popover_open {
                self.draft_popover_open = false;
                cx.notify();
                return true;
            }
            if self.curves_popover_open {
                self.toggle_curves_popover(window, cx);
                return true;
            }
            return false;
        }
        if self.confirm_dialog.is_some() {
            return false;
        }
        if self.rename_from.is_some()
            || self.melody_ui.rename_slot.is_some()
            || self.trace_modal_kind.is_some()
            || self.melody_ui.chooser.is_some()
            || self.profile_import.is_some()
            || self.device_chooser_open
            || self.diagnostics_open
            || self.draft_recovery.is_pending()
            || self.hardware_busy
            || self.tuning_optimizing
        {
            return false;
        }
        let primary = mods.control || mods.platform;
        if !primary {
            return false;
        }
        // A pending numeric draft must be valid and committed before a
        // shortcut snapshots or replaces editor state (TS flushes the
        // spinbutton first; invalid text cancels the action).
        if let Some(field) = self.input_edit
            && matches!(key, "s" | "r" | "enter")
        {
            let text = self.input_text(field, cx);
            if parse_numeric_input(&text).is_none() {
                return true;
            }
            self.input_edit = None;
        }
        let editing_text = self.input_edit.is_some() || self.text_input_focused(window, cx);
        let overlay_open = self.curves_popover_open || self.draft_popover_open;
        if overlay_open && !editing_text && matches!(key, "z" | "y") {
            return true;
        }
        match key {
            "z" if !editing_text => {
                if mods.shift {
                    self.redo(window, cx);
                } else {
                    self.undo(window, cx);
                }
                true
            }
            "y" if !editing_text => {
                self.redo(window, cx);
                true
            }
            "s" => {
                if self.selected_profile_is_saved() && self.is_dirty() {
                    self.save_existing_profile(window, cx);
                } else if self.selected_profile_is_saved() || self.is_dirty() {
                    if self.active_tab != ActiveTab::Profiles {
                        self.select_tab(ActiveTab::Profiles, cx);
                    }
                    if !self.selected_profile_is_saved() && self.is_dirty() {
                        self.save_as_open = true;
                        cx.notify();
                    }
                }
                true
            }
            "r" if mods.shift => {
                self.open_confirm(
                    ConfirmState {
                        title: self.t("editor:reset.title"),
                        message: self.t("editor:reset.description"),
                        confirm_label: self.t("editor:reset.confirm"),
                        cancel_label: self.t("shell:actions.cancel"),
                        danger: true,
                        action: ConfirmAction::ResetEq,
                    },
                    cx,
                );
                true
            }
            "r" => {
                if self.connected && self.sim_hardware_eq() {
                    self.request_sim_pull_from_header(window, cx);
                }
                true
            }
            "enter" if !editing_text => {
                if self.connected && self.sim_hardware_eq() {
                    self.request_sim_push(window, cx);
                }
                true
            }
            _ => false,
        }
    }

    fn t(&self, key: &str) -> SharedString {
        self.translator.t(key)
    }

    fn tr_args(&self, key: &str, args: &[(&str, &str)]) -> SharedString {
        SharedString::from(self.translator.text(key, args))
    }

    fn persist_settings(&mut self, cx: &mut Context<Self>) -> bool {
        if let Err(error) = self.settings.save() {
            eprintln!("glacier-eq-gpui: failed to save settings: {error}");
            let message = self.tr_args("settings:persistence.saveFailed", &[("error", &error)]);
            self.show_toast(message, ToastKind::Error, cx);
            false
        } else {
            true
        }
    }

    fn set_toggle(&mut self, toggle: SettingToggle, checked: bool, cx: &mut Context<Self>) {
        match toggle {
            SettingToggle::AutoPullOnConnect => self.settings.auto_pull_on_connect = checked,
            SettingToggle::VerifyAfterWrite => {
                self.settings.skip_push_verification = !checked;
            }
            SettingToggle::LiveApply => {
                self.settings.live_apply = checked;
                if checked {
                    self.live_apply_diverged = false;
                    self.schedule_live_apply(cx);
                } else if !self.melody_experimental() {
                    if self.compare_held.take().is_some() {
                        self.hardware_busy = false;
                    }
                    self.compare_pending_end = false;
                    self.stop_live_apply();
                }
            }
            SettingToggle::SnapFrequency => {
                self.settings.snap_to_iso_frequencies = checked;
                self.snap_to_iso = checked;
            }
            SettingToggle::FloatingGraphPreview => {
                self.settings.floating_graph_preview = checked;
            }
            SettingToggle::ShowGraph => self.show_graph = checked,
            SettingToggle::DebugAutoDiscard => self.debug_auto_discard = checked,
        }
        if toggle != SettingToggle::ShowGraph && toggle != SettingToggle::DebugAutoDiscard {
            self.persist_settings(cx);
        }
        cx.notify();
    }

    fn set_language_preference(
        &mut self,
        preference: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.translator.set_preference(preference) {
            return;
        }
        self.settings.language = Some(self.translator.preference().to_string());
        self.persist_settings(cx);
        self.rebuild_localized_selects(window, cx);
        cx.notify();
    }

    fn rebuild_localized_selects(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let caps = self.active_caps();
        let filter_items = caps
            .supported_filter_types
            .iter()
            .map(|kind| self.translator.t(filter_type_key(*kind)))
            .collect();
        let selected_filter = self
            .translator
            .t(filter_type_key(self.active_filter().filter_type));
        self.filter_select.update(cx, |select, cx| {
            select.set_items(filter_items, window, cx);
            select.set_selected_value(&selected_filter, window, cx);
        });
        let language_items = language_select_items(&self.translator);
        let language_label = language_label(self.translator.preference(), &self.translator);
        self.language_select.update(cx, |select, cx| {
            select.set_items(language_items, window, cx);
            select.set_selected_value(&language_label, window, cx);
        });
        let theme_items = theme_select_items(&self.translator);
        let theme_label = theme_label(&self.settings.theme, &self.translator);
        self.theme_select.update(cx, |select, cx| {
            select.set_items(theme_items, window, cx);
            select.set_selected_value(&theme_label, window, cx);
        });
        let placeholder_updates = [
            (
                "library:profilesView.searchPlaceholder",
                &self.profile_search_input,
            ),
            (
                "library:profilesView.namePlaceholder",
                &self.profile_name_input,
            ),
            (
                "library:profilesView.namePlaceholder",
                &self.profile_import_name_input,
            ),
            (
                "library:addTraceModal.searchPlaceholder",
                &self.trace_search_input,
            ),
            (
                "editor:diagnostics.searchPlaceholder",
                &self.diag_search_input,
            ),
            ("editor:curves.searchPlaceholder", &self.curves_search_input),
        ];
        for (key, input) in placeholder_updates {
            let placeholder = self.t(key);
            input.update(cx, |input, cx| {
                input.set_placeholder(placeholder, window, cx);
            });
        }
        self.sync_tuning_target_select(window, cx);
        let smooth_items = tuning_view::smooth_select_items(&self.translator);
        let smooth_label = tuning_view::smooth_label(&self.tuning_smooth, &self.translator);
        self.tuning_smooth_select.update(cx, |select, cx| {
            select.set_items(smooth_items, window, cx);
            select.set_selected_value(&smooth_label, window, cx);
        });
        let steps_items = tuning_view::steps_select_items(&self.translator);
        let steps_label = tuning_view::steps_label(self.tuning_steps, &self.translator);
        self.tuning_steps_select.update(cx, |select, cx| {
            select.set_items(steps_items, window, cx);
            select.set_selected_value(&steps_label, window, cx);
        });
        let fs_items = tuning_view::fs_select_items(
            &self.translator,
            self.active_caps().dsp_sample_rate as usize,
        );
        let fs_label = tuning_view::fs_label(self.tuning_fs, &self.translator);
        self.tuning_fs_select.update(cx, |select, cx| {
            select.set_items(fs_items, window, cx);
            select.set_selected_value(&fs_label, window, cx);
        });
        self.rebuild_sim_selects(window, cx);
        self.sync_trace_owner_select(window, cx);
        self.sync_bank_chooser_select(window, cx);
    }

    fn set_theme_preference(
        &mut self,
        preference: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let normalized = theme::normalize_theme(preference);
        if self.settings.theme == normalized {
            return;
        }
        self.settings.theme = normalized.to_string();
        self.persist_settings(cx);
        {
            let app: &mut App = cx.borrow_mut();
            theme::apply(normalized, window.appearance(), app);
        }
        cx.notify();
    }

    fn set_graph_view_mode(&mut self, mode: &str, cx: &mut Context<Self>) {
        if self.settings.graph_view_mode().as_str() == mode {
            return;
        }
        self.settings.graph_view_mode = Some(mode.to_string());
        self.persist_settings(cx);
        self.recompute(cx);
        cx.notify();
    }

    fn select_tab(&mut self, tab: ActiveTab, cx: &mut Context<Self>) {
        match tab {
            ActiveTab::Eq => self.active_tab = ActiveTab::Eq,
            ActiveTab::Profiles => {
                self.active_tab = ActiveTab::Profiles;
                self.reload_profiles(cx);
            }
            ActiveTab::Tuning => {
                self.active_tab = ActiveTab::Tuning;
                if self.tuning_reference_measurement().is_some() {
                    self.active_target_ids.clear();
                } else if !self.tuning_target_id.is_empty() {
                    self.active_target_ids = vec![self.tuning_target_id.clone()];
                }
                let mut visible = Vec::new();
                if let Some(id) = &self.tuning_measurement_id {
                    visible.push(id.clone());
                }
                if let Some(reference) = self.tuning_reference_measurement()
                    && !visible.contains(&reference.id)
                {
                    visible.push(reference.id.clone());
                }
                self.visible_measurement_ids = visible;
            }
            ActiveTab::Device => {
                self.active_tab = ActiveTab::Device;
            }
            ActiveTab::Settings => {
                self.active_tab = ActiveTab::Settings;
                self.settings_section = SettingsSection::General;
            }
        }
        cx.notify();
    }

    fn select_settings_section(&mut self, section: SettingsSection, cx: &mut Context<Self>) {
        if self.settings_section != section {
            self.settings_section = section;
            cx.notify();
        }
    }

    fn refresh_udev_status(&mut self) {
        self.udev_status = settings::udev_status();
    }

    pub(super) fn persist_traces(&mut self) -> Result<(), String> {
        // Every persisted library mutation supersedes an in-flight AutoEQ
        // run (TS invalidates on measurements/targets/active changes).
        self.tuning_request_seq = self.tuning_request_seq.wrapping_add(1);
        if self.traces_save_blocked {
            return Err("the damaged original has no backup and was kept".to_string());
        }
        let traces = crate::traces_persist::PersistedTraces {
            measurements: self.tuning_measurements.clone(),
            visible_measurement_ids: self.visible_measurement_ids.clone(),
            user_targets: self
                .builtin_targets
                .iter()
                .filter(|target| !self.builtin_target_ids.contains(&target.id))
                .cloned()
                .collect(),
            active_target_ids: self.active_target_ids.clone(),
        };
        crate::traces_persist::save(&traces)
    }

    pub(super) fn persist_traces_or_toast(&mut self, cx: &mut Context<Self>) {
        if let Err(error) = self.persist_traces() {
            let message = self.tr_args(
                "library:traces.saveFailed",
                &[("key", "traces"), ("error", &error)],
            );
            self.show_toast(message, ToastKind::Error, cx);
        }
    }

    /// TS starPrompt parity: after 3 successful user-initiated writes to
    /// real hardware, show a one-time persistent toast linking to the repo.
    /// The persisted counter increments before asking; if saving it fails
    /// we never ask (we could not keep the promise).
    fn note_saved_to_dac(&mut self, cx: &mut Context<Self>) {
        const KEY: &str = "glacier-star-prompt";
        let saves = self
            .settings
            .extra
            .get(KEY)
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0);
        if saves >= 3 {
            return;
        }
        let previous = self.settings.extra.get(KEY).cloned();
        self.settings
            .extra
            .insert(KEY.to_string(), serde_json::json!(saves + 1));
        if !self.persist_settings(cx) {
            match previous {
                Some(value) => {
                    self.settings.extra.insert(KEY.to_string(), value);
                }
                None => {
                    self.settings.extra.remove(KEY);
                }
            }
            return;
        }
        if saves + 1 < 3 {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(4_500))
                .await;
            let _ = this.update(cx, |this, cx| {
                this.toast_seq = this.toast_seq.wrapping_add(1);
                let id = this.toast_seq;
                this.toast = Some(ToastState {
                    id,
                    message: this.t("shell:starPrompt.message"),
                    kind: ToastKind::Info,
                    action: Some((
                        this.t("shell:starPrompt.action"),
                        "https://github.com/Bukutsu/glacier-eq".to_string(),
                    )),
                });
                cx.notify();
            });
        })
        .detach();
    }

    fn begin_op_progress(
        &mut self,
        cx: &mut Context<Self>,
    ) -> std::sync::Arc<crate::hardware::OpProgress> {
        let progress = std::sync::Arc::new(crate::hardware::OpProgress::new());
        self.op_progress = Some(progress.clone());
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                let snapshot = this.read_with(cx, |this, _| {
                    this.op_progress.as_ref().map(|shared| shared.snapshot())
                });
                let Ok(Some((message, fraction))) = snapshot else {
                    break;
                };
                let _ = this.update(cx, |this, cx| {
                    let localized = this.localize_op_progress(&message);
                    let next = (localized, fraction);
                    if this.op_progress_text.as_ref() != Some(&next) {
                        this.op_progress_text = Some(next);
                        cx.notify();
                    }
                });
            }
        })
        .detach();
        progress
    }

    fn end_op_progress(
        &mut self,
        progress: &std::sync::Arc<crate::hardware::OpProgress>,
        cx: &mut Context<Self>,
    ) {
        if self
            .op_progress
            .as_ref()
            .is_some_and(|current| std::sync::Arc::ptr_eq(current, progress))
        {
            self.op_progress = None;
            self.op_progress_text = None;
            cx.notify();
        }
    }

    fn localize_op_progress(&self, message: &str) -> String {
        match message {
            "Preparing EQ read…" => self.t("device:pullEq.preparingEqRead").to_string(),
            "Reading device preamp…" => self.t("device:pullEq.readingDevicePreamp").to_string(),
            "Read complete" => self.t("device:pullEq.readComplete").to_string(),
            "Preparing EQ write…" => self.t("device:pushEq.preparingEqWrite").to_string(),
            "Writing preamp…" => self.t("device:pushEq.writingPreamp").to_string(),
            "Saving EQ to DAC…" => self.t("device:pushEq.savingEqToDac").to_string(),
            "Saving EQ to DAC (restart expected)…" => {
                self.t("device:progress.savingRestarting").to_string()
            }
            "Write complete" => self.t("device:pushEq.writeComplete").to_string(),
            "Temporary EQ applied" => self
                .t("device:applyProfileToRam.temporaryEqApplied")
                .to_string(),
            _ => {
                let band = |prefix: &str, key: &str| -> Option<String> {
                    let rest = message.strip_prefix(prefix)?;
                    let (index, total) = rest.trim().split_once('/')?;
                    Some(
                        self.tr_args(
                            key,
                            &[
                                ("index", index.trim()),
                                ("total", total.trim().trim_end_matches('…')),
                            ],
                        )
                        .to_string(),
                    )
                };
                band("Reading band ", "device:progress.readingBand")
                    .or_else(|| band("Writing band ", "device:progress.writingBand"))
                    .unwrap_or_else(|| message.to_string())
            }
        }
    }

    pub(super) fn show_toast(
        &mut self,
        message: SharedString,
        kind: ToastKind,
        cx: &mut Context<Self>,
    ) {
        self.toast_seq = self.toast_seq.wrapping_add(1);
        let id = self.toast_seq;
        self.toast = Some(ToastState {
            id,
            message,
            kind,
            action: None,
        });
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(5)).await;
            let _ = this.update(cx, |this, cx| {
                if this.toast.as_ref().is_some_and(|toast| toast.id == id) {
                    this.toast = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn dismiss_toast(&mut self, cx: &mut Context<Self>) {
        if self.toast.take().is_some() {
            cx.notify();
        }
    }

    fn render_toast(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(toast) = &self.toast else {
            return div().into_any_element();
        };
        let (icon, icon_color) = match toast.kind {
            ToastKind::Error => (AssetIcon::CircleAlert, design::destructive_foreground()),
            ToastKind::Success => (AssetIcon::Check, design::ring()),
            ToastKind::Info => (AssetIcon::Info, design::ring()),
        };
        let action_element = toast.action.clone().map_or_else(
            || div().into_any_element(),
            |(label, url)| {
                Button::new("toast-action")
                    .ghost()
                    .h(px(28.))
                    .px(px(8.))
                    .rounded(px(6.))
                    .flex_none()
                    .accessibility_label(label.clone())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.open_url(&url);
                        this.dismiss_toast(cx);
                    }))
                    .child(
                        div()
                            .text_size(px(TYPE_LABEL))
                            .font_medium()
                            .text_color(design::text())
                            .child(label),
                    )
                    .into_any_element()
            },
        );
        let role = if toast.kind == ToastKind::Error {
            Role::Alert
        } else {
            Role::Status
        };
        let dismiss_label = self.t("shell:feedback.dismiss");
        div()
            .id("toast")
            .role(role)
            .aria_label(toast.message.clone())
            .absolute()
            .right(px(24.))
            .bottom(px(24.))
            .w(px(420.))
            .max_w(px(420.))
            .flex()
            .items_center()
            .gap(px(12.))
            .rounded(px(10.))
            .border_1()
            .border_color(design::border())
            .bg(design::popover())
            .px(px(16.))
            .py(px(14.))
            .shadow_lg()
            .child(
                Icon::new(icon)
                    .with_size(px(18.))
                    .flex_none()
                    .text_color(icon_color),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .text_size(px(TYPE_LABEL))
                    .line_height(relative(1.5))
                    .text_color(design::popover_foreground())
                    .child(toast.message.clone()),
            )
            .child(action_element)
            .child(
                Button::new("toast-dismiss")
                    .ghost()
                    .h(px(28.))
                    .w(px(28.))
                    .p(px(0.))
                    .flex_none()
                    .rounded(px(6.))
                    .accessibility_label(dismiss_label)
                    .on_click(cx.listener(|this, _, _, cx| this.dismiss_toast(cx)))
                    .child(
                        Icon::new(AssetIcon::X)
                            .with_size(px(14.))
                            .text_color(design::muted()),
                    ),
            )
            .into_any_element()
    }

    fn open_confirm(&mut self, state: ConfirmState, cx: &mut Context<Self>) {
        self.pause_live_apply_for_operation();
        self.confirm_binding = Some(ConfirmBinding {
            selected_device: self.selected_device.clone(),
            identity: self.selected_real_identity(),
            generation: self.connection_generation,
            connected: self.connected,
        });
        self.confirm_dialog = Some(state);
        cx.notify();
    }

    fn cancel_confirm(&mut self, cx: &mut Context<Self>) {
        if self.confirm_dialog.take().is_some() {
            self.confirm_binding = None;
            self.schedule_live_apply(cx);
            cx.notify();
        }
    }

    fn confirm_binding_matches(&self, binding: &ConfirmBinding) -> bool {
        if !self.connected || !binding.connected || self.connection_generation != binding.generation
        {
            return false;
        }
        if let Some(identity) = &binding.identity {
            self.selected_real_identity().as_ref() == Some(identity)
        } else {
            self.selected_real_identity().is_none()
                && self.selected_device == binding.selected_device
                && self.is_simulated_selected()
        }
    }

    fn confirm_needs_device(action: &ConfirmAction) -> bool {
        matches!(
            action,
            ConfirmAction::SimPull
                | ConfirmAction::SimPush
                | ConfirmAction::PushToBank { .. }
                | ConfirmAction::SaveEditorToBank { .. }
                | ConfirmAction::MelodyBankSwitch(_)
                | ConfirmAction::MelodyPreset(_)
                | ConfirmAction::CayinControl { .. }
                | ConfirmAction::Ja11Control { .. }
                | ConfirmAction::SimResetEq
                | ConfirmAction::SimResetControls
                | ConfirmAction::SimFactoryReset
                | ConfirmAction::UseProfileOnDac(_)
                | ConfirmAction::ApplyProfileToRam { .. }
        )
    }

    fn confirm_action(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(state) = self.confirm_dialog.take() else {
            return;
        };
        let binding = self.confirm_binding.take();
        if Self::confirm_needs_device(&state.action)
            && !binding
                .as_ref()
                .is_some_and(|binding| self.confirm_binding_matches(binding))
        {
            let message = self.t("device:useDeviceSession.deviceDisconnected");
            self.show_toast(message, ToastKind::Error, cx);
            cx.notify();
            return;
        }
        match state.action {
            ConfirmAction::UdevInstall => self.install_udev_clicked(window, cx),
            ConfirmAction::UdevRemove => self.remove_udev_clicked(window, cx),
            ConfirmAction::DeleteProfile(name) => {
                self.delete_profile_confirmed(&name, window, cx);
            }
            ConfirmAction::ResetEq => self.reset_eq_confirmed(window, cx),
            ConfirmAction::LoadProfile(name) => {
                self.load_profile_confirmed(&name, window, cx);
            }
            ConfirmAction::UseProfileOnDac(name) => {
                self.load_profile_confirmed(&name, window, cx);
                self.request_sim_push(window, cx);
            }
            ConfirmAction::ApplyProfileToRam { name, data } => {
                self.apply_profile_to_ram(name, data, window, cx);
            }
            ConfirmAction::RunAutoEq => self.generate_autoeq(window, cx),
            ConfirmAction::OverwriteProfile => self.save_new_profile_confirmed(window, cx),
            ConfirmAction::ImportOverwriteProfile => {
                self.apply_profile_import_confirmed(window, cx);
            }
            ConfirmAction::SimPull => self.apply_pull_sim(window, cx),
            ConfirmAction::SimPush => self.apply_push_sim(window, cx),
            ConfirmAction::PushToBank { slot, melody } => {
                self.apply_push_to_bank(self.peq.clone(), slot, melody, false, window, cx);
            }
            ConfirmAction::SaveEditorToBank { slot, melody } => {
                self.apply_push_to_bank(self.peq.clone(), slot, melody, true, window, cx);
            }
            ConfirmAction::MelodyBankSwitch(slot) => {
                self.perform_melody_bank_switch(slot, window, cx);
            }
            ConfirmAction::MelodyPreset(preset) => self.perform_melody_preset(preset, cx),
            ConfirmAction::CayinControl { control, target } => {
                self.apply_cayin_control(&control, target, window, cx);
            }
            ConfirmAction::Ja11Control { key, target } => {
                self.apply_ja11_control(&key, target, cx);
            }
            ConfirmAction::ClearTraceCache => self.clear_online_cache(window, cx),
            ConfirmAction::InstallUpdate => self.install_downloaded_update(cx),
            ConfirmAction::SimResetEq => self.apply_sim_reset_eq(window, cx),
            ConfirmAction::SimResetControls => self.apply_sim_reset_controls(window, cx),
            ConfirmAction::SimFactoryReset => self.apply_sim_factory_reset(window, cx),
            ConfirmAction::SwitchPreview(path) => self.connect_preview(&path, window, cx),
            ConfirmAction::ConnectReal(path) => self.connect_real(&path, window, cx),
        }
        cx.notify();
    }

    fn render_confirm_dialog(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(state) = &self.confirm_dialog else {
            return div().into_any_element();
        };
        let title = state.title.clone();
        let message = state.message.clone();
        let confirm_label = state.confirm_label.clone();
        let cancel_label = state.cancel_label.clone();
        let danger = state.danger;
        let close_label = self.tr_args("shell:actions.close", &[("title", &title)]);
        let mut confirm_button = Button::new("confirm-action")
            .h(px(36.))
            .px(px(12.))
            .rounded(px(6.))
            .accessibility_label(confirm_label.clone())
            .on_click(cx.listener(|this, _, window, cx| this.confirm_action(window, cx)))
            .child(confirm_label);
        confirm_button = if danger {
            confirm_button.danger()
        } else {
            confirm_button.primary()
        };
        div()
            .id("modal-backdrop")
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .right(px(0.))
            .bottom(px(0.))
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x00000073))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.cancel_confirm(cx)),
            )
            .child(
                v_flex()
                    .focus_trap("confirm-modal", &self.confirm_focus)
                    .role(Role::AlertDialog)
                    .aria_label(title.clone())
                    .w(px(480.))
                    .max_w(px(480.))
                    .max_h(relative(0.85))
                    .overflow_hidden()
                    .rounded(px(10.))
                    .border_1()
                    .border_color(design::border())
                    .bg(design::popover())
                    .shadow_lg()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap(px(16.))
                            .pt(px(24.))
                            .pb(px(12.))
                            .px(px(24.))
                            .child(
                                div()
                                    .text_size(px(TYPE_BODY))
                                    .font_semibold()
                                    .line_height(relative(1.4))
                                    .text_color(design::text())
                                    .child(title),
                            )
                            .child(
                                Button::new("confirm-close")
                                    .ghost()
                                    .h(px(36.))
                                    .w(px(36.))
                                    .p(px(0.))
                                    .rounded(px(6.))
                                    .accessibility_label(close_label)
                                    .on_click(cx.listener(|this, _, _, cx| this.cancel_confirm(cx)))
                                    .child(
                                        Icon::new(AssetIcon::X)
                                            .with_size(px(16.))
                                            .text_color(design::muted()),
                                    ),
                            ),
                    )
                    .child(
                        design::v_scroll("confirm-scroll")
                            .flex_1()
                            .min_h(px(0.))
                            .child(
                                v_flex()
                                    .w_full()
                                    .pt(px(12.))
                                    .px(px(24.))
                                    .pb(px(24.))
                                    .gap(px(16.))
                                    .child(
                                        div()
                                            .text_size(px(TYPE_LABEL))
                                            .line_height(relative(1.6))
                                            .text_color(design::muted())
                                            .child(message),
                                    )
                                    .child(
                                        h_flex()
                                            .w_full()
                                            .items_center()
                                            .justify_end()
                                            .gap(px(8.))
                                            .child(
                                                Button::new("confirm-cancel")
                                                    .secondary()
                                                    .h(px(36.))
                                                    .px(px(12.))
                                                    .rounded(px(6.))
                                                    .accessibility_label(cancel_label.clone())
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.cancel_confirm(cx)
                                                    }))
                                                    .child(cancel_label),
                                            )
                                            .child(confirm_button),
                                    ),
                            ),
                    ),
            )
            .into_any_element()
    }

    fn request_udev_install(&mut self, cx: &mut Context<Self>) {
        let update = self.udev_status.installed;
        let title = if update {
            self.t("settings:permissions.updateTitle")
        } else {
            self.t("settings:permissions.installTitle")
        };
        let confirm_label = if update {
            self.t("settings:common.update")
        } else {
            self.t("settings:common.install")
        };
        self.open_confirm(
            ConfirmState {
                title,
                message: self.t("settings:permissions.installExplanation"),
                confirm_label,
                cancel_label: self.t("settings:common.cancel"),
                danger: false,
                action: ConfirmAction::UdevInstall,
            },
            cx,
        );
    }

    fn request_udev_remove(&mut self, cx: &mut Context<Self>) {
        if self.udev_status.package_managed
            && self.udev_status.dest_path == "/usr/lib/udev/rules.d/69-glacier-eq.rules"
        {
            self.udev_note = Some(
                self.t("settings:permissions.packageManagedHelp")
                    .to_string(),
            );
            cx.notify();
            return;
        }
        let path = self.udev_status.dest_path.clone();
        self.open_confirm(
            ConfirmState {
                title: self.t("settings:permissions.removeTitle"),
                message: self.tr_args("settings:permissions.removeExplanation", &[("path", &path)]),
                confirm_label: self.t("settings:common.remove"),
                cancel_label: self.t("settings:common.cancel"),
                danger: true,
                action: ConfirmAction::UdevRemove,
            },
            cx,
        );
    }

    fn install_udev_clicked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.hardware_busy {
            return;
        }
        self.run_hardware_task(
            window,
            cx,
            move || async move { settings::install_udev_rules() },
            |this, result, window, cx| {
                this.refresh_udev_status();
                this.udev_note = Some(match result {
                    Ok(()) => {
                        let message = this.t("settings:permissions.installed");
                        this.show_toast(message.clone(), ToastKind::Success, cx);
                        this.start_initial_device_scan(window, cx);
                        message.to_string()
                    }
                    Err(error) => {
                        let message = this
                            .tr_args("settings:permissions.installFailed", &[("error", &error)]);
                        this.show_toast(message.clone(), ToastKind::Error, cx);
                        message.to_string()
                    }
                });
            },
        );
    }

    fn remove_udev_clicked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.hardware_busy {
            return;
        }
        if self.udev_status.package_managed
            && self.udev_status.dest_path == "/usr/lib/udev/rules.d/69-glacier-eq.rules"
        {
            self.udev_note = Some(
                self.t("settings:permissions.packageManagedHelp")
                    .to_string(),
            );
            cx.notify();
            return;
        }
        self.run_hardware_task(
            window,
            cx,
            move || async move { settings::uninstall_udev_rules() },
            |this, result, _window, cx| {
                this.refresh_udev_status();
                this.udev_note = Some(match result {
                    Ok(()) => {
                        let message = this.t("settings:permissions.removed");
                        this.show_toast(message.clone(), ToastKind::Success, cx);
                        message.to_string()
                    }
                    Err(error) if error == "PACKAGE_MANAGED" => {
                        let message = this.t("settings:permissions.packageManagedHelp");
                        this.show_toast(message.clone(), ToastKind::Error, cx);
                        message.to_string()
                    }
                    Err(error) => {
                        let message =
                            this.tr_args("settings:permissions.removeFailed", &[("error", &error)]);
                        this.show_toast(message.clone(), ToastKind::Error, cx);
                        message.to_string()
                    }
                });
            },
        );
    }

    fn current_history_entry(&self) -> HistoryEntry {
        let is_saved_preset = self.profiles.iter().any(|profile| {
            profiles_view::profile_identity_key(&profile.name)
                == profiles_view::profile_identity_key(&self.selected_preset)
        });
        HistoryEntry {
            peq: self.peq.clone(),
            preset: self.selected_preset.clone(),
            clean: self.editor_clean_peq.clone(),
            is_saved_preset,
        }
    }

    fn push_undo_snapshot(&mut self) {
        let entry = self.current_history_entry();
        if self.past.last() == Some(&entry) {
            return;
        }
        let sitting_at_redo_base =
            !self.future.is_empty() && self.redo_base.as_ref() == Some(&entry);
        self.past.push(entry);
        if self.past.len() > MAX_HISTORY {
            self.past.remove(0);
        }
        if !sitting_at_redo_base {
            self.future.clear();
            self.redo_base = None;
        }
    }

    fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.draft_pending() {
            return;
        }
        let current = self.current_history_entry();
        let Some(previous) = self
            .past
            .iter()
            .rposition(|snapshot| snapshot != &current)
            .map(|index| {
                let snapshot = self.past.remove(index);
                self.past.truncate(index);
                snapshot
            })
        else {
            return;
        };
        self.future.push(current);
        if self.future.len() > MAX_HISTORY {
            self.future.remove(0);
        }
        self.redo_base = Some(previous.clone());
        self.apply_history_state(previous, window, cx);
    }

    fn redo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.draft_pending() {
            return;
        }
        if self.future.is_empty() {
            return;
        }
        let current = self.current_history_entry();
        if self.redo_base.as_ref() != Some(&current) {
            self.future.clear();
            self.redo_base = None;
            return;
        }
        let Some(next) = self
            .future
            .iter()
            .rposition(|snapshot| snapshot != &current)
            .map(|index| {
                let snapshot = self.future.remove(index);
                self.future.truncate(index);
                snapshot
            })
        else {
            return;
        };
        self.past.push(current);
        if self.past.len() > MAX_HISTORY {
            self.past.remove(0);
        }
        self.redo_base = Some(next.clone());
        self.apply_history_state(next, window, cx);
    }

    fn apply_history_state(
        &mut self,
        entry: HistoryEntry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.peq = entry.peq.clone();
        let preset_exists = !entry.is_saved_preset
            || self.profiles.iter().any(|profile| {
                profiles_view::profile_identity_key(&profile.name)
                    == profiles_view::profile_identity_key(&entry.preset)
            });
        if preset_exists {
            self.selected_preset = entry.preset.clone();
            self.editor_clean_peq = self.normalize_active_peq(&entry.clean);
        } else {
            self.selected_preset = DEFAULT_PROFILE_NAME.to_string();
            if let Some(default_profile) = self.profiles.iter().find(|profile| {
                profiles_view::profile_identity_key(&profile.name)
                    == profiles_view::profile_identity_key(DEFAULT_PROFILE_NAME)
            }) {
                self.editor_clean_peq = self.normalize_active_peq(&default_profile.data);
            }
        }
        let name_value = if entry.is_saved_preset {
            String::new()
        } else {
            entry.preset.clone()
        };
        self.profile_name_input
            .update(cx, |input, cx| input.set_value(name_value, window, cx));
        self.drag = None;
        self.input_edit = None;
        self.slider_gesture = None;
        self.last_wheel = None;
        self.active_band = self
            .active_band
            .min(self.peq.filters.len().saturating_sub(1));
        if !self
            .peq
            .filters
            .get(self.active_band)
            .is_some_and(|filter| filter.enabled)
            && let Some(next) = self.peq.filters.iter().position(|filter| filter.enabled)
        {
            self.active_band = next;
        }
        self.sync_controls_to_active(window, cx);
        self.sync_preamp_controls(window, cx);
        self.recompute(cx);
        cx.notify();
    }

    fn recompute(&mut self, cx: &mut Context<Self>) {
        if self.peq != self.last_recomputed_peq {
            self.last_recomputed_peq = self.peq.clone();
            self.editor_revision = self.editor_revision.wrapping_add(1);
        }
        self.graph_error = None;
        let level = self.settings.graph_view_mode() == "level";
        let sample_rate = self.active_caps().dsp_sample_rate;
        let model = self.active_response_model();
        match compute_response_curve(&self.peq, level, sample_rate, model) {
            Ok(curve) => self.curve = curve,
            Err(error) => {
                self.graph_error = Some(error);
                self.curve.clear();
            }
        }
        match compute_band_responses(&self.peq, sample_rate, model) {
            Ok(curves) => self.band_curves = curves,
            Err(error) => {
                self.graph_error.get_or_insert(error);
                self.band_curves = std::iter::repeat_with(|| None)
                    .take(self.peq.filters.len())
                    .collect();
            }
        }
        if self.drag.is_none() && self.slider_gesture.is_none() {
            self.sync_draft();
        }
        if self.compact
            && self.settings.floating_graph_preview
            && self.show_graph
            && self.active_tab == ActiveTab::Eq
        {
            self.show_floating_graph_preview(cx);
        }
        self.schedule_live_apply(cx);
    }

    fn show_floating_graph_preview(&mut self, cx: &mut Context<Self>) {
        self.floating_preview_seq = self.floating_preview_seq.wrapping_add(1);
        let seq = self.floating_preview_seq;
        self.floating_preview_shown = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1500))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.floating_preview_seq == seq && this.floating_preview_shown {
                    this.floating_preview_shown = false;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn sync_controls_to_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let filter = self.active_filter().clone();
        let label = self.t(filter_type_key(filter.filter_type));
        self.freq_input.update(cx, |input, cx| {
            input.set_value(filter.freq.to_string(), window, cx);
        });
        self.gain_input.update(cx, |input, cx| {
            input.set_value(format!("{:.2}", filter.gain), window, cx);
        });
        self.q_input.update(cx, |input, cx| {
            input.set_value(format!("{:.2}", filter.q), window, cx);
        });
        let q_position = self.q_to_slider_active(filter.q);
        self.freq_slider.update(cx, |slider, cx| {
            slider.set_value(freq_to_slider(filter.freq), window, cx);
        });
        self.gain_slider.update(cx, |slider, cx| {
            slider.set_value(filter.gain as f32, window, cx);
        });
        self.q_slider.update(cx, |slider, cx| {
            slider.set_value(q_position, window, cx);
        });
        self.filter_select.update(cx, |select, cx| {
            select.set_selected_value(&label, window, cx);
        });
    }

    fn sync_preamp_controls(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let gain = self.peq.global_gain;
        self.preamp_input.update(cx, |input, cx| {
            input.set_value(format!("{gain:.2}"), window, cx);
        });
        self.preamp_slider.update(cx, |slider, cx| {
            slider.set_value(gain as f32, window, cx);
        });
    }

    fn set_active_frequency(
        &mut self,
        freq: u16,
        sync_input: bool,
        sync_slider: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.compare_held.is_some() {
            return;
        }
        let freq = clamp_freq(freq as f32);
        if self.peq.filters[self.active_band].freq == freq {
            return;
        }
        self.peq.filters[self.active_band].freq = freq;
        if sync_input {
            self.freq_input.update(cx, |input, cx| {
                input.set_value(freq.to_string(), window, cx);
            });
        }
        if sync_slider {
            self.freq_slider.update(cx, |slider, cx| {
                slider.set_value(freq_to_slider(freq), window, cx);
            });
        }
        self.apply_auto_preamp();
        self.recompute(cx);
        cx.notify();
    }

    fn set_active_gain(
        &mut self,
        gain: f64,
        sync_input: bool,
        sync_slider: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.compare_held.is_some() {
            return;
        }
        let gain = self.clamp_gain_active(gain);
        if (self.peq.filters[self.active_band].gain - gain).abs() < 1e-9 {
            return;
        }
        self.peq.filters[self.active_band].gain = gain;
        if sync_input {
            self.gain_input.update(cx, |input, cx| {
                input.set_value(format!("{gain:.2}"), window, cx);
            });
        }
        if sync_slider {
            self.gain_slider.update(cx, |slider, cx| {
                slider.set_value(gain as f32, window, cx);
            });
        }
        self.apply_auto_preamp();
        self.recompute(cx);
        cx.notify();
    }

    fn set_active_q(
        &mut self,
        q: f64,
        sync_input: bool,
        sync_slider: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.compare_held.is_some() {
            return;
        }
        let q = self.clamp_q_active(q);
        if (self.peq.filters[self.active_band].q - q).abs() < 1e-9 {
            return;
        }
        self.peq.filters[self.active_band].q = q;
        if sync_input {
            self.q_input.update(cx, |input, cx| {
                input.set_value(format!("{q:.2}"), window, cx);
            });
        }
        if sync_slider {
            let q_position = self.q_to_slider_active(q);
            self.q_slider.update(cx, |slider, cx| {
                slider.set_value(q_position, window, cx);
            });
        }
        self.apply_auto_preamp();
        self.recompute(cx);
        cx.notify();
    }

    /// Auto preamp (slider hidden): set global gain to the negative of
    /// the filters-only peak, clamped/snapped by the active caps.
    /// Called from band-mutation sites only, so wholesale loads, pulls,
    /// undo/redo and draft restores keep their stored preamp.
    fn apply_auto_preamp(&mut self) {
        if self.show_preamp {
            return;
        }
        let mut probe = self.peq.clone();
        probe.global_gain = 0.0;
        // Headroom needs the absolute DSP response: the Shape display curve
        // is normalized at 1 kHz, which would hide a boost centered there.
        let level = true;
        let sample_rate = self.active_caps().dsp_sample_rate;
        let model = self.active_response_model();
        let Ok(curve) = compute_response_curve(&probe, level, sample_rate, model) else {
            return;
        };
        let Some(peak) = curve.iter().map(|point| point.1).reduce(f32::max) else {
            return;
        };
        if !peak.is_finite() {
            return;
        }
        let mut target = self.peq.clone();
        target.global_gain = -f64::from(peak);
        self.peq.global_gain = self.normalize_active_peq(&target).global_gain;
    }

    fn set_preamp_gain(
        &mut self,
        gain: f64,
        sync_input: bool,
        sync_slider: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.compare_held.is_some() {
            return;
        }
        let gain = self.clamp_preamp_active(gain);
        if (self.peq.global_gain - gain).abs() < 1e-9 {
            return;
        }
        self.peq.global_gain = gain;
        if sync_input {
            self.preamp_input.update(cx, |input, cx| {
                input.set_value(format!("{:.2}", normalize_zero(gain)), window, cx);
            });
        }
        if sync_slider {
            self.preamp_slider.update(cx, |slider, cx| {
                slider.set_value(gain as f32, window, cx);
            });
        }
        self.recompute(cx);
        cx.notify();
    }

    fn input_text(&self, field: NumField, cx: &App) -> SharedString {
        match field {
            NumField::Frequency => self.freq_input.read(cx).value(),
            NumField::Gain => self.gain_input.read(cx).value(),
            NumField::Q => self.q_input.read(cx).value(),
            NumField::Preamp => self.preamp_input.read(cx).value(),
        }
    }

    fn on_input_event(
        &mut self,
        field: NumField,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.draft_pending() {
            return;
        }
        match event {
            InputEvent::Change => {
                let text = self.input_text(field, cx);
                let Some(parsed) = parse_numeric_input(&text) else {
                    return;
                };
                if self.input_edit != Some(field) {
                    self.input_edit = Some(field);
                    self.push_undo_snapshot();
                }
                match field {
                    NumField::Frequency => {
                        if !(MIN_FREQ as f64..=MAX_FREQ as f64).contains(&parsed) {
                            return;
                        }
                        self.set_active_frequency(parsed as u16, false, true, window, cx);
                    }
                    NumField::Gain => {
                        let (min, max) = self.band_gain_range();
                        if !(min..=max).contains(&parsed) {
                            return;
                        }
                        self.set_active_gain(parsed, false, true, window, cx);
                    }
                    NumField::Q => {
                        let (min, max) = self.q_range();
                        if !(min..=max).contains(&parsed) {
                            return;
                        }
                        self.set_active_q(parsed, false, true, window, cx);
                    }
                    NumField::Preamp => {
                        let (min, max) = self.preamp_range();
                        if !(min..=max).contains(&parsed) {
                            return;
                        }
                        self.set_preamp_gain(parsed, false, true, window, cx);
                    }
                }
            }
            InputEvent::Blur | InputEvent::PressEnter { .. } => {
                self.input_edit = None;
                self.sync_controls_to_active(window, cx);
                self.sync_preamp_controls(window, cx);
                cx.notify();
            }
            InputEvent::Focus => {
                if self.input_edit != Some(field) {
                    self.input_edit = Some(field);
                    self.push_undo_snapshot();
                }
            }
        }
    }

    fn on_slider_event(
        &mut self,
        field: NumField,
        event: &SliderEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.draft_pending() {
            return;
        }
        match event {
            SliderEvent::Change(value) => {
                if self.slider_gesture != Some(field) {
                    self.slider_gesture = Some(field);
                    self.push_undo_snapshot();
                }
                self.on_slider_change(field, value.start(), window, cx);
            }
            SliderEvent::Release(_) => {
                if self.slider_gesture == Some(field) {
                    self.slider_gesture = None;
                }
                self.sync_draft();
            }
        }
    }

    fn on_slider_change(
        &mut self,
        field: NumField,
        value: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match field {
            NumField::Frequency => {
                let freq = constrain_freq(slider_to_freq(value) as f64, self.snap_to_iso);
                self.set_active_frequency(freq, true, false, window, cx);
            }
            NumField::Gain => {
                let gain = round2(((value as f64) * 10.0).round() / 10.0);
                self.set_active_gain(gain, true, false, window, cx);
            }
            NumField::Q => {
                let q = self.slider_to_q_active(value);
                self.set_active_q(q, true, false, window, cx);
            }
            NumField::Preamp => {
                let gain = ((value as f64) / 0.05).round() * 0.05;
                self.set_preamp_gain(gain, true, false, window, cx);
            }
        }
    }

    fn step_field(
        &mut self,
        field: NumField,
        direction: i8,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.draft_pending() {
            return;
        }
        let dir = f64::from(direction);
        match field {
            NumField::Frequency => {
                let current = self.active_filter().freq;
                let next = next_frequency(current, direction, self.snap_to_iso);
                if next != current {
                    self.push_undo_snapshot();
                    self.set_active_frequency(next, true, true, window, cx);
                }
            }
            NumField::Gain => {
                let current = self.active_filter().gain;
                let next = round2(self.clamp_gain_active(current + dir * 0.1));
                if (next - current).abs() > 1e-9 {
                    self.push_undo_snapshot();
                    self.set_active_gain(next, true, true, window, cx);
                }
            }
            NumField::Q => {
                let current = self.active_filter().q;
                let next = round2(self.clamp_q_active(current + dir * 0.05));
                if (next - current).abs() > 1e-9 {
                    self.push_undo_snapshot();
                    self.set_active_q(next, true, true, window, cx);
                }
            }
            NumField::Preamp => {
                let current = self.peq.global_gain;
                let next = round2(self.clamp_preamp_active(current + dir * 0.05));
                if (next - current).abs() > 1e-9 {
                    self.push_undo_snapshot();
                    self.set_preamp_gain(next, true, true, window, cx);
                }
            }
        }
    }

    fn set_active_filter_type(&mut self, kind: FilterType, cx: &mut Context<Self>) {
        if self.compare_held.is_some() {
            return;
        }
        if self.draft_pending() {
            return;
        }
        if self.peq.filters[self.active_band].filter_type == kind {
            return;
        }
        self.push_undo_snapshot();
        self.peq.filters[self.active_band].filter_type = kind;
        self.apply_auto_preamp();
        self.recompute(cx);
        cx.notify();
    }

    fn select_band(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.peq.filters.len() || !self.peq.filters[index].enabled {
            return;
        }
        if index == self.active_band {
            return;
        }
        self.active_band = index;
        self.drag = None;
        self.sync_controls_to_active(window, cx);
        cx.notify();
    }

    fn remove_active_band(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.compare_held.is_some() {
            return;
        }
        if self.draft_pending() {
            return;
        }
        if !self.peq.filters[self.active_band].enabled {
            return;
        }
        self.push_undo_snapshot();
        self.peq.filters[self.active_band].enabled = false;
        if let Some(next) = self.peq.filters.iter().position(|filter| filter.enabled) {
            self.active_band = next;
        }
        self.drag = None;
        self.input_edit = None;
        self.slider_gesture = None;
        self.sync_controls_to_active(window, cx);
        self.apply_auto_preamp();
        self.recompute(cx);
        cx.notify();
    }

    fn add_band(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.compare_held.is_some() {
            return;
        }
        if self.draft_pending() {
            return;
        }
        let Some(index) = self.peq.filters.iter().position(|filter| !filter.enabled) else {
            return;
        };
        self.push_undo_snapshot();
        let num_bands = self.peq.filters.len();
        let filter = &mut self.peq.filters[index];
        filter.enabled = true;
        if filter.gain == 0.0 {
            filter.freq = default_band_freq(index, num_bands);
        }
        self.active_band = index;
        self.drag = None;
        self.input_edit = None;
        self.slider_gesture = None;
        self.sync_controls_to_active(window, cx);
        self.apply_auto_preamp();
        self.recompute(cx);
        cx.notify();
    }

    fn toggle_bands_collapsed(&mut self, cx: &mut Context<Self>) {
        self.collapsed_bands = !self.collapsed_bands;
        cx.notify();
    }

    fn on_graph_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.draft_pending() {
            return;
        }
        if self.compare_held.is_some() {
            return;
        }
        window.focus(&self.graph_focus, cx);
        let bounds = self.graph_bounds.get();
        let Some(index) = graph::hit_test_band(event.position, bounds, &self.peq) else {
            self.drag = None;
            return;
        };
        let filter = self.peq.filters[index].clone();
        if self.active_band != index {
            self.active_band = index;
            self.sync_controls_to_active(window, cx);
        }
        self.drag = Some(DragGesture {
            index,
            start_pos: event.position,
            ref_pos: event.position,
            base_freq: filter.freq,
            base_gain: filter.gain,
            base_q: filter.q,
            shift: event.modifiers.shift,
            dragging: false,
            current: filter,
        });
        cx.notify();
    }

    fn update_graph_hover(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        if self.compare_held.is_some() {
            return;
        }
        let bounds = self.graph_bounds.get();
        let next = graph::hit_test_band(position, bounds, &self.peq).map(|index| (index, position));
        if next != self.graph_hover {
            self.graph_hover = next;
            cx.notify();
        }
    }

    fn graph_hover_chip(&self, _cx: &mut Context<Self>) -> AnyElement {
        let Some((index, position)) = self.graph_hover else {
            return div().into_any_element();
        };
        let Some(filter) = self.peq.filters.get(index) else {
            return div().into_any_element();
        };
        let bounds = self.graph_bounds.get();
        let value = format!(
            "{} Hz, {:+.1} dB, Q {:.2}",
            filter.freq, filter.gain, filter.q
        );
        let text = self.tr_args(
            "editor:graph.bandTooltip",
            &[("number", &(index + 1).to_string()), ("value", &value)],
        );
        let rel_x = position.x - bounds.origin.x + px(12.);
        let rel_y = position.y - bounds.origin.y + px(12.);
        let x = rel_x.min((bounds.size.width - px(288.)).max(px(0.)));
        let y = rel_y.min((bounds.size.height - px(72.)).max(px(0.)));
        div()
            .absolute()
            .left(x)
            .top(y)
            .max_w(px(280.))
            .px(px(8.))
            .py(px(4.))
            .rounded(px(6.))
            .border_1()
            .border_color(design::border())
            .bg(design::popover())
            .child(
                div()
                    .text_size(px(TYPE_CAPTION))
                    .line_height(relative(1.4))
                    .text_color(design::text())
                    .child(text),
            )
            .into_any_element()
    }

    fn on_graph_drag_move(
        &mut self,
        position: Point<Pixels>,
        pressed_left: bool,
        shift: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mut gesture) = self.drag.take() else {
            return;
        };
        if !pressed_left {
            self.sync_draft();
            cx.notify();
            return;
        }
        if !gesture.dragging {
            let dx = (position.x - gesture.start_pos.x).as_f32();
            let dy = (position.y - gesture.start_pos.y).as_f32();
            if (dx * dx + dy * dy).sqrt() < DRAG_THRESHOLD_PX {
                self.drag = Some(gesture);
                return;
            }
            gesture.dragging = true;
            self.push_undo_snapshot();
        }
        if shift != gesture.shift {
            gesture.shift = shift;
            gesture.ref_pos = position;
            gesture.base_q = gesture.current.q;
            gesture.base_freq = gesture.current.freq;
            gesture.base_gain = gesture.current.gain;
            self.drag = Some(gesture);
            return;
        }
        let bounds = self.graph_bounds.get();
        if bounds.size.width <= px(0.0) || bounds.size.height <= px(0.0) {
            self.drag = Some(gesture);
            return;
        }
        let width = bounds.size.width.as_f32();
        let height = bounds.size.height.as_f32();
        let mut next = gesture.current.clone();
        if gesture.shift {
            let dy = (gesture.ref_pos.y - position.y).as_f32();
            next.q =
                round2(self.clamp_q_active(gesture.base_q * 2_f64.powf(f64::from(dy) / 100.0)));
        } else {
            let dx = (position.x - gesture.ref_pos.x).as_f32();
            let dy = (position.y - gesture.ref_pos.y).as_f32();
            let base_x = width * freq_to_norm(gesture.base_freq as f32);
            let raw_freq = f64::from(norm_to_freq((base_x + dx) / width));
            next.freq = constrain_freq(raw_freq, self.snap_to_iso);
            let base_y = height * db_to_norm(gesture.base_gain as f32);
            let gain = f64::from(norm_to_db((base_y + dy) / height));
            next.gain = round2(self.clamp_gain_active(gain));
        }
        if next.freq == gesture.current.freq
            && (next.gain - gesture.current.gain).abs() < 1e-9
            && (next.q - gesture.current.q).abs() < 1e-9
        {
            self.drag = Some(gesture);
            return;
        }
        gesture.current = next.clone();
        self.peq.filters[gesture.index] = next;
        self.active_band = gesture.index;
        // Restore the gesture before recompute so its draft-sync guard
        // sees an active drag and defers the file write until release.
        self.drag = Some(gesture);
        self.sync_controls_to_active(window, cx);
        self.apply_auto_preamp();
        self.recompute(cx);
        cx.notify();
    }

    fn on_graph_scroll(
        &mut self,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.draft_pending() {
            return;
        }
        if self.compare_held.is_some() {
            return;
        }
        let bounds = self.graph_bounds.get();
        let Some(index) = graph::hit_test_band(event.position, bounds, &self.peq) else {
            return;
        };
        let (dx, dy) = match &event.delta {
            ScrollDelta::Pixels(delta) => (delta.x.as_f32(), delta.y.as_f32()),
            ScrollDelta::Lines(delta) => (delta.x, delta.y),
        };
        let delta = if dy != 0.0 { dy } else { dx };
        if delta == 0.0 {
            return;
        }
        window.prevent_default();
        cx.stop_propagation();
        if self.active_band != index {
            self.active_band = index;
            self.sync_controls_to_active(window, cx);
        }
        let filter = self.peq.filters[index].clone();
        // GPUI wheel-up is positive; the TS WheelEvent treats negative as up.
        let direction = if delta > 0.0 { 1.0 } else { -1.0 };
        let mut next = filter.clone();
        if event.modifiers.shift {
            next.q = round2(self.clamp_q_active(filter.q * 2_f64.powf(direction / 12.0)));
        } else {
            next.gain = round2(self.clamp_gain_active(filter.gain + direction * 0.1));
        }
        if next.freq == filter.freq
            && (next.gain - filter.gain).abs() < 1e-9
            && (next.q - filter.q).abs() < 1e-9
        {
            return;
        }
        let now = Instant::now();
        let coalesced = matches!(
            self.last_wheel,
            Some((last_index, last_time))
                if last_index == index
                    && now.duration_since(last_time) < Duration::from_millis(WHEEL_GESTURE_MS)
        );
        if !coalesced {
            self.push_undo_snapshot();
        }
        self.last_wheel = Some((index, now));
        self.peq.filters[index] = next;
        self.sync_controls_to_active(window, cx);
        self.apply_auto_preamp();
        self.recompute(cx);
        cx.notify();
    }

    fn on_graph_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.draft_pending() {
            return;
        }
        let key = event.keystroke.key.as_str();
        if !matches!(key, "left" | "right" | "up" | "down") {
            return;
        }
        window.prevent_default();
        if !self
            .peq
            .filters
            .get(self.active_band)
            .is_some_and(|filter| filter.enabled)
        {
            return;
        }
        let shift = event.keystroke.modifiers.shift;
        if !event.is_held {
            self.push_undo_snapshot();
        }
        match key {
            "left" | "right" => {
                let direction = if key == "left" { -1 } else { 1 };
                let current = self.active_filter().freq;
                let next = keyboard_step_frequency(current, direction, self.snap_to_iso);
                if next != current {
                    self.set_active_frequency(next, true, true, window, cx);
                }
            }
            "up" | "down" => {
                let delta = if shift { 1.0 } else { 0.1 } * if key == "up" { 1.0 } else { -1.0 };
                let current = self.active_filter().gain;
                let next = round2(self.clamp_gain_active(current + delta));
                if (next - current).abs() > 1e-9 {
                    self.set_active_gain(next, true, true, window, cx);
                }
            }
            _ => {}
        }
    }

    fn settings_section_label(&self, section: SettingsSection) -> SharedString {
        match section {
            SettingsSection::General => self.t("settings:sections.general"),
            SettingsSection::Appearance => self.t("settings:sections.appearance"),
            SettingsSection::Diagnostics => self.t("settings:sections.diagnostics"),
            SettingsSection::About => self.t("shell:sections.about.label"),
        }
    }

    fn settings_section_title(&self, section: SettingsSection) -> SharedString {
        match section {
            SettingsSection::General => self.t("settings:sections.generalTitle"),
            SettingsSection::Appearance => self.t("settings:sections.appearanceTitle"),
            SettingsSection::Diagnostics => self.t("settings:sections.diagnosticsTitle"),
            SettingsSection::About => self.t("settings:sections.about"),
        }
    }

    fn settings_section_icon(section: SettingsSection) -> AssetIcon {
        match section {
            SettingsSection::General => AssetIcon::Settings,
            SettingsSection::Appearance => AssetIcon::Palette,
            SettingsSection::Diagnostics => AssetIcon::Bug,
            SettingsSection::About => AssetIcon::Info,
        }
    }

    fn render_settings_header(&self, cx: &mut Context<Self>) -> Div {
        self.render_config_header(self.t("shell:navigation.settings"), cx)
    }

    pub(super) fn render_config_header(&self, title: SharedString, cx: &mut Context<Self>) -> Div {
        let muted = design::muted();
        let foreground = design::text();
        let (status_color, status_text) = self.connection_status(muted);
        h_flex()
            .w_full()
            .h(px(76.))
            .flex_shrink_0()
            .items_center()
            .justify_between()
            .gap(px(16.))
            .pb(px(16.))
            .border_b_1()
            .border_color(design::border())
            .child(
                v_flex()
                    .min_w(px(0.))
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(px(TYPE_TITLE))
                            .font_semibold()
                            .line_height(relative(1.25))
                            .text_color(foreground)
                            .child(title),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(8.))
                            .child(div().size(px(5.)).rounded_full().bg(status_color))
                            .child(
                                div()
                                    .text_size(px(TYPE_SMALL))
                                    .line_height(relative(1.4))
                                    .text_color(status_color)
                                    .child(status_text),
                            ),
                    ),
            )
            .child(if self.connected && self.active_tab != ActiveTab::Device {
                let disconnect_label = self.t("shell:actions.disconnect");
                h_flex().items_center().gap(px(8.)).child(
                    Button::new("config-disconnect")
                        .ghost()
                        .h(px(36.))
                        .px(px(12.))
                        .rounded(px(6.))
                        .accessibility_label(disconnect_label.clone())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.disconnect_simulated(window, cx);
                        }))
                        .child(
                            h_flex()
                                .items_center()
                                .gap(px(8.))
                                .child(
                                    Icon::new(AssetIcon::Unlink)
                                        .with_size(px(16.))
                                        .text_color(foreground),
                                )
                                .child(
                                    div()
                                        .text_size(px(TYPE_LABEL))
                                        .font_medium()
                                        .text_color(foreground)
                                        .child(disconnect_label),
                                ),
                        ),
                )
            } else {
                div()
            })
    }

    fn render_settings_main(&self, cx: &mut Context<Self>) -> Div {
        v_flex()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .bg(design::background())
            .pt(px(56.))
            .px(px(24.))
            .pb(px(24.))
            .gap(px(24.))
            .child(self.render_settings_header(cx))
            .child(
                design::v_scroll("settings-content")
                    .w_full()
                    .flex_1()
                    .min_h(px(0.))
                    .child(self.render_settings_layout(cx)),
            )
    }

    fn render_settings_layout(&self, cx: &mut Context<Self>) -> Div {
        h_flex()
            .w_full()
            .items_start()
            .gap(px(32.))
            .child(self.render_settings_nav(cx))
            .child(
                v_flex()
                    .flex_1()
                    .min_w(px(0.))
                    .child(self.render_settings_section(cx)),
            )
    }

    fn render_settings_nav(&self, cx: &mut Context<Self>) -> Div {
        let mut nav = v_flex().w(px(184.)).flex_none().flex_col().gap(px(4.));
        for section in SettingsSection::ALL {
            let active = self.settings_section == section;
            let label = self.settings_section_label(section);
            let color = if active {
                design::accent_foreground()
            } else {
                design::muted()
            };
            let button = Button::new(("settings-nav", section.index()))
                .ghost()
                .selected(active)
                .h(px(38.))
                .min_h(px(38.))
                .w_full()
                .p(px(8.))
                .px(px(12.))
                .rounded(px(6.))
                .accessibility_label(label.clone())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.select_settings_section(section, cx);
                }))
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            Icon::new(Self::settings_section_icon(section))
                                .with_size(px(16.))
                                .text_color(color),
                        )
                        .child(
                            div()
                                .text_size(px(TYPE_LABEL))
                                .font_weight(if active {
                                    FontWeight(600.)
                                } else {
                                    FontWeight(400.)
                                })
                                .text_color(color)
                                .child(label),
                        ),
                );
            nav = nav.child(button);
        }
        nav
    }

    fn render_setting_info(&self, title: SharedString, desc: SharedString) -> Div {
        v_flex()
            .flex_grow(1.)
            .flex_shrink(1.)
            .flex_basis(px(240.))
            .min_w(px(0.))
            .gap(px(4.))
            .child(
                div()
                    .text_size(px(TYPE_LABEL))
                    .font_weight(FontWeight(500.))
                    .line_height(relative(1.35))
                    .text_color(design::text())
                    .child(title),
            )
            .child(
                div()
                    .text_size(px(TYPE_SMALL))
                    .line_height(relative(1.5))
                    .text_color(design::muted())
                    .child(desc),
            )
    }

    fn render_setting_row(
        &self,
        title: SharedString,
        desc: SharedString,
        control: impl IntoElement,
        last: bool,
    ) -> Div {
        let mut row = h_flex()
            .w_full()
            .flex_wrap()
            .min_h(px(76.))
            .py(px(16.))
            .gap(px(24.))
            .items_center()
            .justify_between();
        if !last {
            row = row.border_b_1().border_color(design::border_medium());
        }
        row.child(self.render_setting_info(title, desc)).child(
            h_flex()
                .flex_none()
                .items_center()
                .justify_end()
                .gap(px(8.))
                .child(control),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn render_toggle_setting_row(
        &self,
        toggle: SettingToggle,
        title: SharedString,
        desc: SharedString,
        checked: bool,
        disabled: bool,
        last: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let weak = cx.entity().downgrade();
        let switch = Switch::new(toggle.id())
            .with_size(Size::Large)
            .checked(checked)
            .disabled(disabled)
            .accessibility_label(title.clone())
            .on_change(move |next, _window, cx| {
                let checked = *next;
                let _ = weak.update(cx, |this, cx| {
                    this.set_toggle(toggle, checked, cx);
                });
            });
        self.render_setting_row(title, desc, switch, last)
    }

    #[allow(clippy::too_many_arguments)]
    fn render_select_setting_row(
        &self,
        title: SharedString,
        desc: SharedString,
        select: &Entity<SelectState<Vec<SharedString>>>,
        last: bool,
    ) -> Div {
        let control = Select::new(select)
            .accessibility_label(title.clone())
            .w(px(240.))
            .h(px(36.))
            .px(px(10.))
            .rounded(px(6.))
            .bg(design::field())
            .border_color(design::input_border())
            .text_color(design::text())
            .text_size(px(TYPE_LABEL));
        self.render_setting_row(title, desc, control, last)
    }

    fn render_settings_card(&self) -> Div {
        v_flex()
            .w_full()
            .flex_col()
            .rounded(px(10.))
            .border_1()
            .border_color(design::border())
            .bg(design::card())
            .px(px(16.))
    }

    fn render_settings_section(&self, cx: &mut Context<Self>) -> Div {
        let section = self.settings_section;
        let mut column = v_flex().w_full().flex_col();
        column = column.child(
            div()
                .text_size(px(16.))
                .font_semibold()
                .line_height(relative(1.3))
                .text_color(design::text())
                .mb(px(8.))
                .child(self.settings_section_title(section)),
        );
        if matches!(
            section,
            SettingsSection::General | SettingsSection::Appearance
        ) {
            column = column.child(
                div()
                    .text_size(px(TYPE_SMALL))
                    .line_height(relative(1.5))
                    .text_color(design::muted())
                    .mb(px(24.))
                    .child(self.t("settings:savedAutomatically")),
            );
        }
        let content = match section {
            SettingsSection::General => self.render_settings_general(cx),
            SettingsSection::Appearance => self.render_settings_appearance(cx),
            SettingsSection::Diagnostics => self.render_settings_diagnostics(cx),
            SettingsSection::About => self.render_settings_about(cx),
        };
        column.child(content)
    }

    fn render_settings_general(&self, cx: &mut Context<Self>) -> Div {
        let title = self.t("settings:language.title");
        let desc = self.t("settings:language.description");
        let language_row =
            self.render_select_setting_row(title, desc, &self.language_select, false);
        let auto_pull_title = self.t("settings:general.autoRead");
        let auto_pull_desc = self.t("settings:general.autoReadDescription");
        let auto_pull_row = self.render_toggle_setting_row(
            SettingToggle::AutoPullOnConnect,
            auto_pull_title,
            auto_pull_desc,
            self.settings.auto_pull_on_connect,
            false,
            false,
            cx,
        );
        let verify_title = self.t("settings:general.verify");
        let verify_desc = self.t("settings:general.verifyDescription");
        let verify_row = self.render_toggle_setting_row(
            SettingToggle::VerifyAfterWrite,
            verify_title,
            verify_desc,
            !self.settings.skip_push_verification,
            false,
            false,
            cx,
        );
        let live_title = self.t("settings:general.liveApply");
        let live_desc = self.t("settings:general.liveApplyUnavailable");
        let live_row = self.render_toggle_setting_row(
            SettingToggle::LiveApply,
            live_title,
            live_desc,
            self.settings.live_apply,
            false,
            false,
            cx,
        );
        let snap_title = self.t("settings:general.snapFrequency");
        let snap_desc = self.t("settings:general.snapFrequencyDescription");
        let snap_row = self.render_toggle_setting_row(
            SettingToggle::SnapFrequency,
            snap_title,
            snap_desc,
            self.settings.snap_to_iso_frequencies,
            false,
            false,
            cx,
        );
        let float_title = self.t("settings:general.floatingGraph");
        let float_desc = self.t("settings:general.floatingGraphDescription");
        let float_row = self.render_toggle_setting_row(
            SettingToggle::FloatingGraphPreview,
            float_title,
            float_desc,
            self.settings.floating_graph_preview,
            false,
            false,
            cx,
        );
        let show_title = self.t("settings:general.showGraph");
        let show_desc = self.t("settings:general.showGraphDescription");
        let show_row = self.render_toggle_setting_row(
            SettingToggle::ShowGraph,
            show_title,
            show_desc,
            self.show_graph,
            false,
            true,
            cx,
        );
        self.render_settings_card()
            .child(language_row)
            .child(auto_pull_row)
            .child(verify_row)
            .child(live_row)
            .child(snap_row)
            .child(float_row)
            .child(show_row)
    }

    fn render_settings_appearance(&self, cx: &mut Context<Self>) -> Div {
        let theme_title = self.t("settings:appearance.colorTheme");
        let theme_desc = self.t("settings:appearance.colorThemeDescription");
        let theme_row =
            self.render_select_setting_row(theme_title, theme_desc, &self.theme_select, true);
        let theme_card = self.render_settings_card().child(theme_row);

        let title = self.t("settings:appearance.graphMode");
        let desc = self.t("settings:appearance.graphModeDescription");
        let value = self.settings.graph_view_mode();
        let mode_label = |mode: &'static str| self.t(mode);
        let shape_label = mode_label("settings:appearance.shape");
        let level_label = mode_label("settings:appearance.level");
        let make_mode_button = |mode: &'static str, label: SharedString, cx: &mut Context<Self>| {
            let active = value == mode;
            let background = if active {
                design::field().blend(design::foreground().opacity(0.10))
            } else {
                design::field()
            };
            let border = if active {
                design::foreground().opacity(0.22)
            } else {
                design::field()
            };
            Button::new(match mode {
                "shape" => "graph-mode-shape",
                _ => "graph-mode-level",
            })
            .ghost()
            .selected(active)
            .flex_1()
            .h(px(28.))
            .px(px(12.))
            .rounded(px(3.))
            .bg(background)
            .border_1()
            .border_color(border)
            .text_size(px(TYPE_LABEL))
            .text_color(if active {
                design::accent_foreground()
            } else {
                design::muted()
            })
            .font_weight(if active {
                FontWeight(500.)
            } else {
                FontWeight(400.)
            })
            .accessibility_label(label.clone())
            .on_click(cx.listener(move |this, _, _, cx| {
                this.set_graph_view_mode(mode, cx);
            }))
            .child(label)
        };
        let segmented_control = h_flex()
            .id("graph-view-toggle")
            .role(Role::Group)
            .aria_label(title.clone())
            .w(px(240.))
            .h(px(34.))
            .p(px(3.))
            .gap(px(2.))
            .rounded(px(6.))
            .border_1()
            .border_color(design::input_border())
            .bg(design::field())
            .child(make_mode_button("shape", shape_label, cx))
            .child(make_mode_button("level", level_label, cx));
        let mut row = h_flex()
            .w_full()
            .flex_wrap()
            .min_h(px(76.))
            .py(px(16.))
            .gap(px(24.))
            .items_center()
            .justify_between()
            .child(self.render_setting_info(title, desc))
            .child(
                h_flex()
                    .flex_none()
                    .items_center()
                    .justify_end()
                    .child(segmented_control),
            );
        let _ = &mut row;
        let mode_card = self.render_settings_card().child(row);
        v_flex()
            .w_full()
            .flex_col()
            .gap(px(24.))
            .child(theme_card)
            .child(mode_card)
    }

    fn render_udev_section(&self, cx: &mut Context<Self>) -> Div {
        let muted = design::muted();
        let foreground = design::text();
        let mono = cx.theme().mono_font_family.clone();
        let status = &self.udev_status;
        let installed = status.installed;
        let current = status.up_to_date;
        let badge_text = if !installed {
            self.t("settings:permissions.notInstalled")
        } else if current {
            self.t("settings:permissions.configured")
        } else {
            self.t("settings:permissions.updateAvailable")
        };
        let row_title = if installed {
            if current {
                self.t("settings:permissions.active")
            } else {
                self.t("settings:permissions.ruleUpdate")
            }
        } else {
            self.t("settings:permissions.installRule")
        };
        let install_label = if installed {
            if current {
                self.t("settings:common.reinstall")
            } else {
                self.t("settings:common.update")
            }
        } else {
            self.t("settings:common.install")
        };
        let install_icon = if installed && current {
            AssetIcon::RotateCw
        } else {
            AssetIcon::ShieldPlus
        };
        let mut install_button = Button::new("udev-install")
            .h(px(36.))
            .px(px(12.))
            .rounded(px(6.))
            .accessibility_label(install_label.clone())
            .on_click(cx.listener(|this, _, _, cx| this.request_udev_install(cx)))
            .child(
                h_flex()
                    .items_center()
                    .gap(px(8.))
                    .child(Icon::new(install_icon).with_size(px(16.)))
                    .child(
                        div()
                            .text_size(px(TYPE_LABEL))
                            .font_medium()
                            .child(install_label),
                    ),
            );
        install_button = if installed && current {
            install_button.secondary()
        } else {
            install_button.primary()
        };
        let mut control = h_flex().items_center().gap(px(8.)).child(install_button);
        if installed
            && !(status.package_managed
                && status.dest_path == "/usr/lib/udev/rules.d/69-glacier-eq.rules")
        {
            let remove_label = self.t("settings:common.remove");
            let remove_button = Button::new("udev-remove")
                .ghost()
                .h(px(36.))
                .px(px(12.))
                .rounded(px(6.))
                .border_1()
                .border_color(design::destructive().opacity(0.9))
                .text_color(design::destructive_foreground())
                .accessibility_label(remove_label.clone())
                .on_click(cx.listener(|this, _, _, cx| this.request_udev_remove(cx)))
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            Icon::new(AssetIcon::Trash)
                                .with_size(px(16.))
                                .text_color(design::destructive_foreground()),
                        )
                        .child(
                            div()
                                .text_size(px(TYPE_LABEL))
                                .font_medium()
                                .text_color(design::destructive_foreground())
                                .child(remove_label),
                        ),
                );
            control = control.child(remove_button);
        }
        let badge = div()
            .flex_none()
            .rounded(px(6.))
            .border_1()
            .border_color(design::input_border())
            .px(px(8.))
            .py(px(2.))
            .text_size(px(TYPE_SMALL))
            .font_medium()
            .line_height(relative(1.6))
            .text_color(muted)
            .child(badge_text);
        let target_label = self.t("settings:permissions.target");
        let target_path = status.dest_path.clone();
        let mut row = h_flex()
            .w_full()
            .flex_wrap()
            .min_h(px(76.))
            .py(px(16.))
            .gap(px(24.))
            .items_center()
            .justify_between();
        if self.udev_note.is_some() {
            row = row.border_b_1().border_color(design::border_medium());
        }
        let row = row
            .child(
                v_flex()
                    .flex_grow(1.)
                    .flex_shrink(1.)
                    .flex_basis(px(240.))
                    .min_w(px(0.))
                    .gap(px(4.))
                    .child(
                        div()
                            .text_size(px(TYPE_LABEL))
                            .font_weight(FontWeight(500.))
                            .line_height(relative(1.35))
                            .text_color(foreground)
                            .child(row_title),
                    )
                    .child(
                        h_flex()
                            .items_baseline()
                            .gap(px(4.))
                            .child(
                                div()
                                    .text_size(px(TYPE_SMALL))
                                    .line_height(relative(1.5))
                                    .text_color(muted)
                                    .child(target_label),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .font_family(mono)
                                    .text_size(px(TYPE_SMALL))
                                    .line_height(relative(1.5))
                                    .text_color(muted)
                                    .child(target_path),
                            ),
                    ),
            )
            .child(control);
        let mut section = v_flex()
            .w_full()
            .flex_col()
            .pt(px(4.))
            .pb(px(2.))
            .child(
                h_flex()
                    .w_full()
                    .min_h(px(44.))
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(
                        div()
                            .text_size(px(TYPE_LABEL))
                            .font_semibold()
                            .text_color(foreground)
                            .child(self.t("settings:permissions.title")),
                    )
                    .child(badge),
            )
            .child(
                div()
                    .mt(px(4.))
                    .max_w(px(400.))
                    .text_size(px(TYPE_SMALL))
                    .line_height(relative(1.5))
                    .text_color(muted)
                    .child(self.t("settings:permissions.description")),
            )
            .child(row);
        if let Some(note) = &self.udev_note {
            section = section.child(
                div()
                    .pt(px(8.))
                    .text_size(px(TYPE_SMALL))
                    .line_height(relative(1.5))
                    .text_color(muted)
                    .child(note.clone()),
            );
        }
        #[cfg(target_os = "linux")]
        {
            section = section.child(
                v_flex()
                    .w_full()
                    .gap(px(12.))
                    .pt(px(16.))
                    .child(
                        div()
                            .text_size(px(TYPE_SMALL))
                            .line_height(relative(1.5))
                            .text_color(muted)
                            .child(self.tr_args(
                                "device:linuxUdevGuide.introduction",
                                &[("filename", "69-glacier-eq.rules")],
                            )),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                Button::new("udev-copy-command")
                                    .ghost()
                                    .h(px(36.))
                                    .px(px(12.))
                                    .rounded(px(6.))
                                    .accessibility_label(
                                        self.t("device:linuxUdevGuide.copyInstallCommand"),
                                    )
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let app: &mut App = cx.borrow_mut();
                                        app.write_to_clipboard(ClipboardItem::new_string(
                                            crate::settings::UDEV_INSTALL_COMMAND.to_string(),
                                        ));
                                        let message = this.t("device:linuxUdevGuide.copyComplete");
                                        this.show_toast(message, ToastKind::Success, cx);
                                    }))
                                    .child(
                                        h_flex()
                                            .items_center()
                                            .gap(px(8.))
                                            .child(
                                                Icon::new(AssetIcon::Copy)
                                                    .with_size(px(16.))
                                                    .text_color(muted),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(TYPE_LABEL))
                                                    .font_medium()
                                                    .text_color(foreground)
                                                    .child(self.t(
                                                        "device:linuxUdevGuide.copyInstallCommand",
                                                    )),
                                            ),
                                    ),
                            )
                            .child(
                                Button::new("udev-save-rules")
                                    .ghost()
                                    .h(px(36.))
                                    .px(px(12.))
                                    .rounded(px(6.))
                                    .accessibility_label(self.t("device:linuxUdevGuide.saveRules"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        let options = PathPromptOptions {
                                            files: true,
                                            directories: false,
                                            multiple: false,
                                            prompt: Some(this.t("device:linuxUdevGuide.saveRules")),
                                        };
                                        let receiver = {
                                            let app: &mut App = cx.borrow_mut();
                                            app.prompt_for_paths(options)
                                        };
                                        cx.spawn_in(window, async move |this, cx| {
                                            let Ok(Ok(Some(paths))) = receiver.await else {
                                                return;
                                            };
                                            let Some(path) = paths.into_iter().next() else {
                                                return;
                                            };
                                            let written = cx
                                                .background_executor()
                                                .spawn(async move {
                                                    std::fs::write(
                                                        &path,
                                                        crate::settings::UDEV_EXPECTED_RULES,
                                                    )
                                                })
                                                .await;
                                            let _ = this.update_in(cx, |this, _window, cx| {
                                                if written.is_err() {
                                                    let message =
                                                        this.t("device:linuxUdevGuide.saveFailed");
                                                    this.show_toast(message, ToastKind::Error, cx);
                                                }
                                            });
                                        })
                                        .detach();
                                    }))
                                    .child(
                                        h_flex()
                                            .items_center()
                                            .gap(px(8.))
                                            .child(
                                                Icon::new(AssetIcon::Download)
                                                    .with_size(px(16.))
                                                    .text_color(muted),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(TYPE_LABEL))
                                                    .font_medium()
                                                    .text_color(foreground)
                                                    .child(
                                                        self.t("device:linuxUdevGuide.saveRules"),
                                                    ),
                                            ),
                                    ),
                            ),
                    ),
            );
        }
        section
    }

    fn render_settings_diagnostics(&self, cx: &mut Context<Self>) -> Div {
        let mut stack = v_flex().w_full().flex_col().gap(px(24.));
        if self.udev_status.supported {
            stack = stack.child(self.render_udev_section(cx));
        }
        let view_logs_label = self.t("settings:diagnostics.viewLog");
        let log_row = h_flex()
            .w_full()
            .min_h(px(76.))
            .py(px(16.))
            .gap(px(24.))
            .items_center()
            .justify_between()
            .child(self.render_setting_info(
                self.t("settings:diagnostics.log"),
                self.t("settings:diagnostics.logDescription"),
            ))
            .child(
                h_flex().flex_none().items_center().justify_end().child(
                    Button::new("view-diagnostics-logs")
                        .secondary()
                        .h(px(36.))
                        .px(px(12.))
                        .rounded(px(6.))
                        .accessibility_label(view_logs_label.clone())
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.diagnostics_open = true;
                            cx.notify();
                        }))
                        .child(
                            h_flex()
                                .items_center()
                                .gap(px(8.))
                                .child(Icon::new(AssetIcon::Terminal).with_size(px(16.)))
                                .child(
                                    div()
                                        .text_size(px(TYPE_LABEL))
                                        .font_medium()
                                        .child(view_logs_label),
                                ),
                        ),
                ),
            );
        stack = stack.child(self.render_settings_card().child(log_row));

        let shortcuts_title = self.t("settings:shortcuts.title");
        let shortcuts: [(&str, SharedString); 7] = [
            ("Ctrl/⌘ Z", self.t("settings:shortcuts.undo")),
            ("Ctrl/⌘ Shift Z", self.t("settings:shortcuts.redo")),
            ("Ctrl/⌘ Y", self.t("settings:shortcuts.redo")),
            ("Ctrl/⌘ S", self.t("settings:shortcuts.saveProfile")),
            ("Ctrl/⌘ R", self.t("settings:shortcuts.read")),
            ("Ctrl/⌘ Shift R", self.t("settings:shortcuts.reset")),
            ("Ctrl/⌘ Enter", self.t("settings:shortcuts.write")),
        ];
        let mut shortcut_list = v_flex().w_full().flex_col();
        for (index, (keys, action)) in shortcuts.into_iter().enumerate() {
            let mut row = h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .py(px(8.));
            if index > 0 {
                row = row.border_t_1().border_color(design::border_subtle());
            }
            shortcut_list = shortcut_list.child(
                row.child(
                    div()
                        .font_family(cx.theme().mono_font_family.clone())
                        .text_size(px(TYPE_CAPTION))
                        .line_height(relative(1.5))
                        .text_color(design::text())
                        .child(keys),
                )
                .child(
                    div()
                        .text_size(px(TYPE_SMALL))
                        .line_height(relative(1.5))
                        .text_color(design::muted())
                        .child(action),
                ),
            );
        }
        stack = stack.child(
            v_flex()
                .w_full()
                .flex_col()
                .pt(px(4.))
                .pb(px(2.))
                .child(
                    div()
                        .text_size(px(TYPE_LABEL))
                        .font_semibold()
                        .text_color(design::text())
                        .child(shortcuts_title),
                )
                .child(shortcut_list),
        );
        stack
    }

    fn render_spec_list(&self, cx: &mut Context<Self>) -> Div {
        let rows: Vec<(SharedString, SharedString)> = vec![
            (
                self.t("settings:about.version"),
                SharedString::from(format!("v{APP_VERSION}")),
            ),
            (
                self.t("settings:about.platform"),
                self.t("settings:about.desktop"),
            ),
            (
                self.t("settings:about.hardware"),
                SharedString::from("Savitech SA9312L DSP"),
            ),
            (
                self.t("settings:about.license"),
                SharedString::from("GPL-3.0-only"),
            ),
        ];
        let count = rows.len();
        let mut list = v_flex()
            .w_full()
            .flex_col()
            .rounded(px(10.))
            .border_1()
            .border_color(design::border())
            .bg(design::card());
        for (index, (label, value)) in rows.into_iter().enumerate() {
            let mut row = h_flex()
                .w_full()
                .items_baseline()
                .gap(px(16.))
                .py(px(12.))
                .px(px(16.))
                .text_size(px(TYPE_LABEL))
                .line_height(relative(1.5));
            if index + 1 < count {
                row = row.border_b_1().border_color(design::border_medium());
            }
            list = list.child(
                row.child(
                    div()
                        .flex_1()
                        .flex_basis(px(0.))
                        .min_w(px(0.))
                        .text_color(design::muted())
                        .child(label),
                )
                .child(
                    div()
                        .flex_basis(px(0.))
                        .flex_grow(1.5)
                        .flex_shrink(1.)
                        .min_w(px(0.))
                        .font_family(cx.theme().font_family.clone())
                        .text_align(TextAlign::Right)
                        .text_color(design::text())
                        .child(value),
                ),
            );
        }
        list
    }

    fn render_external_link_row(
        &self,
        index: usize,
        href: &'static str,
        icon: AssetIcon,
        title: SharedString,
        desc: SharedString,
    ) -> Button {
        let muted = design::muted();
        let foreground = design::text();
        let accessibility = format!("{title}: {desc}");
        Button::new(("external-link", index))
            .ghost()
            .h(px(56.))
            .w_full()
            .px(px(0.))
            .py(px(12.))
            .rounded(px(0.))
            .border_b_1()
            .border_color(design::border_subtle())
            .accessibility_label(accessibility)
            .on_click(move |_, _, cx| cx.open_url(href))
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap(px(12.))
                    .child(Icon::new(icon).with_size(px(22.)).text_color(muted))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(px(0.))
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(px(TYPE_LABEL))
                                    .font_medium()
                                    .line_height(relative(1.35))
                                    .text_color(foreground)
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_size(px(TYPE_SMALL))
                                    .line_height(relative(1.35))
                                    .text_color(muted)
                                    .child(desc),
                            ),
                    )
                    .child(
                        Icon::new(AssetIcon::ExternalLink)
                            .with_size(px(20.))
                            .text_color(muted),
                    ),
            )
    }

    fn render_settings_about(&self, cx: &mut Context<Self>) -> Div {
        let muted = design::muted();
        let mut stack = v_flex().w_full().flex_col().gap(px(24.));
        let about_section = v_flex()
            .w_full()
            .flex_col()
            .pt(px(4.))
            .pb(px(2.))
            .child(
                div()
                    .text_size(px(TYPE_LABEL))
                    .font_semibold()
                    .text_color(design::text())
                    .child("Glacier EQ"),
            )
            .child(
                div()
                    .mt(px(4.))
                    .max_w(px(400.))
                    .text_size(px(TYPE_SMALL))
                    .line_height(relative(1.5))
                    .text_color(muted)
                    .child(self.t("settings:about.description")),
            );
        stack = stack.child(about_section);
        stack = stack.child(self.render_update_section(cx));
        stack = stack.child(self.render_spec_list(cx));

        let mut links = v_flex().w_full().flex_col().pt(px(4.)).pb(px(2.)).child(
            div()
                .text_size(px(TYPE_LABEL))
                .font_semibold()
                .text_color(design::text())
                .child(self.t("settings:about.links")),
        );
        links = links
            .child(self.render_external_link_row(
                0,
                "https://github.com/Bukutsu/glacier-eq",
                AssetIcon::Code,
                self.t("settings:about.source"),
                self.t("settings:about.sourceDescription"),
            ))
            .child(self.render_external_link_row(
                1,
                "https://github.com/Bukutsu/glacier-eq/wiki/Supported-Devices",
                AssetIcon::Cpu,
                self.t("settings:about.devices"),
                self.t("settings:about.devicesDescription"),
            ))
            .child(self.render_external_link_row(
                2,
                "https://github.com/Bukutsu/glacier-eq/wiki/Troubleshooting",
                AssetIcon::Wrench,
                self.t("settings:about.troubleshooting"),
                self.t("settings:about.troubleshootingDescription"),
            ))
            .child(self.render_external_link_row(
                3,
                "https://github.com/Bukutsu/glacier-eq/issues",
                AssetIcon::Bug,
                self.t("settings:about.reportIssue"),
                self.t("settings:about.reportIssueDescription"),
            ));
        stack = stack.child(links);
        stack = stack.child(
            div()
                .text_size(px(TYPE_SMALL))
                .line_height(relative(1.5))
                .text_color(muted)
                .child(self.t("settings:about.howItWorks")),
        );
        stack
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> Div {
        let muted = design::muted();
        v_flex()
            .w(px(192.))
            .h_full()
            .flex_none()
            .flex_col()
            .gap(px(16.))
            .pt(px(12.))
            .px(px(12.))
            .pb(px(16.))
            .bg(design::sidebar())
            .border_r_1()
            .border_color(design::border())
            .child(
                h_flex()
                    .w_full()
                    .h(px(32.))
                    .px(px(12.))
                    .items_center()
                    .gap(px(8.))
                    .child(
                        Icon::new(AssetIcon::AudioWaveform)
                            .with_size(px(18.))
                            .text_color(design::blue()),
                    )
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_semibold()
                            .text_color(design::text())
                            .child("Glacier EQ"),
                    ),
            )
            .child(
                v_flex()
                    .w_full()
                    .gap(px(4.))
                    .child(self.nav_item(
                        "eq",
                        self.t("shell:sections.eq.label"),
                        AssetIcon::SlidersHorizontal,
                        ActiveTab::Eq,
                        self.active_tab == ActiveTab::Eq,
                        cx,
                    ))
                    .child(self.nav_item(
                        "tuning",
                        self.t("shell:sections.tuning.label"),
                        AssetIcon::Target,
                        ActiveTab::Tuning,
                        self.active_tab == ActiveTab::Tuning,
                        cx,
                    ))
                    .child(self.nav_item(
                        "profiles",
                        self.t("shell:sections.profiles.label"),
                        AssetIcon::Folder,
                        ActiveTab::Profiles,
                        self.active_tab == ActiveTab::Profiles,
                        cx,
                    ))
                    .child(
                        div()
                            .w_full()
                            .h(px(1.))
                            .my(px(12.))
                            .mx(px(8.))
                            .bg(design::border()),
                    )
                    .child(self.nav_item(
                        "device",
                        self.t("shell:sections.device.label"),
                        AssetIcon::Cpu,
                        ActiveTab::Device,
                        self.active_tab == ActiveTab::Device,
                        cx,
                    ))
                    .child(self.nav_item(
                        "settings",
                        self.t("shell:sections.settings.label"),
                        AssetIcon::Settings,
                        ActiveTab::Settings,
                        self.active_tab == ActiveTab::Settings,
                        cx,
                    )),
            )
            .child({
                let (dot_color, status, name) = if let Some(target) = &self.reconnecting {
                    (
                        design::yellow(),
                        self.t("device:deviceOperations.reconnecting"),
                        SharedString::from(target.identity.profile_name.clone()),
                    )
                } else if self.connected {
                    let record = self
                        .selected_device
                        .as_deref()
                        .and_then(|path| self.device_record_by_path(path));
                    let simulated = record.is_some_and(|device| device.is_dummy);
                    let name = record
                        .map(|device| {
                            if !device.profile_name.is_empty() {
                                device.profile_name.clone()
                            } else if !device.product_string.is_empty() {
                                device.product_string.clone()
                            } else {
                                self.t("device:sidebarDevice.connectedDac").to_string()
                            }
                        })
                        .unwrap_or_else(|| self.t("device:sidebarDevice.connectedDac").to_string());
                    (
                        if simulated {
                            design::yellow()
                        } else {
                            design::green()
                        },
                        if simulated {
                            self.t("device:sidebarDevice.simulation")
                        } else {
                            self.t("device:sidebarDevice.connected")
                        },
                        SharedString::from(name),
                    )
                } else {
                    (
                        muted,
                        self.t("device:sidebarDevice.offline"),
                        self.t("device:sidebarDevice.noDacConnected"),
                    )
                };
                let aria = self.tr_args(
                    "device:sidebarDevice.device",
                    &[("name", name.as_ref()), ("status", status.as_ref())],
                );
                Button::new("sidebar-device")
                    .ghost()
                    .mt_auto()
                    .w_full()
                    .h_auto()
                    .justify_start()
                    .px(px(8.))
                    .py(px(8.))
                    .rounded(px(6.))
                    .accessibility_label(aria)
                    .on_click(cx.listener(|this, _, _, cx| this.select_tab(ActiveTab::Device, cx)))
                    .child(
                        v_flex()
                            .w_full()
                            .min_w(px(0.))
                            .items_start()
                            .gap(px(4.))
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(div().size(px(6.)).rounded_full().bg(dot_color))
                                    .child(
                                        div()
                                            .text_size(px(TYPE_CAPTION))
                                            .font_medium()
                                            .text_color(muted)
                                            .child(status),
                                    ),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .min_w(px(0.))
                                    .text_size(px(TYPE_LABEL))
                                    .line_height(relative(1.4))
                                    .font_medium()
                                    .text_color(design::text())
                                    .child(name),
                            ),
                    )
            })
    }

    fn nav_item(
        &self,
        id: &'static str,
        label: SharedString,
        icon: AssetIcon,
        tab: ActiveTab,
        active: bool,
        cx: &mut Context<Self>,
    ) -> Button {
        let color = if active {
            design::text()
        } else {
            design::muted()
        };
        Button::new(id)
            .ghost()
            .selected(active)
            .h(px(36.))
            .w_full()
            .px(px(12.))
            .min_w(px(0.))
            .rounded(px(6.))
            .accessibility_label(label.clone())
            .on_click(cx.listener(move |this, _, _, cx| this.select_tab(tab, cx)))
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap(px(8.))
                    .child(Icon::new(icon).with_size(px(16.)).text_color(color))
                    .child(
                        div()
                            .text_size(px(TYPE_LABEL))
                            .font_weight(if active {
                                FontWeight(500.)
                            } else {
                                FontWeight(400.)
                            })
                            .text_color(color)
                            .child(label),
                    ),
            )
    }

    fn header_progress_bar(&self) -> AnyElement {
        if self.op_progress.is_none() && !self.hardware_busy {
            return div().into_any_element();
        }
        let (label, fraction) = match &self.op_progress_text {
            Some((message, fraction)) => (message.clone(), Some(*fraction)),
            None => (self.t("shell:header.operationProgress").to_string(), None),
        };
        // gpui-component's Progress animates value transitions and slides an
        // indeterminate indicator (honors reduce-motion); the poller's 100ms
        // updates would otherwise step visibly.
        div()
            .id("header-progress")
            .test_support()
            .absolute()
            .bottom(px(0.))
            .left(px(0.))
            .w_full()
            .h(px(2.))
            .child(
                gpui_kit::component::progress::Progress::new("header-progress-inner")
                    .with_size(Size::Size(px(2.)))
                    .value(fraction.map_or(0.0, |fraction| fraction * 100.0))
                    .loading(fraction.is_none())
                    .color(design::primary())
                    .accessibility_label(SharedString::from(label)),
            )
            .into_any_element()
    }

    fn render_header(&self, cx: &mut Context<Self>) -> Div {
        let muted = design::muted();
        let foreground = design::text();
        let can_undo = !self.past.is_empty();
        let can_redo = !self.future.is_empty();
        let undo_color = if can_undo {
            foreground.opacity(0.78)
        } else {
            muted.opacity(0.45)
        };
        let redo_color = if can_redo {
            foreground.opacity(0.78)
        } else {
            muted.opacity(0.45)
        };
        let undo_label = self.t("shell:actions.undo");
        let redo_label = self.t("shell:actions.redo");
        let export_label = self.t("shell:header.export");
        let connect_label = self.t("shell:actions.connect");
        let recovery_busy = self.draft_pending();
        let hardware_busy = self.hardware_busy;
        let connected = self.connected;
        let hardware_eq = self.sim_hardware_eq();
        let (status_color, status_text) = self.connection_status(muted);
        let mut toolbar = h_flex()
            .items_center()
            .gap(px(8.))
            .child(
                h_flex()
                    .id("edit-history")
                    .role(Role::Group)
                    .aria_label(self.t("shell:header.editHistory"))
                    .items_center()
                    .gap(px(4.))
                    .child(
                        Button::new("undo")
                            .ghost()
                            .disabled(!can_undo || recovery_busy || hardware_busy)
                            .h(px(36.))
                            .w(px(36.))
                            .p(px(0.))
                            .rounded(px(6.))
                            .accessibility_label(undo_label.clone())
                            .tooltip(undo_label)
                            .on_click(cx.listener(|this, _, window, cx| this.undo(window, cx)))
                            .child(
                                Icon::new(AssetIcon::Undo2)
                                    .with_size(px(18.))
                                    .text_color(undo_color),
                            ),
                    )
                    .child(
                        Button::new("redo")
                            .ghost()
                            .disabled(!can_redo || recovery_busy || hardware_busy)
                            .h(px(36.))
                            .w(px(36.))
                            .p(px(0.))
                            .rounded(px(6.))
                            .accessibility_label(redo_label.clone())
                            .tooltip(redo_label)
                            .on_click(cx.listener(|this, _, window, cx| this.redo(window, cx)))
                            .child(
                                Icon::new(AssetIcon::Redo2)
                                    .with_size(px(18.))
                                    .text_color(redo_color),
                            ),
                    ),
            )
            .child(
                Button::new("export")
                    .ghost()
                    .disabled(recovery_busy || hardware_busy)
                    .h(px(36.))
                    .w(px(36.))
                    .p(px(0.))
                    .rounded(px(6.))
                    .accessibility_label(export_label.clone())
                    .tooltip(export_label)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.export_current_eq(window, cx);
                    }))
                    .child(
                        Icon::new(AssetIcon::Download)
                            .with_size(px(18.))
                            .text_color(foreground.opacity(0.78)),
                    ),
            );
        if connected {
            if hardware_eq {
                let read_label = self.t("shell:header.read");
                let write_label = self.t("shell:header.write");
                // Melody live preview writes RAM only (no auto-save), so
                // its Write button must stay available to persist to flash.
                let hide_write = self
                    .live_apply_active_scope()
                    .is_some_and(|(is_melody, _)| !is_melody)
                    && self.selected_real_device_index().is_some();
                toolbar = toolbar.child(
                    Button::new("device-read")
                        .secondary()
                        .h(px(36.))
                        .px(px(12.))
                        .rounded(px(6.))
                        .disabled(recovery_busy || hardware_busy)
                        .accessibility_label(read_label.clone())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.request_sim_pull_from_header(window, cx);
                        }))
                        .child(read_label),
                );
                if !hide_write {
                    toolbar = toolbar.child(
                        Button::new("device-write")
                            .primary()
                            .h(px(36.))
                            .px(px(12.))
                            .rounded(px(6.))
                            .disabled(recovery_busy || hardware_busy)
                            .accessibility_label(write_label.clone())
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.request_sim_push(window, cx);
                            }))
                            .child(write_label),
                    );
                }
            }
            let disconnect_label = self.t("shell:actions.disconnect");
            toolbar = toolbar.child(
                Button::new("disconnect-dac")
                    .ghost()
                    .disabled(hardware_busy)
                    .h(px(36.))
                    .px(px(12.))
                    .rounded(px(6.))
                    .accessibility_label(disconnect_label.clone())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.disconnect_simulated(window, cx);
                    }))
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                Icon::new(AssetIcon::Unlink)
                                    .with_size(px(16.))
                                    .text_color(foreground),
                            )
                            .child(
                                div()
                                    .text_size(px(TYPE_LABEL))
                                    .font_medium()
                                    .text_color(foreground)
                                    .child(disconnect_label),
                            ),
                    ),
            );
        } else {
            toolbar = toolbar.child(
                Button::new("connect-dac")
                    .primary()
                    .disabled(hardware_busy)
                    .h(px(36.))
                    .px(px(12.))
                    .rounded(px(6.))
                    .accessibility_label(connect_label.clone())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.open_device_chooser(cx);
                    }))
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(8.))
                            .child(Icon::new(AssetIcon::Link).with_size(px(16.)))
                            .child(
                                div()
                                    .text_size(px(TYPE_LABEL))
                                    .font_medium()
                                    .child(connect_label),
                            ),
                    ),
            );
        }

        let header_row = h_flex()
            .w_full()
            .h(px(76.))
            .flex_shrink_0()
            .items_center()
            .justify_between()
            .gap(px(16.))
            .pb(px(16.))
            .border_b_1()
            .border_color(design::border())
            .child(
                v_flex()
                    .min_w(px(0.))
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(px(TYPE_TITLE))
                            .font_semibold()
                            .line_height(relative(1.25))
                            .text_color(foreground)
                            .child(self.page_title()),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                h_flex()
                                    .min_w(px(0.))
                                    .items_center()
                                    .gap(px(8.))
                                    .child(div().size(px(5.)).rounded_full().bg(status_color))
                                    .child(
                                        div()
                                            .min_w(px(0.))
                                            .whitespace_nowrap()
                                            .text_ellipsis()
                                            .text_size(px(TYPE_SMALL))
                                            .line_height(relative(1.4))
                                            .text_color(status_color)
                                            .child(status_text),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .min_w(px(0.))
                                    .items_center()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .text_size(px(TYPE_SMALL))
                                            .line_height(relative(1.4))
                                            .text_color(muted)
                                            .child("·"),
                                    )
                                    .child(
                                        div()
                                            .min_w(px(0.))
                                            .whitespace_nowrap()
                                            .text_ellipsis()
                                            .text_size(px(TYPE_SMALL))
                                            .line_height(relative(1.4))
                                            .text_color(muted)
                                            .child(self.profile_status_text()),
                                    ),
                            )
                            .child(self.render_draft_chip(cx)),
                    ),
            )
            .child(toolbar);
        v_flex()
            .relative()
            .w_full()
            .child(header_row)
            .child(self.header_progress_bar())
    }

    fn render_graph_card(&self, cx: &mut Context<Self>) -> Div {
        let colors = GraphColors::from_app(cx);
        let muted = design::muted();
        let foreground = design::text();
        let curves_count = self.curves_visible_count();

        let compare_button = if self.can_compare() {
            let held = self.compare_held.is_some();
            div()
                .id("compare-hold-wrapper")
                .track_focus(&self.compare_focus)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _event: &MouseDownEvent, window, cx| {
                        this.start_compare(window, cx);
                    }),
                )
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| this.end_compare(window, cx)),
                )
                .on_mouse_up_out(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| this.end_compare(window, cx)),
                )
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    if matches!(event.keystroke.key.as_str(), "space" | "enter") {
                        this.start_compare(window, cx);
                    }
                }))
                .on_key_up(cx.listener(|this, event: &KeyUpEvent, window, cx| {
                    if matches!(event.keystroke.key.as_str(), "space" | "enter") {
                        this.end_compare(window, cx);
                    }
                }))
                .child(
                    Button::new("compare-hold")
                        .ghost()
                        .h(px(36.))
                        .px(px(8.))
                        .rounded(px(6.))
                        .selected(held)
                        .accessibility_label(self.t("device:compareHold.hold"))
                        .child(
                            div()
                                .text_size(px(TYPE_SMALL))
                                .font_semibold()
                                .text_color(foreground)
                                .child(if held {
                                    self.t("device:compareHold.off")
                                } else {
                                    self.t("device:compareHold.label")
                                }),
                        ),
                )
                .into_any_element()
        } else {
            div().into_any_element()
        };
        let toolbar = h_flex()
            .relative()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .child(compare_button)
            .child(
                Button::new("curves")
                    .ghost()
                    .h(px(36.))
                    .px(px(12.))
                    .rounded(px(6.))
                    .accessibility_label(self.t("editor:curves.title"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.toggle_curves_popover(window, cx);
                    }))
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                Icon::new(AssetIcon::Layers)
                                    .with_size(px(18.))
                                    .text_color(foreground),
                            )
                            .child(
                                div()
                                    .text_size(px(TYPE_LABEL))
                                    .font_medium()
                                    .text_color(foreground)
                                    .child(self.t("editor:curves.title")),
                            )
                            .child(
                                div()
                                    .h(px(20.))
                                    .min_w(px(20.))
                                    .px(px(5.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(5.))
                                    .bg(design::accent())
                                    .text_size(px(11.))
                                    .text_color(muted)
                                    .child(curves_count.to_string()),
                            )
                            .child(
                                Icon::new(AssetIcon::ChevronDown)
                                    .with_size(px(12.))
                                    .text_color(muted),
                            ),
                    ),
            )
            .child(
                Button::new("add-curve")
                    .ghost()
                    .h(px(36.))
                    .w(px(36.))
                    .p(px(0.))
                    .rounded(px(6.))
                    .accessibility_label(self.t("editor:curves.add"))
                    .tooltip(self.t("editor:curves.add"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_trace_modal(window, cx, TraceImportKind::General);
                    }))
                    .child(
                        Icon::new(AssetIcon::Plus)
                            .with_size(px(18.))
                            .text_color(foreground.opacity(0.78)),
                    ),
            );

        let mut card = v_flex()
            .flex_1()
            .min_h(px(280.))
            .min_w(px(0.))
            .w_full()
            .relative()
            .rounded(px(10.))
            .border_1()
            .border_color(design::border())
            .bg(design::card())
            .p(px(16.))
            .pt(px(12.))
            .gap(px(12.))
            .child(
                h_flex()
                    .w_full()
                    .min_h(px(36.))
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(self.render_graph_legend())
                    .child(toolbar),
            );
        if self.graph_error.is_some() {
            card = card.child(
                div()
                    .text_size(px(TYPE_SMALL))
                    .text_color(design::error())
                    .child(self.t("editor:graph.invalidShelfSlope")),
            );
        }
        let mut card = card.child(self.render_graph_area(colors, cx));
        // Painted after the graph area so the popover sits above the canvas.
        if self.curves_popover_open {
            card = card.child(self.render_curves_popup(cx, px(56.), px(16.)));
        }
        card
    }

    fn render_graph_area(&self, colors: GraphColors, cx: &mut Context<Self>) -> impl IntoElement {
        let graph_bounds = self.graph_bounds.clone();
        let curve = self.curve.clone();
        let band_curves = self.band_curves.clone();
        let traces = self.editor_graph_traces();
        let peq = self.peq.clone();
        let active_band = self.active_band;
        let mono_font = cx.theme().mono_font_family.clone();

        let canvas = canvas(
            move |bounds, _, _| {
                graph_bounds.set(graph::plot_bounds(bounds));
            },
            move |bounds, _, window, cx| {
                let scene = GraphScene {
                    peq: &peq,
                    curve: &curve,
                    band_curves: &band_curves,
                    traces: &traces,
                    active_band,
                    show_handles: true,
                    colors,
                    mono_font: mono_font.clone(),
                };
                graph::paint_graph(bounds, scene, window, cx);
            },
        )
        .size_full();

        div()
            .id("eq-graph")
            .test_support()
            .role(Role::Group)
            .aria_label(self.t("editor:graph.description"))
            .track_focus(&self.graph_focus)
            .flex_1()
            .min_h(px(0.))
            .min_w(px(0.))
            .relative()
            .overflow_hidden()
            .child(canvas)
            .child(self.graph_hover_chip(cx))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_graph_mouse_down))
            .on_key_down(cx.listener(Self::on_graph_key_down))
            .on_scroll(cx.listener(Self::on_graph_scroll))
    }

    fn render_preamp_card(&self, cx: &mut Context<Self>) -> Div {
        let muted = design::muted();
        let foreground = design::text();
        {
            let (min, max) = self.preamp_range();
            if min == max {
                // DACs without a preamp range show no preamp control (TS parity).
                return div();
            }
        }
        // Normalize negative zero so the readout never shows "-0".
        let gain = normalize_zero(self.peq.global_gain);
        let value_text = if self.active_caps().integer_preamp {
            format!("{} dB", gain.round() as i64)
        } else {
            format!("{gain:.2} dB")
        };
        let mode_badge = |label: SharedString| {
            div()
                .rounded(px(4.))
                .border_1()
                .border_color(design::input_border())
                .px(px(6.))
                .py(px(1.))
                .text_size(px(10.))
                .font_medium()
                .line_height(relative(1.4))
                .text_color(muted)
                .child(label)
        };
        let value_chip = div()
            .font_family(cx.theme().mono_font_family.clone())
            .text_size(px(TYPE_LABEL))
            .text_color(foreground)
            .child(value_text);

        let card = v_flex()
            .w_full()
            .flex_shrink_0()
            .rounded(px(10.))
            .border_1()
            .border_color(design::border())
            .bg(design::card())
            .py(px(4.))
            .px(px(8.));

        if !self.show_preamp {
            let show_label = self.t("editor:preamp.showGain");
            return div().child(
                div().id("preamp-card").test_support().child(
                    card.child(
                        // Negative margins bleed the hover fill flush into the
                        // card padding on every side (same pattern as the Tuning
                        // Advanced toggle); no w_full(), so flex stretch applies
                        // the margins on both sides instead of shifting a fixed
                        // 100% width. The extra 8px height/padding keep the
                        // content position and card height unchanged.
                        Button::new("preamp-show")
                            .ghost()
                            .mx(px(-8.))
                            .my(px(-4.))
                            .h(px(52.))
                            .px(px(16.))
                            .rounded(px(8.))
                            .accessibility_label(show_label)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.show_preamp = true;
                                this.settings.show_preamp = Some(true);
                                this.persist_settings(cx);
                                this.sync_preamp_controls(window, cx);
                                cx.notify();
                            }))
                            .child(
                                h_flex()
                                    .w_full()
                                    .items_center()
                                    .gap(px(10.))
                                    .child(
                                        div()
                                            .text_size(px(TYPE_LABEL))
                                            .font_semibold()
                                            .text_color(foreground)
                                            .child(self.t("editor:preamp.title")),
                                    )
                                    .child(value_chip)
                                    .child(mode_badge(self.t("editor:preamp.auto")))
                                    .child(div().flex_1())
                                    .child(
                                        Icon::new(AssetIcon::ChevronDown)
                                            .with_size(px(16.))
                                            .text_color(muted),
                                    ),
                            ),
                    ),
                ),
            );
        }

        let hide_label = self.t("editor:preamp.hideGain");
        div().child(
            div().id("preamp-card").test_support().child(
                card.child(
                    Button::new("preamp-hide")
                        .ghost()
                        .mx(px(-8.))
                        .my(px(-4.))
                        .h(px(44.))
                        .px(px(16.))
                        .rounded(px(8.))
                        .accessibility_label(hide_label)
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.show_preamp = false;
                            this.settings.show_preamp = Some(false);
                            this.persist_settings(cx);
                            this.apply_auto_preamp();
                            this.recompute(cx);
                            cx.notify();
                        }))
                        .child(
                            h_flex()
                                .w_full()
                                .items_center()
                                .gap(px(10.))
                                .child(
                                    div()
                                        .text_size(px(TYPE_LABEL))
                                        .font_semibold()
                                        .text_color(foreground)
                                        .child(self.t("editor:preamp.title")),
                                )
                                .child(mode_badge(self.t("editor:preamp.manual")))
                                .child(div().flex_1())
                                .child(
                                    Icon::new(AssetIcon::ChevronUp)
                                        .with_size(px(16.))
                                        .text_color(muted),
                                ),
                        ),
                )
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .gap(px(16.))
                        .px(px(8.))
                        .pb(px(8.))
                        .child(
                            h_flex()
                                .items_center()
                                .gap(px(4.))
                                .child(self.number_stepper(
                                    NumField::Preamp,
                                    self.t("editor:preamp.gain").to_string(),
                                    gain,
                                    self.preamp_range().0,
                                    self.preamp_range().1,
                                    cx,
                                ))
                                .child(
                                    div()
                                        .font_family(cx.theme().mono_font_family.clone())
                                        .text_size(px(TYPE_CAPTION))
                                        .text_color(muted)
                                        .child("dB"),
                                ),
                        )
                        .child(
                            self.slider_with_zero(
                                &self.preamp_slider,
                                self.t("editor:preamp.gain").to_string(),
                                true,
                                {
                                    let (min, max) = self.preamp_range();
                                    ((0.0 - min) / (max - min)) as f32
                                },
                                cx,
                            )
                            .flex_1(),
                        ),
                ),
            ),
        )
    }

    fn render_bands_card(&self, cx: &mut Context<Self>) -> Div {
        let colors = GraphColors::from_app(cx);
        let muted = design::muted();
        let foreground = design::text();
        let visible: Vec<usize> = self
            .peq
            .filters
            .iter()
            .enumerate()
            .filter_map(|(index, filter)| filter.enabled.then_some(index))
            .collect();
        let total = self.peq.filters.len();
        let visible_count = visible.len();
        let empty = visible_count == 0;
        let bands_full = visible_count >= total;
        let full_width_header = self.collapsed_bands || empty;

        let mut chip_row = h_flex().min_w(px(0.)).h_full().items_center().gap(px(4.));
        if !self.collapsed_bands && !empty {
            for index in visible {
                let filter = &self.peq.filters[index];
                let active = index == self.active_band;
                let band_color = graph::band_color(&colors, index);
                let number = (index + 1).to_string();
                let frequency = filter.freq.to_string();
                let band_label = self.tr_args(
                    "editor:bands.bandFrequency",
                    &[("number", &number), ("frequency", &frequency)],
                );
                chip_row = chip_row.child(
                    Button::new(("band-chip", index))
                        .ghost()
                        .selected(active)
                        .toggled(active)
                        .h(px(44.))
                        .min_w(px(52.))
                        .px(px(8.))
                        .py(px(8.))
                        .rounded(px(6.))
                        .accessibility_label(band_label)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.select_band(index, window, cx);
                        }))
                        .child(
                            v_flex()
                                .items_center()
                                .gap(px(1.))
                                .child(
                                    div()
                                        .text_size(px(TYPE_LABEL))
                                        .font_bold()
                                        .line_height(relative(1.0))
                                        .text_color(band_color)
                                        .child(number),
                                )
                                .child(
                                    div()
                                        .text_size(px(TYPE_CAPTION))
                                        .text_color(if active { foreground } else { muted })
                                        .child(format_freq_short(filter.freq)),
                                ),
                        ),
                );
            }
            if !bands_full {
                let add_label = self.t("editor:bands.addFilter");
                chip_row = chip_row.child(
                    Button::new("add-band-chip")
                        .ghost()
                        .h(px(44.))
                        .min_w(px(52.))
                        .px(px(8.))
                        .py(px(8.))
                        .rounded(px(6.))
                        .accessibility_label(add_label.clone())
                        .tooltip(add_label)
                        .on_click(cx.listener(|this, _, window, cx| this.add_band(window, cx)))
                        .child(
                            h_flex()
                                .items_center()
                                .gap(px(4.))
                                .child(
                                    Icon::new(AssetIcon::Plus)
                                        .with_size(px(18.))
                                        .text_color(foreground),
                                )
                                .child(
                                    div()
                                        .text_size(px(TYPE_LABEL))
                                        .text_color(foreground)
                                        .child(self.t("editor:bands.add")),
                                ),
                        ),
                );
            }
        }

        let header_height = if full_width_header { px(48.) } else { px(60.) };
        let mut header_content = h_flex().items_center().gap(px(12.));
        if full_width_header {
            header_content = header_content.w_full().justify_between();
        }
        let header_content = header_content
            .child(
                h_flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        Icon::new(AssetIcon::SlidersHorizontal)
                            .with_size(px(18.))
                            .text_color(foreground),
                    )
                    .child(
                        div()
                            .text_size(px(TYPE_LABEL))
                            .font_semibold()
                            .text_color(foreground)
                            .child(self.t("editor:bands.title")),
                    ),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(px(TYPE_SMALL))
                            .text_color(muted)
                            .child(format!("{visible_count}/{total}")),
                    )
                    .child(
                        Icon::new(if self.collapsed_bands {
                            AssetIcon::ChevronDown
                        } else {
                            AssetIcon::ChevronUp
                        })
                        .with_size(px(16.))
                        .text_color(muted),
                    ),
            );
        let mut header_button = Button::new("bands-toggle")
            .ghost()
            .h(header_height)
            .flex_shrink_0()
            .px(px(16.))
            .rounded(px(0.))
            .accessibility_label(self.t("editor:bands.title"))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_bands_collapsed(cx)))
            .child(header_content);
        if full_width_header {
            header_button = header_button.w_full();
        }

        let mut card = v_flex()
            .w_full()
            .flex_shrink_0()
            .rounded(px(10.))
            .border_1()
            .border_color(design::border())
            .bg(design::card())
            .overflow_hidden();

        if self.collapsed_bands {
            card = card.child(
                h_flex()
                    .w_full()
                    .h(px(48.))
                    .items_center()
                    .child(header_button),
            );
        } else if empty {
            card = card
                .child(
                    h_flex()
                        .w_full()
                        .h(px(48.))
                        .items_center()
                        .child(header_button),
                )
                .child(div().w_full().h(px(1.)).bg(design::border()))
                .child(self.render_bands_empty(cx));
        } else {
            card = card
                .child(
                    h_flex()
                        .w_full()
                        .h(px(60.))
                        .items_center()
                        .child(header_button)
                        .child(
                            div()
                                .id("band-picker-scroll")
                                .test_support()
                                .flex_1()
                                .min_w(px(0.))
                                .h_full()
                                .overflow_x_scrollbar()
                                .child(chip_row.pr(px(16.))),
                        ),
                )
                .child(div().w_full().h(px(1.)).bg(design::border()));
            if let Some(active) = self.peq.filters.get(self.active_band).filter(|f| f.enabled) {
                card = card.child(self.render_band_editor(active, cx));
            }
        }
        card
    }

    fn render_bands_empty(&self, cx: &mut Context<Self>) -> Div {
        let muted = design::muted();
        let count = self.peq.filters.len().to_string();
        let types = filter_type_options()
            .into_iter()
            .map(|kind| self.translator.text(filter_type_key(kind), &[]))
            .collect::<Vec<_>>()
            .join(", ");
        let limit = self.tr_args(
            "editor:bands.limit",
            &[("count", &count), ("types", &types)],
        );
        v_flex()
            .w_full()
            .items_center()
            .gap(px(12.))
            .pt(px(24.))
            .pb(px(24.))
            .px(px(16.))
            .child(
                div()
                    .w_full()
                    .text_center()
                    .text_size(px(TYPE_SMALL))
                    .line_height(relative(1.4))
                    .text_color(muted)
                    .child(self.t("editor:bands.empty")),
            )
            .child(
                div()
                    .w_full()
                    .text_center()
                    .text_size(px(TYPE_SMALL))
                    .line_height(relative(1.4))
                    .text_color(muted)
                    .child(limit),
            )
            .child(
                Button::new("add-band")
                    .primary()
                    .h(px(36.))
                    .px(px(12.))
                    .rounded(px(6.))
                    .accessibility_label(self.t("editor:bands.addBand"))
                    .on_click(cx.listener(|this, _, window, cx| this.add_band(window, cx)))
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(8.))
                            .child(Icon::new(AssetIcon::Plus).with_size(px(18.)))
                            .child(
                                div()
                                    .text_size(px(TYPE_LABEL))
                                    .font_medium()
                                    .child(self.t("editor:bands.addBand")),
                            ),
                    ),
            )
    }

    fn render_band_editor(&self, active: &Filter, cx: &mut Context<Self>) -> Div {
        let muted = design::muted();
        let foreground = design::text();
        let number = (self.active_band + 1).to_string();
        let band_title = self.tr_args("editor:bands.band", &[("number", &number)]);
        let remove_label = self.tr_args("editor:bands.removeBand", &[("number", &number)]);
        let type_label = self.tr_args("editor:bands.typeLabel", &[("number", &number)]);
        let type_name = self.t(filter_type_key(active.filter_type));

        let delete_button = Button::new("remove-band")
            .ghost()
            .h(px(32.))
            .w(px(32.))
            .p(px(0.))
            .rounded(px(6.))
            .accessibility_label(remove_label.clone())
            .tooltip(remove_label)
            .on_click(cx.listener(|this, _, window, cx| this.remove_active_band(window, cx)))
            .child(
                Icon::new(AssetIcon::Trash)
                    .with_size(px(16.))
                    .text_color(muted),
            );

        v_flex()
            .w_full()
            .pt(px(12.))
            .px(px(16.))
            .pb(px(16.))
            .gap(px(12.))
            .bg(design::card())
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        h_flex()
                            .items_baseline()
                            .gap(px(8.))
                            .child(
                                div()
                                    .text_size(px(TYPE_LABEL))
                                    .font_semibold()
                                    .text_color(foreground)
                                    .child(band_title),
                            )
                            .child(
                                div()
                                    .text_size(px(TYPE_SMALL))
                                    .text_color(muted)
                                    .child(type_name),
                            ),
                    )
                    .child(delete_button),
            )
            .child(
                h_flex()
                    .w_full()
                    .items_start()
                    .gap(px(24.))
                    .child(
                        v_flex()
                            .flex_basis(px(0.))
                            .flex_grow(0.6)
                            .flex_shrink(1.)
                            .min_w(px(140.))
                            .gap(px(6.))
                            .child(
                                div()
                                    .text_size(px(TYPE_SMALL))
                                    .font_medium()
                                    .line_height(relative(1.4))
                                    .text_color(muted)
                                    .child(self.t("editor:bands.filter")),
                            )
                            .child(
                                Select::new(&self.filter_select)
                                    .accessibility_label(type_label)
                                    .w_full()
                                    .h(px(36.))
                                    .px(px(10.))
                                    .rounded(px(6.))
                                    .bg(design::field())
                                    .border_color(design::input_border())
                                    .text_color(foreground)
                                    .text_size(px(TYPE_LABEL)),
                            ),
                    )
                    .child(
                        self.band_parameter_field(
                            self.t("editor:bands.frequency").to_string(),
                            Some("Hz"),
                            NumField::Frequency,
                            active.freq as f64,
                            MIN_FREQ as f64,
                            MAX_FREQ as f64,
                            &self.freq_slider,
                            self.tr_args("editor:bands.frequencyLabel", &[("number", &number)])
                                .to_string(),
                            false,
                            cx,
                        ),
                    )
                    .child({
                        let (min, max) = self.band_gain_range();
                        self.band_parameter_field(
                            self.t("editor:bands.gain").to_string(),
                            Some("dB"),
                            NumField::Gain,
                            active.gain,
                            min,
                            max,
                            &self.gain_slider,
                            self.tr_args("editor:bands.gainLabel", &[("number", &number)])
                                .to_string(),
                            true,
                            cx,
                        )
                    })
                    .child({
                        let (min, max) = self.q_range();
                        self.band_parameter_field(
                            "Q".to_string(),
                            None,
                            NumField::Q,
                            active.q,
                            min,
                            max,
                            &self.q_slider,
                            self.tr_args("editor:bands.q", &[("number", &number)])
                                .to_string(),
                            false,
                            cx,
                        )
                    }),
            )
    }

    #[allow(clippy::too_many_arguments)]
    fn band_parameter_field(
        &self,
        label: String,
        unit: Option<&'static str>,
        field: NumField,
        value: f64,
        min: f64,
        max: f64,
        slider: &Entity<SliderState>,
        slider_label: String,
        zero_mark: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let muted = design::muted();
        let number = (self.active_band + 1).to_string();
        let value_label = match field {
            NumField::Frequency => {
                self.tr_args("editor:bands.frequencyValue", &[("number", &number)])
            }
            NumField::Gain => self.tr_args("editor:bands.gainValue", &[("number", &number)]),
            NumField::Q => self.tr_args("editor:bands.qValue", &[("number", &number)]),
            NumField::Preamp => self.t("editor:preamp.gain"),
        }
        .to_string();
        let mut label_row = h_flex().items_baseline().gap(px(4.)).child(
            div()
                .text_size(px(TYPE_SMALL))
                .font_medium()
                .line_height(relative(1.4))
                .text_color(muted)
                .child(label),
        );
        if let Some(unit) = unit {
            label_row = label_row.child(
                div()
                    .text_size(px(TYPE_SMALL))
                    .font_medium()
                    .line_height(relative(1.4))
                    .text_color(muted)
                    .child(unit),
            );
        }
        v_flex()
            .flex_1()
            .min_w(px(0.))
            .gap(px(6.))
            .child(label_row)
            .child(
                v_flex()
                    .w_full()
                    .gap(px(8.))
                    .child(self.number_stepper(field, value_label, value, min, max, cx))
                    .child(self.slider_with_zero(
                        slider,
                        slider_label,
                        zero_mark,
                        if zero_mark && (max - min).abs() > 1e-9 {
                            ((0.0 - min) / (max - min)) as f32
                        } else {
                            0.5
                        },
                        cx,
                    )),
            )
    }

    fn number_stepper(
        &self,
        field: NumField,
        aria_label: String,
        value: f64,
        min: f64,
        max: f64,
        cx: &mut Context<Self>,
    ) -> Div {
        let width = if field == NumField::Preamp {
            px(128.)
        } else {
            px(0.)
        };
        let muted = design::muted();
        let foreground = design::text();
        let input = match field {
            NumField::Frequency => &self.freq_input,
            NumField::Gain => &self.gain_input,
            NumField::Q => &self.q_input,
            NumField::Preamp => &self.preamp_input,
        };
        let step_minus_disabled = value <= min + 1e-9;
        let step_plus_disabled = value >= max - 1e-9;
        let minus_opacity = if step_minus_disabled { 0.35 } else { 1.0 };
        let plus_opacity = if step_plus_disabled { 0.35 } else { 1.0 };

        let mut stepper = h_flex()
            .h(px(36.))
            .min_w(px(0.))
            .flex_shrink_0()
            .items_center()
            .p(px(2.))
            .rounded(px(6.))
            .border_1()
            .border_color(design::input_border())
            .bg(design::field())
            .overflow_hidden();
        if width > px(0.) {
            stepper = stepper.w(width);
        } else {
            stepper = stepper.flex_1();
        }

        stepper
            .child(
                Button::new(("step-minus", field as usize))
                    .ghost()
                    .disabled(step_minus_disabled)
                    .h(px(30.))
                    .w(px(30.))
                    .min_w(px(30.))
                    .flex_none()
                    .p(px(0.))
                    .rounded(px(0.))
                    .accessibility_label(
                        self.tr_args("shell:number.decrease", &[("label", &aria_label)]),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.step_field(field, -1, window, cx);
                    }))
                    .child(
                        Icon::new(AssetIcon::Minus)
                            .with_size(px(16.))
                            .text_color(muted)
                            .opacity(minus_opacity),
                    ),
            )
            .child(
                Input::new(input)
                    .aria_label(aria_label.clone())
                    .appearance(false)
                    .bordered(false)
                    .focus_bordered(false)
                    .flex_1()
                    .min_w(px(0.))
                    .h_full()
                    .px(px(4.))
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_size(px(TYPE_LABEL))
                    .text_color(foreground)
                    .text_align(TextAlign::Center),
            )
            .child(
                Button::new(("step-plus", field as usize))
                    .ghost()
                    .disabled(step_plus_disabled)
                    .h(px(30.))
                    .w(px(30.))
                    .min_w(px(30.))
                    .flex_none()
                    .p(px(0.))
                    .rounded(px(0.))
                    .accessibility_label(
                        self.tr_args("shell:number.increase", &[("label", &aria_label)]),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.step_field(field, 1, window, cx);
                    }))
                    .child(
                        Icon::new(AssetIcon::Plus)
                            .with_size(px(16.))
                            .text_color(muted)
                            .opacity(plus_opacity),
                    ),
            )
    }

    fn slider_with_zero(
        &self,
        slider: &Entity<SliderState>,
        label: String,
        zero_mark: bool,
        zero_fraction: f32,
        _cx: &mut Context<Self>,
    ) -> Div {
        let wrapper = div()
            .relative()
            .w_full()
            .h(px(24.))
            .child(Slider::new(slider).accessibility_label(label));
        if zero_mark {
            wrapper.child(
                div()
                    .absolute()
                    .left(relative(zero_fraction))
                    .top(px(7.))
                    .w(px(2.))
                    .h(px(10.))
                    .rounded(px(1.))
                    .bg(design::muted())
                    .opacity(0.55),
            )
        } else {
            wrapper
        }
    }

    fn render_main(&self, cx: &mut Context<Self>) -> Div {
        // Plain overflow (definite height) + scrollbar overlay: the graph
        // canvas sizes by percentage and needs a definite parent height,
        // which Scrollable's indefinite-height content would break.
        let mut left_pane = v_flex()
            .id("left-pane")
            .flex_1()
            .min_h(px(0.))
            .min_w(px(0.))
            .flex_col()
            .gap(px(16.))
            .overflow_y_scroll()
            .track_scroll(&self.left_pane_scroll);
        if self.show_graph {
            left_pane = left_pane.child(self.render_graph_card(cx));
        }
        left_pane = left_pane
            .child(self.render_preamp_card(cx))
            .child(self.render_bands_card(cx))
            .vertical_scrollbar(&self.left_pane_scroll);

        let mut column = v_flex()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .bg(design::background())
            .pt(px(56.))
            .px(px(24.))
            .pb(px(24.))
            .gap(px(24.))
            .child(self.render_header(cx));
        if self.debug_auto_discard {
            column = column.child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap(px(12.))
                    .px(px(20.))
                    .py(px(12.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(design::warning_foreground())
                    .bg(design::popover())
                    .child(
                        Icon::new(AssetIcon::CircleAlert)
                            .with_size(px(18.))
                            .flex_none()
                            .text_color(design::warning_foreground()),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(px(0.))
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(px(TYPE_LABEL))
                                    .font_semibold()
                                    .text_color(design::text())
                                    .child(self.t("editor:debug.title")),
                            )
                            .child(
                                div()
                                    .text_size(px(TYPE_SMALL))
                                    .text_color(design::muted())
                                    .child(self.t("editor:debug.description")),
                            ),
                    )
                    .child(
                        Button::new("debug-disable")
                            .secondary()
                            .h(px(32.))
                            .px(px(12.))
                            .rounded(px(6.))
                            .accessibility_label(self.t("editor:debug.disable"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.debug_auto_discard = false;
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .text_size(px(TYPE_SMALL))
                                    .font_medium()
                                    .child(self.t("editor:debug.disable")),
                            ),
                    ),
            );
        }
        column.child(left_pane)
    }

    fn window_control_label(&self, action: &str) -> SharedString {
        let language = self.translator.language();
        let text = match (language, action) {
            ("de", "minimize") => "Minimieren",
            ("de", "maximize") => "Maximieren",
            ("de", "close") => "Schließen",
            ("es", "minimize") => "Minimizar",
            ("es", "maximize") => "Maximizar",
            ("es", "close") => "Cerrar",
            ("fr", "minimize") => "Réduire",
            ("fr", "maximize") => "Agrandir",
            ("fr", "close") => "Fermer",
            ("pt-BR", "minimize") => "Minimizar",
            ("pt-BR", "maximize") => "Maximizar",
            ("pt-BR", "close") => "Fechar",
            ("ja", "minimize") => "最小化",
            ("ja", "maximize") => "最大化",
            ("ja", "close") => "閉じる",
            ("th", "minimize") => "ย่อ",
            ("th", "maximize") => "ขยาย",
            ("th", "close") => "ปิด",
            ("zh-CN", "minimize") => "最小化",
            ("zh-CN", "maximize") => "最大化",
            ("zh-CN", "close") => "关闭",
            (_, "minimize") => "Minimize",
            (_, "maximize") => "Maximize",
            _ => "Close",
        };
        SharedString::from(text)
    }

    fn render_titlebar(&self, _cx: &mut Context<Self>) -> Div {
        let muted = design::muted();
        let close_label = self.window_control_label("close");
        let maximize_label = self.window_control_label("maximize");
        let minimize_label = self.window_control_label("minimize");

        let close_button = Button::new("window-close")
            .ghost()
            .size(px(22.))
            .p(px(0.))
            .rounded_full()
            .accessibility_label(close_label)
            .on_click(|_, window, _| window.remove_window())
            .child(Icon::new(AssetIcon::X).with_size(px(14.)).text_color(muted));

        let maximize_button = Button::new("window-maximize")
            .ghost()
            .size(px(22.))
            .p(px(0.))
            .rounded_full()
            .accessibility_label(maximize_label)
            .on_click(|_, window, _| window.zoom_window())
            .child(
                Icon::new(AssetIcon::Square)
                    .with_size(px(13.))
                    .text_color(muted),
            );

        let minimize_button = Button::new("window-minimize")
            .ghost()
            .size(px(22.))
            .p(px(0.))
            .rounded_full()
            .accessibility_label(minimize_label)
            .on_click(|_, window, _| window.minimize_window())
            .child(
                Icon::new(AssetIcon::Minus)
                    .with_size(px(14.))
                    .text_color(muted),
            );

        let controls = h_flex()
            .items_center()
            .gap(px(8.))
            .pr(px(12.))
            .child(minimize_button)
            .child(maximize_button)
            .child(close_button);

        h_flex()
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .right(px(0.))
            .h(px(32.))
            .items_center()
            .child(
                div()
                    .id("titlebar-drag")
                    .window_control_area(WindowControlArea::Drag)
                    .flex_1()
                    .h_full()
                    .on_mouse_down(MouseButton::Left, |event, window, _| {
                        if event.click_count == 2 {
                            window.zoom_window();
                        } else {
                            window.start_window_move();
                        }
                    })
                    .on_mouse_down(MouseButton::Right, |event, window, _| {
                        window.show_window_menu(event.position);
                    }),
            )
            .child(controls)
    }
}

impl GlacierApp {
    fn sync_modal_focus(&mut self, window: &mut Window, cx: &mut App) {
        let active: Option<(&'static str, &FocusHandle)> = if self.confirm_dialog.is_some() {
            Some(("confirm", &self.confirm_focus))
        } else if self.melody_ui.rename_slot.is_some() {
            Some(("melody-rename", &self.melody_rename_focus))
        } else if self.trace_modal_kind.is_some() {
            Some(("trace", &self.trace_modal_focus))
        } else if self.melody_ui.chooser.is_some() {
            Some(("bank-chooser", &self.bank_chooser_focus))
        } else if self.profile_import.is_some() {
            Some(("profile-import", &self.profile_import_focus))
        } else if self.rename_from.is_some() {
            Some(("rename", &self.rename_focus))
        } else if self.device_chooser_open {
            Some(("device-chooser", &self.device_chooser_focus))
        } else if self.diagnostics_open {
            Some(("diagnostics", &self.diagnostics_focus))
        } else if self.draft_popover_open {
            Some(("draft-popover", &self.draft_popover_focus))
        } else {
            None
        };
        if active.is_some() && self.last_modal_focus.is_none() {
            self.modal_opener_focus = window.focused(cx);
        }
        if self.trace_modal_kind.is_some()
            && self.online.focus_search
            && self.confirm_dialog.is_none()
        {
            self.online.focus_search = false;
            if self.online.database.is_some() {
                let handle = self.trace_search_input.read(cx).focus_handle(cx);
                window.focus(&handle, cx);
            }
        }
        match active {
            Some((key, handle)) => {
                if !handle.contains_focused(window, cx) {
                    let modal_input = match key {
                        "trace" => Some(self.trace_search_input.read(cx).focus_handle(cx)),
                        "profile-import" => {
                            Some(self.profile_import_name_input.read(cx).focus_handle(cx))
                        }
                        "rename" => Some(self.rename_input.read(cx).focus_handle(cx)),
                        "diagnostics" => Some(self.diag_search_input.read(cx).focus_handle(cx)),
                        "melody-rename" => Some(self.melody_rename_input.read(cx).focus_handle(cx)),
                        _ => None,
                    };
                    let already_focused = window
                        .focused(cx)
                        .is_some_and(|focused| modal_input.as_ref() == Some(&focused));
                    if !already_focused {
                        match &modal_input {
                            Some(input) => window.focus(input, cx),
                            None => window.focus(handle, cx),
                        }
                    }
                }
                self.last_modal_focus = Some(key);
            }
            None => {
                if self.last_modal_focus.take().is_some() {
                    let target = self
                        .modal_opener_focus
                        .take()
                        .unwrap_or_else(|| self.root_focus.clone());
                    window.focus(&target, cx);
                    if window.focused(cx).as_ref() != Some(&target) {
                        window.focus(&self.root_focus, cx);
                    }
                }
            }
        }
    }
}

impl Render for GlacierApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(message) = self.pending_draft_error.take() {
            self.show_toast(message, ToastKind::Error, cx);
        }
        self.last_activity = Instant::now();
        self.idle_reclaimed = false;
        let compact = window.viewport_size().width < px(850.0);
        self.compact = compact;
        self.window_width = window.viewport_size().width;
        self.sync_modal_focus(window, cx);
        if self.compare_held.is_some() && !window.is_window_active() {
            // Losing window activation mid-hold (Alt+Tab) must not leave the
            // DAC bypassed or the hardware gate stuck.
            self.end_compare(window, cx);
        }
        if self.diagnostics_open && self.diag_follow {
            let count = crate::diagnostics::snapshot().len();
            if count != self.diag_seen_events {
                self.diag_seen_events = count;
                self.diag_log_scroll.scroll_to_bottom();
            }
        }
        let main = match self.active_tab {
            ActiveTab::Settings => self.render_settings_main(cx),
            ActiveTab::Profiles => self.render_profiles_main(cx),
            ActiveTab::Tuning => self.render_tuning_main(cx),
            ActiveTab::Device => self.render_device_main(cx),
            _ => self.render_main(cx),
        };
        let shell = if compact {
            v_flex()
                .size_full()
                .h_full()
                .min_h(px(0.))
                .child(v_flex().flex_1().min_h(px(0.)).child(main))
                .child(self.render_compact_nav(cx))
        } else {
            h_flex()
                .size_full()
                .h_full()
                .min_h(px(0.))
                .child(self.render_sidebar(cx))
                .child(main)
        };
        let mut root = div()
            .id("app-root")
            .track_focus(&self.root_focus)
            .size_full()
            .relative()
            .bg(design::background())
            .text_color(design::text())
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                if this.drag.is_none() {
                    this.update_graph_hover(event.position, cx);
                }
                this.on_graph_drag_move(
                    event.position,
                    event.pressed_button == Some(MouseButton::Left),
                    event.modifiers.shift,
                    window,
                    cx,
                );
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _event: &MouseUpEvent, _window, cx| {
                    if this.drag.take().is_some() {
                        this.sync_draft();
                        cx.notify();
                    }
                }),
            )
            .child(shell);
        if compact
            && self.floating_preview_shown
            && self.show_graph
            && self.active_tab == ActiveTab::Eq
        {
            root = root.child(self.render_floating_graph_preview(cx));
        }
        root.child(self.render_titlebar(cx))
            .child(self.render_toast(cx))
            .child(self.render_diagnostics_dialog(cx))
            .child(self.render_trace_modal(cx))
            .child(self.render_device_chooser(cx))
            .child(self.render_bank_chooser_modal(cx))
            .child(self.render_melody_rename_modal(cx))
            .child(self.render_profile_import_dialog(cx))
            .child(self.render_profile_rename_dialog(cx))
            .child(self.render_confirm_dialog(cx))
    }
}

impl GlacierApp {
    fn render_compact_nav(&self, cx: &mut Context<Self>) -> Div {
        let tabs = [
            (
                ActiveTab::Eq,
                AssetIcon::SlidersHorizontal,
                self.t("shell:sections.eq.label"),
            ),
            (
                ActiveTab::Tuning,
                AssetIcon::Target,
                self.t("shell:sections.tuning.label"),
            ),
            (
                ActiveTab::Profiles,
                AssetIcon::Folder,
                self.t("shell:sections.profiles.label"),
            ),
            (
                ActiveTab::Device,
                AssetIcon::Cpu,
                self.t("shell:sections.device.label"),
            ),
            (
                ActiveTab::Settings,
                AssetIcon::Settings,
                self.t("shell:sections.settings.label"),
            ),
        ];
        let mut nav = h_flex()
            .w_full()
            .h(px(56.))
            .flex_none()
            .items_center()
            .justify_around()
            .px(px(8.))
            .bg(design::background())
            .border_t_1()
            .border_color(design::border_medium());
        for (index, (tab, icon, label)) in tabs.into_iter().enumerate() {
            let active = self.active_tab == tab;
            let color = if active {
                design::primary()
            } else {
                design::muted()
            };
            nav = nav.child(
                Button::new(("compact-tab", index))
                    .ghost()
                    .selected(active)
                    .flex_1()
                    .h(px(48.))
                    .rounded(px(6.))
                    .accessibility_label(label.clone())
                    .on_click(cx.listener(move |this, _, _, cx| this.select_tab(tab, cx)))
                    .child(
                        v_flex()
                            .w_full()
                            .items_center()
                            .justify_center()
                            .gap(px(3.))
                            .child(Icon::new(icon).with_size(px(18.)).text_color(color))
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .font_weight(if active {
                                        FontWeight(600.)
                                    } else {
                                        FontWeight(500.)
                                    })
                                    .text_color(color)
                                    .child(label),
                            ),
                    ),
            );
        }
        nav
    }

    fn render_floating_graph_preview(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = GraphColors::from_app(cx);
        let curve = self.curve.clone();
        let band_curves = self.band_curves.clone();
        let traces = self.editor_graph_traces();
        let peq = self.peq.clone();
        let mono_font = cx.theme().mono_font_family.clone();
        let canvas = canvas(
            |_, _, _| {},
            move |bounds, _, window, cx| {
                let scene = GraphScene {
                    peq: &peq,
                    curve: &curve,
                    band_curves: &band_curves,
                    traces: &traces,
                    active_band: usize::MAX,
                    show_handles: false,
                    colors,
                    mono_font: mono_font.clone(),
                };
                graph::paint_graph(bounds, scene, window, cx);
            },
        )
        .size_full();
        let label = self.t("shell:graph.scroll");
        div()
            .id("floating-graph-preview-wrapper")
            .absolute()
            .bottom(px(68.))
            .right(px(16.))
            .w(px(260.))
            .h(px(160.))
            .rounded(px(10.))
            .border_1()
            .border_color(design::border_medium())
            .bg(design::card())
            .p(px(8.))
            .shadow_lg()
            .overflow_hidden()
            .child(
                Button::new("floating-graph-preview")
                    .ghost()
                    .w_full()
                    .h_full()
                    .p(px(0.))
                    .rounded(px(6.))
                    .accessibility_label(label)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.floating_preview_shown = false;
                        this.floating_preview_seq = this.floating_preview_seq.wrapping_add(1);
                        this.left_pane_scroll.set_offset(point(px(0.), px(0.)));
                        cx.notify();
                    }))
                    .child(canvas),
            )
            .into_any_element()
    }
}

/// Numeric field text: accepts a decimal comma like the TS parser.
fn parse_numeric_input(text: &str) -> Option<f64> {
    let trimmed = text.trim();
    let normalized = if trimmed.contains(',') && !trimmed.contains('.') {
        trimmed.replace(',', ".")
    } else {
        trimmed.to_string()
    };
    normalized
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
}

/// Avoid displaying negative zero ("-0.00") for values that round to 0.
fn normalize_zero(value: f64) -> f64 {
    if value.abs() < 0.005 { 0.0 } else { value }
}

fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

fn language_select_items(translator: &Translator) -> Vec<SharedString> {
    let mut items = Vec::with_capacity(LANGUAGES.len() + 1);
    items.push(translator.t("settings:language.system"));
    items.extend(LANGUAGES.iter().map(|(_, name)| SharedString::from(*name)));
    items
}

fn language_preference_at(index: usize) -> &'static str {
    if index == 0 {
        SYSTEM_LANGUAGE
    } else {
        LANGUAGES
            .get(index - 1)
            .map_or(SYSTEM_LANGUAGE, |(code, _)| *code)
    }
}

fn language_preference_index(preference: &str) -> usize {
    (0..LANGUAGES.len() + 1)
        .find(|index| language_preference_at(*index) == preference)
        .unwrap_or(0)
}

fn language_label(preference: &str, translator: &Translator) -> SharedString {
    if preference == SYSTEM_LANGUAGE {
        translator.t("settings:language.system")
    } else {
        LANGUAGES
            .iter()
            .find(|(code, _)| *code == preference)
            .map_or_else(
                || translator.t("settings:language.system"),
                |(_, name)| SharedString::from(*name),
            )
    }
}

fn language_preference_from_label(label: &str, translator: &Translator) -> Option<&'static str> {
    if translator.text("settings:language.system", &[]) == label {
        return Some(SYSTEM_LANGUAGE);
    }
    LANGUAGES
        .iter()
        .find(|(_, name)| *name == label)
        .map(|(code, _)| *code)
}

fn theme_locale_key(theme_id: &str) -> &'static str {
    match theme_id {
        "auto" => "settings:themes.autoSystemTheme",
        "tokyo-night-storm" => "settings:themes.tokyoNightStorm",
        "tokyo-night-day" => "settings:themes.tokyoNightDayLight",
        "nord" => "settings:themes.nord",
        "dracula" => "settings:themes.dracula",
        "gruvbox" => "settings:themes.gruvboxDark",
        "catppuccin-mocha" => "settings:themes.catppuccinMocha",
        "catppuccin-latte" => "settings:themes.catppuccinLatteLight",
        _ => "settings:themes.tokyoNight",
    }
}

fn theme_select_items(translator: &Translator) -> Vec<SharedString> {
    theme::theme_options()
        .into_iter()
        .map(|id| translator.t(theme_locale_key(id)))
        .collect()
}

fn theme_label(theme_id: &str, translator: &Translator) -> SharedString {
    translator.t(theme_locale_key(theme::normalize_theme(theme_id)))
}

fn theme_preference_index(theme_id: &str) -> usize {
    let normalized = theme::normalize_theme(theme_id);
    theme::theme_options()
        .into_iter()
        .position(|id| id == normalized)
        .unwrap_or(1)
}

fn theme_id_from_label(label: &str, translator: &Translator) -> Option<&'static str> {
    theme::theme_options()
        .into_iter()
        .find(|id| translator.text(theme_locale_key(id), &[]) == label)
}
