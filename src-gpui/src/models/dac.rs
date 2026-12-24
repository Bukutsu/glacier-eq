// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! The DAC: finding it, staying connected, and the one operation that may run
//! on it at a time. What the operations do is split by subject below.

mod compare;
mod controls;
mod eq;
mod live;

use std::collections::BTreeMap;

use futures::StreamExt as _;
use glacier_app::connection::{Reconnect, find_again};
use glacier_app::controls::Reading;
use glacier_app::editor::Target;
use glacier_core::device::{Controls, Device, DeviceIdentity, Progress};
use glacier_core::{DeviceError, PEQData};
use glacier_platform::clock::{Duration, Instant};
use glacier_platform::dac::{self, Session, emulated};
use gpui_kit::*;

pub use eq::PULLED_NAME;

use self::compare::Compare;
use super::{Editor, Profiles, Settings};
use crate::diagnostics::{Level, record};
use crate::i18n::{t, tr};
use crate::ui::{Notice, NoticeKind};

/// How long to wait for a DAC that restarts after a save.
const RECONNECT_LIMIT: Duration = Duration::from_secs(15);

pub enum Link {
    Offline,
    Connecting,
    Connected(Box<Connected>),
    /// The DAC restarted on purpose and should be back in a moment.
    Reconnecting {
        target: DeviceIdentity,
        deadline: Instant,
        /// The editor's revision when the DAC left. If it is still the same
        /// on return, the DAC's EQ may replace the editor's.
        revision: u64,
    },
}

/// Everything known about the DAC while it is connected.
pub struct Connected {
    pub device: Device,
    pub firmware: Option<String>,
    /// The EQ stored on the DAC, as far as we know.
    pub saved: Option<PEQData>,
    /// The EQ it plays now, which differs from `saved` during live apply.
    playing: Option<PEQData>,
    /// The user EQ bank the editor is working on.
    pub bank: Option<u8>,
    pub bank_names: BTreeMap<u8, String>,
    pub controls: Reading,
    /// The last failed operation on banks or controls, shown next to them.
    pub problem: Option<SharedString>,
    /// Melody live editing stops after a failure until the bank is reopened.
    live_paused: bool,
    /// Live apply leaves this revision of the EQ alone: sending it failed, or
    /// the user asked to hear it without saving it.
    live_skips: Option<u64>,
    compare: Option<Compare>,
}

impl Connected {
    fn new(device: Device) -> Self {
        Self {
            device,
            firmware: None,
            saved: None,
            playing: None,
            bank: None,
            bank_names: BTreeMap::new(),
            controls: Reading::default(),
            problem: None,
            live_paused: false,
            live_skips: None,
            compare: None,
        }
    }

    pub fn has_eq(&self) -> bool {
        self.device.profile.protocol.has_hardware_eq()
    }

    pub fn family(&self) -> Option<Controls> {
        self.device.profile.controls
    }

    pub fn is_emulated(&self) -> bool {
        emulated::is_emulated(&self.device.path)
    }

    /// The user EQ banks, if there is more than one to choose from.
    pub fn banks(&self) -> &'static [u8] {
        match self.device.profile.protocol.user_eq_slots() {
            banks @ [_, _, ..] => banks,
            _ => &[],
        }
    }

    /// The number the user knows a bank by.
    pub fn bank_number(&self, bank: u8) -> usize {
        self.banks()
            .iter()
            .position(|candidate| *candidate == bank)
            .map_or(1, |index| index + 1)
    }

    pub fn bank_title(&self, bank: u8) -> SharedString {
        let number = self.bank_number(bank).to_string();
        tr("device:melodyBanks.editorName", &[("number", &number)])
    }
}

struct Busy {
    step: Option<Progress>,
    /// Quick background work, such as live apply, shows no progress bar.
    visible: bool,
}

pub struct Dac {
    settings: Entity<Settings>,
    editor: Entity<Editor>,
    profiles: Entity<Profiles>,
    link: Link,
    found: Vec<Device>,
    busy: Option<Busy>,
    /// Changes with every connect and disconnect, so that the result of an
    /// operation never lands in a later session.
    session: u64,
    live: Option<Task<()>>,
    _poll: Task<()>,
    _editor: Subscription,
    _settings: Subscription,
}

impl EventEmitter<Notice> for Dac {}

impl Dac {
    pub fn new(
        settings: Entity<Settings>,
        editor: Entity<Editor>,
        profiles: Entity<Profiles>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            link: Link::Offline,
            found: Vec::new(),
            busy: None,
            session: 0,
            live: None,
            _poll: Self::poll(cx),
            _editor: cx.observe(&editor, |this, _, cx| this.schedule_live(cx)),
            _settings: cx.observe(&settings, |this, _, cx| this.schedule_live(cx)),
            settings,
            editor,
            profiles,
        }
    }

    pub fn link(&self) -> &Link {
        &self.link
    }

    pub fn connected(&self) -> Option<&Connected> {
        match &self.link {
            Link::Connected(connected) => Some(connected),
            _ => None,
        }
    }

    fn connected_mut(&mut self) -> Option<&mut Connected> {
        match &mut self.link {
            Link::Connected(connected) => Some(connected),
            _ => None,
        }
    }

    /// Whether the user has to wait before starting something else.
    pub fn is_busy(&self) -> bool {
        self.busy.is_some() || self.is_comparing()
    }

    #[cfg(test)]
    pub(crate) fn set_progress_for_test(&mut self, step: Option<Progress>) {
        self.busy = Some(Busy {
            step,
            visible: true,
        });
    }

    #[cfg(test)]
    pub(crate) fn clear_progress_for_test(&mut self) {
        self.busy = None;
    }

    /// The step of the running operation: `None` when there is none to show,
    /// `Some(None)` before its first step.
    pub fn progress(&self) -> Option<Option<Progress>> {
        self.busy
            .as_ref()
            .filter(|busy| busy.visible)
            .map(|busy| busy.step)
    }

    /// DACs to choose from. Debug builds add the emulated dummy.
    pub fn choices(&self) -> Vec<Device> {
        let mut choices = self.found.clone();
        if cfg!(debug_assertions) {
            choices.extend(emulated::devices().into_iter().next());
        }
        choices
    }

    /// Whether `session` from `session_id` is still the current one.
    pub fn is_session(&self, session: u64) -> bool {
        self.session == session && self.connected().is_some()
    }

    pub fn session_id(&self) -> u64 {
        self.session
    }

    // ── Finding DACs ──────────────────────────────────────────────────────

    /// Looks for DACs in the background for as long as the app runs.
    fn poll(cx: &mut Context<Self>) -> Task<()> {
        if cx.is_test() {
            return Task::ready(());
        }
        cx.spawn(async move |this, cx| {
            loop {
                let Ok(skip) = this.read_with(cx, |this, _| this.is_still_plugged_in()) else {
                    return;
                };
                if !skip {
                    let scan = Self::scan_task(cx).await;
                    if this.update(cx, |this, cx| this.scanned(scan, cx)).is_err() {
                        return;
                    }
                }
                let Ok(wait) = this.read_with(cx, |this, _| match this.link {
                    Link::Reconnecting { .. } => 750,
                    _ => 3_000,
                }) else {
                    return;
                };
                cx.background_executor()
                    .timer(Duration::from_millis(wait))
                    .await;
            }
        })
    }

    /// A full HID scan costs dozens of system calls. While the connected DAC's
    /// device node exists there is nothing new to learn from one.
    fn is_still_plugged_in(&self) -> bool {
        self.connected()
            .is_some_and(|connected| std::path::Path::new(&connected.device.path).exists())
    }

    fn scan_task(cx: &AsyncApp) -> Task<Result<Vec<Device>, DeviceError>> {
        // The browser's device list only exists on the main thread.
        #[cfg(target_family = "wasm")]
        return cx.foreground_executor().spawn(async { dac::scan() });
        #[cfg(not(target_family = "wasm"))]
        cx.background_executor().spawn(async { dac::scan() })
    }

    /// Scans because the user asked to.
    pub fn scan(&mut self, cx: &mut Context<Self>) {
        #[cfg(target_family = "wasm")]
        dac::request_access();
        cx.spawn(async move |this, cx| {
            let result = Self::scan_task(cx).await;
            let _ = this.update(cx, |this, cx| {
                let notice = match &result {
                    Ok(found) => {
                        let count = (found.len() + usize::from(cfg!(debug_assertions))).to_string();
                        Notice::success(tr("device:scanDevices.foundDevices", &[("count", &count)]))
                    }
                    Err(error) => Notice::error(tr(
                        "device:scanDevices.scanFailed",
                        &[("error", &error.to_string())],
                    )),
                };
                cx.emit(notice);
                this.scanned(result, cx);
            });
        })
        .detach();
    }

    fn scanned(&mut self, scan: Result<Vec<Device>, DeviceError>, cx: &mut Context<Self>) {
        let found = match scan {
            Ok(found) => found,
            Err(error) => {
                record(
                    Level::Warn,
                    "device",
                    format!("Device scan failed: {error}"),
                );
                return;
            }
        };
        let same = |a: &[Device], b: &[Device]| {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.identity() == b.identity())
        };
        if !same(&self.found, &found) {
            self.found = found;
            cx.notify();
        }
        match &self.link {
            Link::Connected(connected) if self.busy.is_none() && !connected.is_emulated() => {
                let identity = connected.device.identity();
                if !self
                    .found
                    .iter()
                    .any(|device| device.identity() == identity)
                {
                    self.disconnect(cx);
                }
            }
            Link::Reconnecting { .. } => self.try_reconnect(cx),
            _ => {}
        }
    }

    fn try_reconnect(&mut self, cx: &mut Context<Self>) {
        let Link::Reconnecting {
            target,
            deadline,
            revision,
        } = &self.link
        else {
            return;
        };
        let candidates = if emulated::is_emulated(&target.path) {
            emulated::devices()
        } else {
            self.found.clone()
        };
        let expired = Instant::now() >= *deadline;
        match find_again(&candidates, target) {
            Reconnect::Found(device) if !expired => {
                let revision = *revision;
                self.open(device, revision, cx);
            }
            Reconnect::Missing if !expired => {}
            _ => {
                self.link = Link::Offline;
                cx.emit(Notice::error(t(
                    "device:useDevicePolling.chooseAMatchingDacToReconnect",
                )));
                cx.notify();
            }
        }
    }

    // ── Connecting ────────────────────────────────────────────────────────

    pub fn connect(&mut self, device: Device, cx: &mut Context<Self>) {
        if self.is_busy() || self.editor.read(cx).has_pending_draft() {
            return;
        }
        if self.connected().is_some() {
            self.close(cx);
        }
        self.link = Link::Offline;
        let revision = self.editor.read(cx).document().revision();
        self.open(device, revision, cx);
    }

    fn open(&mut self, device: Device, revision: u64, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        struct Opened {
            eq: Option<(PEQData, Vec<String>)>,
            firmware: Result<Option<String>, DeviceError>,
            controls: Result<Reading, DeviceError>,
            bank_names: BTreeMap<u8, String>,
        }
        let identity = device.identity();
        let has_eq = device.profile.protocol.has_hardware_eq();
        let auto_read = self.settings.read(cx).get().auto_pull_on_connect;
        // A DAC that is still restarting refuses its first few connections.
        let restarting = matches!(self.link, Link::Reconnecting { .. });
        if !restarting {
            self.link = Link::Connecting;
        }
        self.session += 1;
        let session = self.session;
        self.start(
            identity,
            true,
            cx,
            true,
            async move |dac| {
                Ok(Opened {
                    eq: if has_eq && auto_read {
                        Some(dac.read_eq().await?)
                    } else {
                        None
                    },
                    firmware: dac.firmware_version().await,
                    controls: glacier_app::controls::read(dac).await,
                    bank_names: controls::read_bank_names(dac).await.unwrap_or_default(),
                })
            },
            move |this, result, cx| {
                if this.session != session {
                    return;
                }
                let opened = match result {
                    Ok(opened) => opened,
                    Err(error) if restarting => {
                        // The next scan tries again until the deadline.
                        record(
                            Level::Warn,
                            "device",
                            format!("Reconnect attempt failed: {error}"),
                        );
                        return;
                    }
                    Err(error) => {
                        this.link = Link::Offline;
                        this.fail("device:useDeviceSession.couldNotConnect", error, cx);
                        return;
                    }
                };
                let name = device.profile.name;
                record(Level::Info, "device", format!("Connected to DAC: {name}"));
                let target = Target::from(device.profile);
                // Ask before fitting the editor to this DAC, which may change it.
                let replace = this.is_untouched(revision, cx);
                let mut connected = Connected::new(device);
                connected.bank_names = opened.bank_names;
                let mut problem = None;
                match opened.firmware {
                    Ok(version) => connected.firmware = version,
                    Err(_) => problem = Some(t("device:deviceView.firmwareReadFailed")),
                }
                match opened.controls {
                    Ok(controls) => connected.controls = controls,
                    Err(error) => {
                        record(
                            Level::Error,
                            "device",
                            format!("Failed to read controls: {error}"),
                        );
                        problem = Some(t("device:deviceView.controlsLoadFailed"));
                    }
                }
                this.link = Link::Connected(Box::new(connected));
                this.editor
                    .update(cx, |editor, cx| editor.retarget(target, cx));
                let mut message = tr(
                    "device:useDeviceSession.connectedToDevice",
                    &[("devName", name)],
                );
                if let Some((eq, warnings)) = opened.eq {
                    message = with_warnings("device:pullEq.completionWarnings", message, &warnings);
                    this.take_eq(&eq, replace, cx);
                }
                cx.emit(match problem {
                    Some(problem) => Notice::error(problem),
                    None => Notice::success(message),
                });
                cx.notify();
            },
        );
    }

    pub fn disconnect(&mut self, cx: &mut Context<Self>) {
        let Some(connected) = self.connected() else {
            return;
        };
        let emulated = connected.is_emulated();
        let name = if !connected.device.profile.name.is_empty() {
            connected.device.profile.name.to_string()
        } else {
            connected.device.product_string.clone()
        };
        let message = if emulated {
            t("device:useDeviceSession.disconnected")
        } else if !name.is_empty() {
            format!(
                "{} — {name}",
                t("device:useDeviceSession.deviceDisconnected")
            )
            .into()
        } else {
            t("device:useDeviceSession.deviceDisconnected")
        };
        self.close(cx);
        cx.emit(Notice::new(NoticeKind::Info, message));
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.link = Link::Offline;
        self.session += 1;
        self.live = None;
        self.editor.update(cx, |editor, cx| {
            editor.set_preview(None, cx);
            editor.retarget(Target::default(), cx);
        });
        cx.notify();
    }

    /// The DAC drops off USB now and comes back by itself.
    fn expect_restart(&mut self, cx: &mut Context<Self>) {
        let Some(connected) = self.connected() else {
            return;
        };
        let target = connected.device.identity();
        self.close(cx);
        self.link = Link::Reconnecting {
            target,
            deadline: Instant::now() + RECONNECT_LIMIT,
            revision: self.editor.read(cx).document().revision(),
        };
    }

    // ── Running operations ────────────────────────────────────────────────

    /// Runs one operation on the connected DAC, then hands over its result
    /// unless the DAC was disconnected in the meantime. Returns whether it
    /// started: only one operation runs at a time. An operation that has
    /// started always finishes; half a write would be worse than a late one.
    fn run<T: Send + 'static>(
        &mut self,
        visible: bool,
        cx: &mut Context<Self>,
        operation: impl AsyncFnOnce(&mut Session<'_>) -> Result<T, DeviceError> + Send + 'static,
        done: impl FnOnce(&mut Self, Result<T, DeviceError>, &mut Context<Self>) + 'static,
    ) -> bool {
        let Some(connected) = self.connected() else {
            return false;
        };
        let identity = connected.device.identity();
        let session = self.session;
        self.start(
            identity,
            visible,
            cx,
            false,
            operation,
            move |this, result, cx| {
                if this.is_session(session) {
                    done(this, result, cx);
                }
            },
        )
    }

    fn start<T: Send + 'static>(
        &mut self,
        identity: DeviceIdentity,
        visible: bool,
        cx: &mut Context<Self>,
        // Opening for the first time also starts an emulated DAC afresh.
        probe: bool,
        operation: impl AsyncFnOnce(&mut Session<'_>) -> Result<T, DeviceError> + Send + 'static,
        done: impl FnOnce(&mut Self, Result<T, DeviceError>, &mut Context<Self>) + 'static,
    ) -> bool {
        if self.busy.is_some() {
            return false;
        }
        self.busy = Some(Busy {
            step: None,
            visible,
        });
        cx.notify();
        let (steps, mut progress) = futures::channel::mpsc::unbounded();
        let work = move || async move {
            if probe {
                dac::probe(&identity).await?;
            }
            let report = |step| {
                let _ = steps.unbounded_send(step);
            };
            dac::with_session(&identity, &report, operation).await
        };
        // WebHID lives on the main thread and suspends. Native HID blocks, so
        // it gets a background thread and never suspends.
        #[cfg(target_family = "wasm")]
        let work = cx.foreground_executor().spawn(work());
        #[cfg(not(target_family = "wasm"))]
        let work = cx.background_spawn(async move { glacier_core::device::block_on(work()) });
        cx.spawn(async move |this, cx| {
            while let Some(step) = progress.next().await {
                let _ = this.update(cx, |this, cx| {
                    if let Some(busy) = &mut this.busy {
                        busy.step = Some(step);
                        cx.notify();
                    }
                });
            }
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = None;
                done(this, result, cx);
                this.schedule_live(cx);
                cx.notify();
            });
        })
        .detach();
        true
    }

    /// Reports a failed operation, and drops the connection if the DAC is
    /// what went missing.
    fn fail(&mut self, key: &str, error: DeviceError, cx: &mut Context<Self>) {
        record(Level::Error, "device", error.to_string());
        let message = if error.is_permission_denied() {
            t("device:useDeviceSession.permissionDenied")
        } else {
            let error = error.to_string();
            tr(key, &[("error", &error), ("err", &error)])
        };
        if error.is_disconnected() && self.connected().is_some() {
            self.close(cx);
        }
        cx.emit(Notice::error(message));
    }
}

fn with_warnings(key: &str, message: SharedString, warnings: &[String]) -> SharedString {
    if warnings.is_empty() {
        return message;
    }
    record(
        Level::Info,
        "device",
        format!("DAC warnings: {}", warnings.join("; ")),
    );
    let warnings = warnings.join(" · ");
    tr(key, &[("message", &message), ("warnings", &warnings)])
}
