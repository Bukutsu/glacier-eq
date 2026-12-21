use glacier_core::device::session::DeviceCommand;
use glacier_core::{
    autoeq::{
        parse_autoeq_text, parse_curve_text, peq_to_autoeq, run_autoeq_with_target, AutoEqTarget,
    },
    device::{
        block_on, dawn_pro::DawnProIo, get_supported_device_with_name, session::BlockingIo,
        BlockingDeviceIo, DeviceSession, SupportedDeviceInfo, SUPPORTED_DEVICES,
    },
    eq::{iir_math::EqResponseModel, PEQData},
};
use jni::{
    objects::{JByteArray, JObject, JString, JValue},
    sys::{jboolean, jint, jstring},
    JNIEnv,
};
use serde_json::json;
use std::collections::BTreeMap;
use std::f64::consts::TAU;

// No native handles: callbacks and their local references live for one blocking call.
struct Port<'a, 'local> {
    env: &'a mut JNIEnv<'local>,
    io: JObject<'local>,
}

impl Port<'_, '_> {
    // A Java exception must not stay pending during retries or rollback.
    fn failure(&mut self, error: jni::errors::Error) -> String {
        if matches!(error, jni::errors::Error::JavaException) {
            let exception = self.env.exception_occurred();
            let _ = self.env.exception_clear();
            if let Ok(cause) = exception {
                let cause = self.env.auto_local(cause);
                if let Ok(value) = self
                    .env
                    .call_method(&cause, "toString", "()Ljava/lang/String;", &[])
                    .and_then(|v| v.l())
                {
                    let message = self.env.auto_local(JString::from(value));
                    if let Ok(s) = self.env.get_string(&message) {
                        return s.into();
                    };
                }
            }
        }
        error.to_string()
    }
}

impl BlockingDeviceIo for Port<'_, '_> {
    fn reads_include_report_id(&self) -> bool {
        true
    }

    fn read(&mut self, timeout: i32) -> Result<Vec<u8>, String> {
        self.env
            .with_local_frame(4, |env| -> jni::errors::Result<_> {
                let array = env
                    .call_method(&self.io, "read", "(I)[B", &[timeout.into()])?
                    .l()?;
                env.convert_byte_array(JByteArray::from(array))
            })
            .map_err(|e| self.failure(e))
    }

    fn write(&mut self, bytes: &[u8]) -> Result<(), String> {
        let (&id, payload) = bytes.split_first().ok_or("Missing HID report ID")?;
        self.env
            .with_local_frame(4, |env| -> jni::errors::Result<_> {
                let array = env.byte_array_from_slice(payload)?;
                env.call_method(
                    &self.io,
                    "write",
                    "(I[B)V",
                    &[JValue::Int(id.into()), (&array).into()],
                )?;
                Ok(())
            })
            .map_err(|e| self.failure(e))
    }
}

// Dawn Pro holds its latest input report; the adapter restores the leading
// report-ID byte that interrupt-IN transfers may omit.
struct DawnPort<'a, 'local> {
    port: Port<'a, 'local>,
}

impl DawnProIo for DawnPort<'_, '_> {
    fn write(&mut self, report: &[u8; 8]) -> Result<(), String> {
        self.port.write(report)
    }

    fn get_input_report(&mut self, reply: &mut [u8; 9]) -> Result<usize, String> {
        for _ in 0..10 {
            let bytes = self.port.read(100)?;
            if bytes.is_empty() {
                continue;
            }
            if bytes.len() == 8 {
                reply[1..].copy_from_slice(&bytes);
                reply[0] = 0;
                return Ok(9);
            }
            let n = bytes.len().min(9);
            reply[..n].copy_from_slice(&bytes[..n]);
            return Ok(n);
        }
        Ok(0)
    }
}

type Profile = glacier_core::device::DeviceProfile;

fn profile_for(
    env: &mut JNIEnv,
    vid: jint,
    pid: jint,
    product: &JString,
) -> Result<Option<&'static Profile>, String> {
    let product: String = env.get_string(product).map_err(|e| e.to_string())?.into();
    Ok(get_supported_device_with_name(
        vid as u16,
        pid as u16,
        Some(&product),
    ))
}

fn string_arg(env: &mut JNIEnv, value: &JString) -> Result<String, String> {
    if value.is_null() {
        return Ok(String::new());
    }
    Ok(env.get_string(value).map_err(|e| e.to_string())?.into())
}

fn finish<'local>(mut env: JNIEnv<'local>, result: Result<String, String>) -> jstring {
    match result {
        Ok(text) => env
            .new_string(text)
            .map(|s| s.into_raw())
            .unwrap_or(std::ptr::null_mut()),
        Err(message) => {
            if !env.exception_check().unwrap_or(true) {
                let _ = env.throw_new("java/lang/IllegalStateException", message);
            }
            std::ptr::null_mut()
        }
    }
}

fn guarded<'local>(
    mut env: JNIEnv<'local>,
    run: impl FnOnce(&mut JNIEnv<'local>) -> Result<String, String>,
) -> jstring {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&mut env)))
        .unwrap_or_else(|_| Err("Native EQ operation failed".into()));
    finish(env, result)
}

// Run one blocking session over a Kotlin ReportIo, always retaining its nonce.
fn with_session<'local>(
    env: &mut JNIEnv<'local>,
    this: &JObject<'local>,
    io: JObject<'local>,
    profile: &'static Profile,
    operation: impl FnOnce(&mut DeviceSession<'_, BlockingIo<'_>>) -> Result<String, String>,
) -> Result<String, String> {
    let seed = env
        .get_field(this, "nonce", "I")
        .and_then(|v| v.i())
        .map_err(|e| e.to_string())?;
    let mut port = Port { env, io };
    let mut progress = |_: &str, _: f32| {};
    let mut session =
        DeviceSession::with_progress_and_nonce(&mut port, profile, &mut progress, seed as u8);
    let result = operation(&mut session);
    let nonce = session.filter_nonce();
    let saved = port
        .env
        .set_field(this, "nonce", "I", JValue::Int(nonce.into()))
        .map_err(|e| e.to_string());
    match (result, saved) {
        (Err(e), _) => Err(e),
        (Ok(_), Err(e)) => Err(e),
        (Ok(v), Ok(())) => Ok(v),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_bukutsu_glaciereq_dev_Core_exchange<'local>(
    env: JNIEnv<'local>,
    this: JObject<'local>,
    vid: jint,
    pid: jint,
    product: JString<'local>,
    io: JObject<'local>,
    draft: JString<'local>,
    slot: jint,
    skip_verification: jboolean,
) -> jstring {
    guarded(env, |env| {
        let Some(profile) = profile_for(env, vid, pid, &product)? else {
            return Ok(String::new());
        };
        if io.is_null() {
            return Ok(json!({
                "device": SupportedDeviceInfo::from(profile),
                "restart": profile.protocol.quirks().save_resets_device,
            })
            .to_string());
        }
        let input = if draft.is_null() {
            None
        } else {
            Some(
                serde_json::from_str::<PEQData>(&string_arg(env, &draft)?)
                    .map_err(|e| e.to_string())?,
            )
        };
        with_session(env, &this, io, profile, |session| {
            let outcome = if let Some(peq) = input {
                if !profile.protocol.user_eq_slots().is_empty() {
                    // Melody slots need their dedicated command path below.
                    if profile.controls == Some(glacier_core::device::Controls::Melody) {
                        session.set_melody_write_slot(
                            u8::try_from(slot).map_err(|_| "Choose a writable bank")?,
                        )?;
                    } else {
                        session.set_fiio_write_slot(
                            u8::try_from(slot).map_err(|_| "Choose a writable bank")?,
                        )?;
                    }
                }
                if skip_verification != 0 {
                    block_on(session.unverified_push(peq))
                } else {
                    block_on(session.persistent_push(peq))
                }
            } else {
                block_on(session.read_eq())
            };
            let (eq, warnings) = outcome?;
            Ok(json!({ "eq": eq, "warnings": warnings, "restart": profile.protocol.quirks().save_resets_device }).to_string())
        })
    })
}

#[no_mangle]
pub extern "system" fn Java_com_bukutsu_glaciereq_dev_Core_execute<'local>(
    env: JNIEnv<'local>,
    this: JObject<'local>,
    vid: jint,
    pid: jint,
    product: JString<'local>,
    io: JObject<'local>,
    command: JString<'local>,
) -> jstring {
    guarded(env, |env| {
        let Some(profile) = profile_for(env, vid, pid, &product)? else {
            return Err("Unknown USB device".into());
        };
        let command: DeviceCommand =
            serde_json::from_str(&string_arg(env, &command)?).map_err(|e| e.to_string())?;
        with_session(env, &this, io, profile, |session| {
            let outcome = block_on(session.execute(command))?;
            Ok(serde_json::to_string(&outcome).map_err(|e| e.to_string())?)
        })
    })
}

#[no_mangle]
pub extern "system" fn Java_com_bukutsu_glaciereq_dev_Core_dawn<'local>(
    env: JNIEnv<'local>,
    _this: JObject<'local>,
    vid: jint,
    pid: jint,
    product: JString<'local>,
    io: JObject<'local>,
    command: JString<'local>,
) -> jstring {
    guarded(env, |env| {
        let Some(profile) = profile_for(env, vid, pid, &product)? else {
            return Err("Unknown USB device".into());
        };
        if profile.controls != Some(glacier_core::device::Controls::DawnPro) {
            return Err("These controls require the original Dawn Pro (2FC6:F06A)".into());
        }
        let command: serde_json::Value =
            serde_json::from_str(&string_arg(env, &command)?).map_err(|e| e.to_string())?;
        let mut port = DawnPort {
            port: Port { env, io },
        };
        let mut dawn = glacier_core::device::dawn_pro::DawnPro::new(&mut port);
        let op = command["op"].as_str().ok_or("Missing Dawn Pro operation")?;
        let value = command["value"].as_u64().unwrap_or(0) as u8;
        match op {
            "filter" => dawn.set_filter(value)?,
            "gain" => dawn.set_gain(value != 0)?,
            "led" => dawn.set_led(value)?,
            "volume" => dawn.set_volume(value)?,
            "state" => {}
            _ => return Err(format!("Unknown Dawn Pro operation {op}")),
        }
        let settings = dawn.settings()?;
        let volume = dawn.volume()?;
        Ok(json!({
            "filter": settings.filter,
            "high_gain": settings.high_gain,
            "led": settings.led,
            "volume_step": volume.step,
            "volume_raw": volume.raw,
        })
        .to_string())
    })
}

#[no_mangle]
pub extern "system" fn Java_com_bukutsu_glaciereq_dev_Core_catalog<'local>(
    env: JNIEnv<'local>,
    _this: JObject<'local>,
) -> jstring {
    guarded(env, |_| {
        let devices: Vec<_> = SUPPORTED_DEVICES
            .iter()
            .map(SupportedDeviceInfo::from)
            .collect();
        Ok(serde_json::to_string(&devices).map_err(|e| e.to_string())?)
    })
}

#[no_mangle]
pub extern "system" fn Java_com_bukutsu_glaciereq_dev_Core_response<'local>(
    env: JNIEnv<'local>,
    _this: JObject<'local>,
    peq_json: JString<'local>,
    sample_rate: jni::sys::jdouble,
    model: JString<'local>,
    freqs_json: JString<'local>,
) -> jstring {
    guarded(env, |env| {
        let peq: PEQData =
            serde_json::from_str(&string_arg(env, &peq_json)?).map_err(|e| e.to_string())?;
        let freqs: Vec<f32> =
            serde_json::from_str(&string_arg(env, &freqs_json)?).map_err(|e| e.to_string())?;
        let model: EqResponseModel =
            serde_json::from_str(&format!("\"{}\"", string_arg(env, &model)?))
                .map_err(|e| e.to_string())?;
        let fs = sample_rate;
        let cos: Vec<f64> = freqs.iter().map(|f| (*f as f64 * TAU / fs).cos()).collect();
        let mut values = vec![0f32; freqs.len()];
        for filter in peq.filters.iter().filter(|f| f.enabled) {
            glacier_core::eq::iir_math::accumulate_response_values_cos_for_model(
                filter.filter_type,
                f64::from(filter.freq),
                filter.gain,
                filter.q,
                fs,
                model,
                &cos,
                &mut values,
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(serde_json::to_string(&values).map_err(|e| e.to_string())?)
    })
}

fn points(text: String) -> Result<Vec<(f64, f64)>, String> {
    let raw: Vec<(f64, f64)> = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    Ok(raw)
}

#[no_mangle]
pub extern "system" fn Java_com_bukutsu_glaciereq_dev_Core_autoEq<'local>(
    env: JNIEnv<'local>,
    _this: JObject<'local>,
    vid: jint,
    pid: jint,
    product: JString<'local>,
    measurement: JString<'local>,
    target: JString<'local>,
    bands: jint,
    steps: jint,
    smooth: JString<'local>,
    sample_rate: jni::sys::jdouble,
) -> jstring {
    guarded(env, |env| {
        let measurement = points(string_arg(env, &measurement)?)?;
        let target = points(string_arg(env, &target)?)?;
        let smooth = string_arg(env, &smooth)?;
        let bands = usize::try_from(bands).map_err(|_| "Invalid band count")?;
        let steps = usize::try_from(steps).map_err(|_| "Invalid step count")?;
        let fs = sample_rate as f32;
        let (peq, warnings) = if vid == 0 {
            let peq = run_autoeq_with_target(
                &measurement,
                &target,
                bands,
                steps,
                &smooth,
                fs,
                AutoEqTarget::capabilities(None),
            )?;
            (peq, Vec::new())
        } else {
            let profile = profile_for(env, vid, pid, &product)?.ok_or("Unknown USB device")?;
            let mut peq = run_autoeq_with_target(
                &measurement,
                &target,
                bands,
                steps,
                &smooth,
                fs,
                AutoEqTarget::device(&profile.caps, profile.protocol),
            )?;
            // Same final normalization as the desktop command: the fit is
            // expressed on the device's real limits and the adjustments are
            // reported instead of silently dropped.
            let warnings = peq.clamp_to_capabilities(&profile.caps);
            (peq, warnings)
        };
        let result = serde_json::json!({ "eq": peq, "warnings": warnings });
        Ok(result.to_string())
    })
}

#[no_mangle]
pub extern "system" fn Java_com_bukutsu_glaciereq_dev_Core_peqToAutoEq<'local>(
    env: JNIEnv<'local>,
    _this: JObject<'local>,
    json: JString<'local>,
) -> jstring {
    guarded(env, |env| {
        let peq: PEQData =
            serde_json::from_str(&string_arg(env, &json)?).map_err(|e| e.to_string())?;
        Ok(peq_to_autoeq(&peq))
    })
}

#[no_mangle]
pub extern "system" fn Java_com_bukutsu_glaciereq_dev_Core_parseCurve<'local>(
    env: JNIEnv<'local>,
    _this: JObject<'local>,
    text: JString<'local>,
) -> jstring {
    guarded(env, |env| {
        let points = parse_curve_text(&string_arg(env, &text)?)?;
        Ok(serde_json::to_string(&points).map_err(|e| e.to_string())?)
    })
}

#[no_mangle]
pub extern "system" fn Java_com_bukutsu_glaciereq_dev_Core_parseAutoEq<'local>(
    env: JNIEnv<'local>,
    _this: JObject<'local>,
    text: JString<'local>,
) -> jstring {
    guarded(env, |env| {
        let (eq, name, warnings) = parse_autoeq_text(&string_arg(env, &text)?)?;
        Ok(json!({ "eq": eq, "name": name, "warnings": warnings }).to_string())
    })
}

/// Filter a downloaded curves.json down to the entries the strict shared
/// parser accepts, mirroring the tolerant behavior the Kotlin parser had:
/// unusable measurements are skipped (and counted), a bad frequency axis
/// is an error. Prices that are not finite numbers become null.
fn usable_database(text: &str) -> Result<(String, usize), String> {
    let mut value: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let frequencies = value
        .get("meta")
        .and_then(|meta| meta.get("frequencies"))
        .and_then(|frequencies| frequencies.as_array())
        .ok_or("Unusable frequency axis")?;
    if frequencies.len() < 2 || frequencies.len() > 100_000 {
        return Err("Unusable frequency axis".to_string());
    }
    let mut previous = f64::NEG_INFINITY;
    for frequency in frequencies {
        let value = frequency
            .as_f64()
            .filter(|value| value.is_finite() && (20.0..=20_000.0).contains(value))
            .ok_or("Unusable frequency axis")?;
        if value <= previous {
            return Err("Unusable frequency axis".to_string());
        }
        previous = value;
    }
    let count = frequencies.len();
    let skipped = {
        let curves = value
            .get_mut("curves")
            .and_then(|curves| curves.as_object_mut())
            .ok_or("Invalid online database: curves")?;
        let before = curves.len();
        curves.retain(|id, entry| {
            let separator_ok = id
                .find("::")
                .is_some_and(|index| index > 0 && index + 2 < id.len());
            let values_ok = entry
                .get("d")
                .and_then(|values| values.as_array())
                .is_some_and(|values| {
                    values.len() == count
                        && values
                            .iter()
                            .all(|value| value.as_f64().is_some_and(|number| number.is_finite()))
                });
            if !(separator_ok && values_ok && id.chars().count() <= 1024) {
                return false;
            }
            if let Some(entry) = entry.as_object_mut() {
                let price_ok = matches!(entry.get("p"), None | Some(serde_json::Value::Null))
                    || entry
                        .get("p")
                        .and_then(|price| price.as_f64())
                        .is_some_and(|price| price.is_finite());
                if !price_ok {
                    entry.insert("p".to_string(), serde_json::Value::Null);
                }
            }
            true
        });
        before - curves.len()
    };
    Ok((
        serde_json::to_string(&value).map_err(|e| e.to_string())?,
        skipped,
    ))
}

#[no_mangle]
pub extern "system" fn Java_com_bukutsu_glaciereq_dev_Core_fuzzyMatch<'local>(
    mut env: JNIEnv<'local>,
    _this: JObject<'local>,
    query: JString<'local>,
    target: JString<'local>,
) -> jboolean {
    let result = string_arg(&mut env, &query).and_then(|query| {
        string_arg(&mut env, &target)
            .map(|target| glacier_app::online::fuzzy_match(&query, &target))
    });
    match result {
        Ok(matched) => matched as jboolean,
        Err(error) => {
            let _ = env.throw_new("java/lang/IllegalStateException", error);
            0
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_bukutsu_glaciereq_dev_Core_onlineDevices<'local>(
    env: JNIEnv<'local>,
    _this: JObject<'local>,
    database: JString<'local>,
) -> jstring {
    guarded(env, |env| {
        let text = string_arg(env, &database)?;
        let (filtered, skipped) = usable_database(&text)?;
        let database = glacier_app::online::OnlineDatabase::from_reader(std::io::Cursor::new(
            filtered.as_bytes(),
        ))?;
        Ok(json!({ "devices": database.devices, "skipped": skipped }).to_string())
    })
}

#[no_mangle]
pub extern "system" fn Java_com_bukutsu_glaciereq_dev_Core_onlineFind<'local>(
    env: JNIEnv<'local>,
    _this: JObject<'local>,
    devices: JString<'local>,
    query: JString<'local>,
    owner: JString<'local>,
) -> jstring {
    guarded(env, |env| {
        let devices: Vec<glacier_app::online::OnlineDevice> =
            serde_json::from_str(&string_arg(env, &devices)?).map_err(|e| e.to_string())?;
        let query = string_arg(env, &query)?;
        let owner = string_arg(env, &owner)?;
        let database = glacier_app::online::OnlineDatabase::from_devices(devices);
        let (found, total, owners) =
            database.find(&query, (!owner.is_empty()).then_some(owner.as_str()));
        Ok(json!({ "devices": found, "total": total, "owners": owners }).to_string())
    })
}

#[no_mangle]
pub extern "system" fn Java_com_bukutsu_glaciereq_dev_Core_themeTokens<'local>(
    env: JNIEnv<'local>,
    _this: JObject<'local>,
    json: JString<'local>,
) -> jstring {
    guarded(env, |env| {
        let text = string_arg(env, &json)?;
        let themes = glacier_app::theme::parse_themes(&text)?;
        let hex = |argb: u32| format!("#{:06X}", argb & 0x00FF_FFFF);
        let list: Vec<serde_json::Value> = themes
            .into_iter()
            .map(|(id, tokens)| {
                json!({
                    "id": id,
                    "dark": tokens.dark,
                    "primaryFill": hex(tokens.primary_fill),
                    "onPrimaryFill": hex(tokens.on_primary_fill),
                    "background": hex(tokens.background),
                    "foreground": hex(tokens.foreground),
                    "card": hex(tokens.card),
                    "popover": hex(tokens.popover),
                    "muted": hex(tokens.muted),
                    "border": hex(tokens.border),
                    "accent": hex(tokens.accent),
                    "sidebar": hex(tokens.sidebar),
                    "errorRed": hex(tokens.error_red),
                    "warning": hex(tokens.warning),
                    "tertiary": hex(tokens.tertiary),
                })
            })
            .collect();
        Ok(serde_json::Value::Array(list).to_string())
    })
}

#[no_mangle]
pub extern "system" fn Java_com_bukutsu_glaciereq_dev_Core_filterCurves<'local>(
    env: JNIEnv<'local>,
    _this: JObject<'local>,
    mode: JString<'local>,
    length: jint,
) -> jstring {
    guarded(env, |env| {
        let mode = string_arg(env, &mode)?;
        let length = usize::try_from(length).map_err(|_| "Invalid curve length")?;
        if length > 100_000 {
            return Err("Invalid curve length".to_string());
        }
        let time = glacier_core::eq::dac_filter::time_curve(&mode, length);
        let freq = glacier_core::eq::dac_filter::freq_curve(&mode, length);
        Ok(json!({ "time": time, "freq": freq }).to_string())
    })
}

#[no_mangle]
pub extern "system" fn Java_com_bukutsu_glaciereq_dev_Core_onlineRank<'local>(
    env: JNIEnv<'local>,
    _this: JObject<'local>,
    frequencies: JString<'local>,
    curves: JString<'local>,
) -> jstring {
    guarded(env, |env| {
        let frequencies: Vec<f64> =
            serde_json::from_str(&string_arg(env, &frequencies)?).map_err(|e| e.to_string())?;
        let curves: BTreeMap<String, Vec<f32>> =
            serde_json::from_str(&string_arg(env, &curves)?).map_err(|e| e.to_string())?;
        let ranked = glacier_app::online::rank_measurement_curves(&frequencies, &curves);
        Ok(serde_json::to_string(&ranked).map_err(|e| e.to_string())?)
    })
}
