// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Device operations shared by every build: one typed command/outcome
//! surface over the native glacier-platform::hid transport or the browser
//! WebHID transport at the bottom of this file. Frontends only translate
//! outcomes into their own snapshot types.

use std::sync::Arc;
#[cfg(target_family = "wasm")]
use std::sync::atomic::{AtomicU8, Ordering};
#[cfg(not(target_family = "wasm"))]
use std::time::Duration;

use glacier_app::sim::SimDevice;
use glacier_core::device::families::cayin::Ru3Control;
use glacier_core::device::session::{DeviceCommand, DeviceOutcome};
use glacier_core::device::{Controls, get_supported_device_with_name};
use glacier_core::eq::PEQData;

#[cfg(target_family = "wasm")]
use glacier_core::device::DeviceProfile;
#[cfg(target_family = "wasm")]
use glacier_core::device::DeviceSession;
#[cfg(target_family = "wasm")]
use glacier_core::device::profile::SupportedDeviceInfo;
#[cfg(target_family = "wasm")]
use wasm_bindgen::JsCast as _;

pub use glacier_app::progress::OpProgress;
pub use glacier_core::device::DeviceIdentity;
#[cfg(target_family = "wasm")]
static NONCE: AtomicU8 = AtomicU8::new(0);

pub struct UtilitySnapshot {
    pub supported: bool,
    pub filter_mode: String,
    pub amp_mode_class_ab: bool,
    pub high_gain_mode: bool,
    pub mic_volume_db: i32,
    pub channel_balance: i32,
}

pub struct PushOutcome {
    pub committed: PEQData,
    pub warnings: Vec<String>,
    pub restarts: bool,
}

pub type Ja11ReadResults = Vec<(String, Result<u8, String>)>;
pub type CayinReadResults = Vec<(String, Result<i16, String>)>;

#[cfg(not(target_family = "wasm"))]
fn elevated_notice() -> impl Fn() {
    || {
        crate::diagnostics::record(
            crate::diagnostics::Level::Info,
            "device",
            "Using the opt-in elevated HID helper because direct USB access was denied; installing the udev rule avoids elevation.".to_string(),
        )
    }
}

/// Run one typed command over whichever transport this build has: the
/// native HID transport (glacier-platform) or WebHID in the browser.
async fn execute(
    identity: &DeviceIdentity,
    progress: Option<Arc<OpProgress>>,
    command: DeviceCommand,
) -> Result<DeviceOutcome, String> {
    #[cfg(target_family = "wasm")]
    {
        web_execute(identity, progress, command).await
    }
    #[cfg(not(target_family = "wasm"))]
    {
        let progress_cb = |message: &str, percentage: f32| {
            if let Some(shared) = &progress {
                shared.set(message, percentage);
            }
        };
        let notice = elevated_notice();
        let hooks = glacier_platform::hid::Hooks {
            progress: Some(&progress_cb),
            on_elevated_spawn: Some(&notice),
        };
        glacier_platform::hid::execute(identity, &hooks, command)
    }
}

async fn sleep_ms(identity: &DeviceIdentity, ms: u64) {
    #[cfg(target_family = "wasm")]
    web_sleep(identity, ms).await;
    #[cfg(not(target_family = "wasm"))]
    {
        let _ = identity;
        std::thread::sleep(Duration::from_millis(ms));
    }
}

#[cfg(not(target_family = "wasm"))]
pub fn scan_devices() -> Result<Vec<SimDevice>, String> {
    Ok(glacier_platform::hid::scan()?
        .into_iter()
        .map(|found| {
            let mut device = SimDevice::from_profile(found.profile);
            device.path = found.path;
            device.is_dummy = false;
            device.manufacturer = found.manufacturer;
            device.product_string = found.product_string;
            device.profile_name = found.profile_name;
            device
        })
        .collect())
}

pub async fn probe(identity: &DeviceIdentity) -> Result<(), String> {
    #[cfg(target_family = "wasm")]
    {
        let transport = web_transport(identity)?;
        let pending = transport.call_promise("open", &[])?;
        wasm_bindgen_futures::JsFuture::from(pending)
            .await
            .map_err(js_error)?;
        Ok(())
    }
    #[cfg(not(target_family = "wasm"))]
    {
        let notice = elevated_notice();
        let hooks = glacier_platform::hid::Hooks {
            progress: None,
            on_elevated_spawn: Some(&notice),
        };
        glacier_platform::hid::probe(identity, &hooks)
    }
}

fn to_snapshot(state: glacier_core::device::DacUtilityState) -> UtilitySnapshot {
    UtilitySnapshot {
        supported: state.supported,
        filter_mode: state.filter_mode,
        amp_mode_class_ab: state.amp_mode_class_ab,
        high_gain_mode: state.high_gain_mode,
        mic_volume_db: i32::from(state.mic_volume_db),
        channel_balance: i32::from(state.channel_balance),
    }
}

fn into_read(outcome: DeviceOutcome) -> Result<(PEQData, Vec<String>), String> {
    match outcome {
        DeviceOutcome::Read(read) => Ok((read.peq, read.warnings)),
        _ => Err("Unexpected outcome from device read".into()),
    }
}

fn into_write(outcome: DeviceOutcome) -> Result<PushOutcome, String> {
    match outcome {
        DeviceOutcome::Write(write) => Ok(PushOutcome {
            committed: write.committed,
            warnings: write.warnings,
            restarts: write.restarts,
        }),
        _ => Err("Unexpected outcome from device write".into()),
    }
}

fn into_utility(outcome: DeviceOutcome) -> Result<UtilitySnapshot, String> {
    match outcome {
        DeviceOutcome::Utility(state) => Ok(to_snapshot(state)),
        _ => Err("Unexpected outcome from device control".into()),
    }
}

fn into_control(outcome: DeviceOutcome) -> Result<Option<u8>, String> {
    match outcome {
        DeviceOutcome::Control(value) => Ok(value),
        _ => Err("Unexpected outcome from device control".into()),
    }
}

fn into_setting(outcome: DeviceOutcome) -> Result<Option<i16>, String> {
    match outcome {
        DeviceOutcome::Setting(value) => Ok(value),
        _ => Err("Unexpected outcome from device setting".into()),
    }
}

fn into_name(outcome: DeviceOutcome, what: &str) -> Result<String, String> {
    match outcome {
        DeviceOutcome::Name(name) => Ok(name),
        _ => Err(format!("Unexpected outcome from {what}")),
    }
}

fn into_firmware(outcome: DeviceOutcome) -> Result<Option<String>, String> {
    match outcome {
        DeviceOutcome::Firmware(version) => Ok(version),
        _ => Err("Unexpected outcome from firmware read".into()),
    }
}

fn into_restarts(outcome: DeviceOutcome) -> Result<bool, String> {
    match outcome {
        DeviceOutcome::Restarts(restarts) => Ok(restarts),
        _ => Err("Unexpected outcome from EQ reset".into()),
    }
}

pub async fn read_eq(
    identity: &DeviceIdentity,
    progress: Option<Arc<OpProgress>>,
) -> Result<(PEQData, Vec<String>), String> {
    into_read(execute(identity, progress, DeviceCommand::Pull).await?)
}

pub async fn persistent_push(
    identity: &DeviceIdentity,
    peq: PEQData,
    skip_verification: bool,
    melody_slot: Option<u8>,
    fiio_slot: Option<u8>,
    progress: Option<Arc<OpProgress>>,
) -> Result<PushOutcome, String> {
    into_write(
        execute(
            identity,
            progress,
            DeviceCommand::Push {
                peq,
                skip_verification,
                melody_slot,
                fiio_slot,
            },
        )
        .await?,
    )
}

/// Volatile apply with backup/rollback: writes the DAC's RAM only (no
/// flash commit), restoring the previous state if the write fails.
pub async fn apply_ram(
    identity: &DeviceIdentity,
    peq: PEQData,
) -> Result<(PEQData, Vec<String>), String> {
    let outcome = into_write(execute(identity, None, DeviceCommand::Apply { peq }).await?)?;
    Ok((outcome.committed, outcome.warnings))
}

pub async fn live_apply(
    identity: &DeviceIdentity,
    peq: PEQData,
    melody_slot: Option<u8>,
) -> Result<(PEQData, Vec<String>), String> {
    let outcome = into_write(
        execute(
            identity,
            None,
            DeviceCommand::LiveApply { peq, melody_slot },
        )
        .await?,
    )?;
    Ok((outcome.committed, outcome.warnings))
}

pub async fn firmware_version(identity: &DeviceIdentity) -> Result<Option<String>, String> {
    into_firmware(execute(identity, None, DeviceCommand::Firmware).await?)
}

pub async fn utility_status(identity: &DeviceIdentity) -> Result<UtilitySnapshot, String> {
    into_utility(execute(identity, None, DeviceCommand::UtilityStatus).await?)
}

pub async fn set_filter_mode(
    identity: &DeviceIdentity,
    mode: &str,
) -> Result<UtilitySnapshot, String> {
    into_utility(
        execute(
            identity,
            None,
            DeviceCommand::FilterMode {
                mode: mode.to_string(),
            },
        )
        .await?,
    )
}

pub async fn set_amp_mode(
    identity: &DeviceIdentity,
    class_ab: bool,
) -> Result<UtilitySnapshot, String> {
    into_utility(execute(identity, None, DeviceCommand::AmpMode { class_ab }).await?)
}

pub async fn set_gain_mode(
    identity: &DeviceIdentity,
    high: bool,
) -> Result<UtilitySnapshot, String> {
    into_utility(execute(identity, None, DeviceCommand::GainMode { high }).await?)
}

pub async fn set_mic_volume(identity: &DeviceIdentity, db: i8) -> Result<UtilitySnapshot, String> {
    into_utility(execute(identity, None, DeviceCommand::MicVolume { db }).await?)
}

pub async fn set_balance(
    identity: &DeviceIdentity,
    balance: i8,
) -> Result<UtilitySnapshot, String> {
    into_utility(execute(identity, None, DeviceCommand::Balance { balance }).await?)
}

pub async fn reset_eq(
    identity: &DeviceIdentity,
    melody_slot: Option<u8>,
    fiio_slot: Option<u8>,
) -> Result<bool, String> {
    into_restarts(
        execute(
            identity,
            None,
            DeviceCommand::ResetEq {
                melody_slot,
                fiio_slot,
            },
        )
        .await?,
    )
}

pub async fn reset_controls(identity: &DeviceIdentity) -> Result<UtilitySnapshot, String> {
    let cayin = get_supported_device_with_name(
        identity.vendor_id,
        identity.product_id,
        Some(&identity.profile_name),
    )
    .is_some_and(|profile| profile.controls == Some(Controls::Cayin));
    if cayin {
        // Cayin has no reset-controls command; its reset is utility-scoped,
        // so reset first and then read the utility state back.
        execute(identity, None, DeviceCommand::CayinReset { factory: false }).await?;
        return into_utility(execute(identity, None, DeviceCommand::UtilityStatus).await?);
    }
    into_utility(execute(identity, None, DeviceCommand::ResetControls).await?)
}

pub async fn factory_reset(identity: &DeviceIdentity) -> Result<(), String> {
    execute(identity, None, DeviceCommand::FactoryReset).await?;
    Ok(())
}

pub async fn melody_name(identity: &DeviceIdentity, slot: u8) -> Result<String, String> {
    into_name(
        execute(
            identity,
            None,
            DeviceCommand::MelodyName { slot, name: None },
        )
        .await?,
        "Melody name read",
    )
}

pub async fn set_melody_name(
    identity: &DeviceIdentity,
    slot: u8,
    name: &str,
) -> Result<String, String> {
    into_name(
        execute(
            identity,
            None,
            DeviceCommand::MelodyName {
                slot,
                name: Some(name.to_string()),
            },
        )
        .await?,
        "Melody name write",
    )
}

pub async fn melody_preset(
    identity: &DeviceIdentity,
    preset: Option<u8>,
) -> Result<Option<u8>, String> {
    into_control(
        execute(
            identity,
            None,
            DeviceCommand::MelodyControl { value: preset },
        )
        .await?,
    )
}

pub async fn select_user_bank_and_read(
    identity: &DeviceIdentity,
    slot: u8,
    is_melody: bool,
) -> Result<(PEQData, Vec<String>), String> {
    if is_melody {
        execute(
            identity,
            None,
            DeviceCommand::MelodyControl { value: Some(slot) },
        )
        .await?;
    } else {
        execute(identity, None, DeviceCommand::UserEqBank { slot }).await?;
    }
    into_read(execute(identity, None, DeviceCommand::Pull).await?)
}

pub async fn ja11_read_all(identity: &DeviceIdentity) -> Result<Ja11ReadResults, String> {
    let mut results = Vec::new();
    for key in ["microphone", "uac", "volume"] {
        let mut last_error = String::from("JA11 read timeout");
        let mut outcome = None;
        for attempt in 0..3 {
            if attempt > 0 {
                sleep_ms(identity, 400).await;
            }
            match execute(
                identity,
                None,
                DeviceCommand::Ja11Control {
                    control: key.to_string(),
                    value: None,
                },
            )
            .await
            {
                Ok(DeviceOutcome::Control(Some(value))) => {
                    outcome = Some(Ok(value));
                    break;
                }
                Ok(_) => last_error = "JA11 read returned no value".into(),
                Err(error) => last_error = error,
            }
        }
        results.push((key.to_string(), outcome.unwrap_or(Err(last_error))));
    }
    Ok(results)
}

pub async fn ja11_control(
    identity: &DeviceIdentity,
    control: &str,
    value: Option<u8>,
) -> Result<Option<u8>, String> {
    into_control(
        execute(
            identity,
            None,
            DeviceCommand::Ja11Control {
                control: control.to_string(),
                value,
            },
        )
        .await?,
    )
}

fn parse_cayin_control(control: &str) -> Result<Ru3Control, String> {
    match control {
        "eq_mode" => Ok(Ru3Control::EqMode),
        "volume" => Ok(Ru3Control::Volume),
        "work_mode" => Ok(Ru3Control::WorkMode),
        "output_mode" => Ok(Ru3Control::OutputMode),
        "gain" => Ok(Ru3Control::Gain),
        "balance" => Ok(Ru3Control::Balance),
        "filter" => Ok(Ru3Control::Filter),
        "brightness" => Ok(Ru3Control::Brightness),
        "auto_off" => Ok(Ru3Control::AutoOff),
        "theme" => Ok(Ru3Control::Theme),
        "uac" => Ok(Ru3Control::Uac),
        _ => Err(format!("Unknown Cayin control: {control}")),
    }
}

const CAYIN_READABLE: &[(&str, Ru3Control)] = &[
    ("eq_mode", Ru3Control::EqMode),
    ("volume", Ru3Control::Volume),
    ("output_mode", Ru3Control::OutputMode),
    ("gain", Ru3Control::Gain),
    ("balance", Ru3Control::Balance),
    ("filter", Ru3Control::Filter),
    ("brightness", Ru3Control::Brightness),
    ("auto_off", Ru3Control::AutoOff),
    ("theme", Ru3Control::Theme),
    ("uac", Ru3Control::Uac),
];

pub async fn cayin_read_all(identity: &DeviceIdentity) -> Result<CayinReadResults, String> {
    let mut results = Vec::new();
    for (key, control) in CAYIN_READABLE {
        let result = match execute(
            identity,
            None,
            DeviceCommand::CayinControl {
                control: *control,
                value: None,
            },
        )
        .await
        {
            Ok(DeviceOutcome::Setting(Some(value))) => Ok(value),
            Ok(DeviceOutcome::Setting(None)) => Err("Cayin read returned no value".into()),
            Ok(_) => Err("Unexpected outcome from Cayin read".into()),
            Err(error) => Err(error),
        };
        results.push((key.to_string(), result));
    }
    Ok(results)
}

pub async fn cayin_control(
    identity: &DeviceIdentity,
    control: &str,
    value: Option<i16>,
) -> Result<Option<i16>, String> {
    into_setting(
        execute(
            identity,
            None,
            DeviceCommand::CayinControl {
                control: parse_cayin_control(control)?,
                value,
            },
        )
        .await?,
    )
}

#[cfg(not(target_family = "wasm"))]
fn to_app_dawn(status: glacier_platform::hid::DawnStatus) -> glacier_app::dawn::DawnState {
    glacier_app::dawn::DawnState {
        filter: i32::from(status.filter),
        high_gain: status.high_gain,
        led: i32::from(status.led),
        volume_step: i32::from(status.volume_step),
        volume_raw: i32::from(status.volume_raw),
    }
}

pub async fn dawn_state(
    _identity: &DeviceIdentity,
) -> Result<glacier_app::dawn::DawnState, String> {
    #[cfg(target_family = "wasm")]
    {
        Err(dawn_unsupported())
    }
    #[cfg(not(target_family = "wasm"))]
    {
        let notice = elevated_notice();
        let hooks = glacier_platform::hid::Hooks {
            progress: None,
            on_elevated_spawn: Some(&notice),
        };
        let status = glacier_platform::hid::dawn_status(_identity, &hooks)?;
        Ok(to_app_dawn(status))
    }
}

pub async fn set_dawn_control(
    _identity: &DeviceIdentity,
    _control: &str,
    _value: u8,
) -> Result<glacier_app::dawn::DawnState, String> {
    #[cfg(target_family = "wasm")]
    {
        Err(dawn_unsupported())
    }
    #[cfg(not(target_family = "wasm"))]
    {
        let notice = elevated_notice();
        let hooks = glacier_platform::hid::Hooks {
            progress: None,
            on_elevated_spawn: Some(&notice),
        };
        let status = glacier_platform::hid::dawn_set(_identity, &hooks, _control, _value)?;
        Ok(to_app_dawn(status))
    }
}

// ─── Web (wasm) transport ────────────────────────────────────────────────────
// The browser build runs the same async session over WebHID promises. The JS
// side (web/web-hid.js) owns device claiming, the input-report queue and
// timeouts; this side only adapts promises to DeviceIo and runs commands.

#[cfg(target_family = "wasm")]
struct WebTransport(js_sys::Object);

#[cfg(target_family = "wasm")]
impl WebTransport {
    fn call_promise(
        &self,
        name: &str,
        args: &[wasm_bindgen::JsValue],
    ) -> Result<js_sys::Promise, String> {
        let function = js_sys::Reflect::get(&self.0, &name.into())
            .map_err(|error| format!("WebHID {name} is unavailable: {error:?}"))?
            .dyn_into::<js_sys::Function>()
            .map_err(|_| format!("WebHID {name} is not a function"))?;
        let arguments = js_sys::Array::new();
        for argument in args {
            arguments.push(argument);
        }
        let value = function
            .apply(&self.0, &arguments)
            .map_err(|error| format!("WebHID {name} failed: {error:?}"))?;
        wasm_bindgen::JsCast::dyn_into(value)
            .map_err(|_| format!("WebHID {name} did not return a promise"))
    }
}

#[cfg(target_family = "wasm")]
fn js_error(error: wasm_bindgen::JsValue) -> String {
    error
        .as_string()
        .or_else(|| {
            error
                .dyn_ref::<js_sys::Error>()
                .map(|error| String::from(error.message()))
        })
        .unwrap_or_else(|| format!("{error:?}"))
}

#[cfg(target_family = "wasm")]
impl glacier_core::device::session::DeviceIo for WebTransport {
    async fn write(&mut self, data: &[u8]) -> Result<(), String> {
        let pending = self.call_promise("write", &[js_sys::Uint8Array::from(data).into()])?;
        wasm_bindgen_futures::JsFuture::from(pending)
            .await
            .map_err(js_error)?;
        Ok(())
    }

    async fn read(&mut self, timeout_ms: i32) -> Result<Vec<u8>, String> {
        let pending = self.call_promise("read", &[timeout_ms.into()])?;
        let bytes = wasm_bindgen_futures::JsFuture::from(pending)
            .await
            .map_err(js_error)?;
        if !bytes.is_instance_of::<js_sys::Uint8Array>() {
            return Err("WebHID read must return a Uint8Array".into());
        }
        Ok(js_sys::Uint8Array::new(&bytes).to_vec())
    }

    fn reads_include_report_id(&self) -> bool {
        true
    }

    async fn sleep_ms(&mut self, ms: u64) {
        let pending = self
            .call_promise("sleep", &[u64_to_f64(ms).into()])
            .expect("WebHID sleep must return a Promise");
        wasm_bindgen_futures::JsFuture::from(pending)
            .await
            .expect("WebHID timer failed");
    }
}

#[cfg(target_family = "wasm")]
fn u64_to_f64(value: u64) -> f64 {
    value as f64
}

#[cfg(target_family = "wasm")]
fn web_index(identity: &DeviceIdentity) -> usize {
    identity
        .path
        .rsplit(':')
        .next()
        .and_then(|index| index.parse().ok())
        .unwrap_or(0)
}

#[cfg(target_family = "wasm")]
fn web_transport(identity: &DeviceIdentity) -> Result<WebTransport, String> {
    let object = web_hid::object()?;
    let value = web_hid::call(&object, "transport", &[web_index(identity).into()])?;
    let transport = wasm_bindgen::JsCast::dyn_into::<js_sys::Object>(value)
        .map_err(|_| "WebHID transport is unavailable for this device".to_string())?;
    Ok(WebTransport(transport))
}

#[cfg(target_family = "wasm")]
fn web_profile(identity: &DeviceIdentity) -> Result<&'static DeviceProfile, String> {
    let object = web_hid::object()?;
    let product_name = web_hid::call(&object, "productName", &[web_index(identity).into()])?
        .as_string()
        .unwrap_or_default();
    get_supported_device_with_name(identity.vendor_id, identity.product_id, Some(&product_name))
        .ok_or_else(|| {
            format!(
                "No profile registered for {:04x}:{:04x}",
                identity.vendor_id, identity.product_id
            )
        })
}

#[cfg(target_family = "wasm")]
async fn web_execute(
    identity: &DeviceIdentity,
    progress: Option<std::sync::Arc<OpProgress>>,
    command: DeviceCommand,
) -> Result<DeviceOutcome, String> {
    let profile = web_profile(identity)?;
    let mut io = web_transport(identity)?;
    let mut progress_cb = move |message: &str, percentage: f32| {
        if let Some(shared) = &progress {
            shared.set(message, percentage);
        }
    };
    let seed = NONCE.load(Ordering::Relaxed);
    let mut session = DeviceSession::from_io(io, profile, Some(&mut progress_cb), seed);
    let result = session.execute(command).await;
    NONCE.store(session.filter_nonce(), Ordering::Relaxed);
    result
}

#[cfg(target_family = "wasm")]
async fn web_sleep(identity: &DeviceIdentity, ms: u64) {
    if let Ok(transport) = web_transport(identity)
        && let Ok(pending) = transport.call_promise("sleep", &[u64_to_f64(ms).into()])
    {
        let _ = wasm_bindgen_futures::JsFuture::from(pending).await;
    }
}

#[cfg(target_family = "wasm")]
fn dawn_unsupported() -> String {
    "Original Dawn Pro controls require the desktop app; WebHID cannot request its input GET_REPORT."
        .to_string()
}

#[cfg(target_family = "wasm")]
pub(crate) mod web_hid {
    use wasm_bindgen::{JsCast as _, JsValue};

    pub fn object() -> Result<js_sys::Object, String> {
        let window =
            web_sys::window().ok_or_else(|| "Browser window is unavailable".to_string())?;
        js_sys::Reflect::get(&window, &"glacierHid".into())
            .map_err(|error| format!("WebHID transport is unavailable: {error:?}"))?
            .dyn_into::<js_sys::Object>()
            .map_err(|_| "WebHID transport is not loaded".to_string())
    }

    pub fn call(object: &js_sys::Object, name: &str, args: &[JsValue]) -> Result<JsValue, String> {
        let function = js_sys::Reflect::get(object, &name.into())
            .map_err(|error| format!("WebHID {name} is unavailable: {error:?}"))?
            .dyn_into::<js_sys::Function>()
            .map_err(|_| format!("WebHID {name} is not a function"))?;
        let arguments = js_sys::Array::new();
        for argument in args {
            arguments.push(argument);
        }
        function
            .apply(object, &arguments)
            .map_err(|error| format!("WebHID {name} failed: {error:?}"))
    }
}

/// Authorized WebHID devices, resolved through the same catalog as desktop.
/// The browser keeps authorization; this reads what it already granted.
#[cfg(target_family = "wasm")]
pub fn scan_devices() -> Result<Vec<SimDevice>, String> {
    let object = web_hid::object()?;
    let count = web_hid::call(&object, "deviceCount", &[])?
        .as_f64()
        .unwrap_or(0.0) as usize;
    let mut devices = Vec::new();
    for index in 0..count {
        let number = |name: &str| -> Result<u16, String> {
            Ok(web_hid::call(&object, name, &[index.into()])?
                .as_f64()
                .unwrap_or(0.0) as u16)
        };
        let vendor_id = number("vendorId")?;
        let product_id = number("productId")?;
        let product_name = web_hid::call(&object, "productName", &[index.into()])?
            .as_string()
            .unwrap_or_default();
        let Some(profile) =
            get_supported_device_with_name(vendor_id, product_id, Some(&product_name))
        else {
            continue;
        };
        let mut device = SimDevice::from_profile(profile);
        device.path = format!("webhid:{vendor_id:04x}:{product_id:04x}:{index}");
        device.is_dummy = false;
        device.product_string = product_name;
        device.profile_name = SupportedDeviceInfo::from(profile).name.to_string();
        devices.push(device);
    }
    devices.sort_by(|a, b| a.profile_name.cmp(&b.profile_name));
    Ok(devices)
}

/// Must run inside the user's click: browsers only show the device chooser
/// during a gesture. The granted devices land in the cache the scan reads.
#[cfg(target_family = "wasm")]
pub fn request_web_hid_devices() {
    let result = (|| -> Result<(), String> {
        let object = web_hid::object()?;
        let filters = js_sys::Array::new();
        for profile in glacier_core::device::SUPPORTED_DEVICES {
            let filter = js_sys::Object::new();
            js_sys::Reflect::set(&filter, &"vendorId".into(), &profile.vendor_id.into())
                .map_err(|error| format!("Failed to build WebHID filter: {error:?}"))?;
            if let Some(product_id) = profile.product_id {
                js_sys::Reflect::set(&filter, &"productId".into(), &product_id.into())
                    .map_err(|error| format!("Failed to build WebHID filter: {error:?}"))?;
            }
            filters.push(&filter);
        }
        let promise: js_sys::Promise =
            wasm_bindgen::JsCast::dyn_into(web_hid::call(&object, "request", &[filters.into()])?)
                .map_err(|_| "WebHID request did not return a promise".to_string())?;
        wasm_bindgen_futures::spawn_local(async move {
            if let Err(error) = wasm_bindgen_futures::JsFuture::from(promise).await {
                crate::diagnostics::record(
                    crate::diagnostics::Level::Warn,
                    "hid",
                    format!("WebHID authorization failed: {error:?}"),
                );
            }
        });
        Ok(())
    })();
    if let Err(error) = result {
        crate::diagnostics::record(crate::diagnostics::Level::Warn, "hid", error);
    }
}
