// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

use glacier_core::autoeq::{autoeq_token, parse_autoeq_text, parse_curve_text, peq_to_autoeq};
#[cfg(not(any(target_os = "android", target_os = "ios", target_arch = "wasm32")))]
use glacier_core::device::session::{DeviceCommand, DeviceOutcome};
#[cfg(not(any(target_os = "android", target_os = "ios", target_arch = "wasm32")))]
use glacier_core::device::DeviceIdentity;
use glacier_core::device::{
    capabilities::DESKTOP_DAC_CAPS, get_supported_device, normalize_peq_for_profile,
};
use glacier_core::eq::iir_math::accumulate_response_values;
use glacier_core::{PEQData, SUPPORTED_DEVICES};
use std::io::Read;
use std::process::ExitCode;

const HELP: &str = "Glacier EQ CLI

Usage:
  glacier-eq-cli devices
  glacier-eq-cli udev-rules
  glacier-eq-cli android-usb-filter
  glacier-eq-cli dawn-pro status [--device PATH|2FC6:F06A]
  glacier-eq-cli dawn-pro filter 0..4|gain low|high|volume 0..60|led 0..2 [--device SELECTOR] --yes
  glacier-eq-cli inspect [FILE|-]
  glacier-eq-cli normalize [FILE|-] [VID:PID]
  glacier-eq-cli response [FILE|-] [SAMPLE_RATE]
  glacier-eq-cli hardware list
  glacier-eq-cli hardware pull [--device PATH|VID:PID]
  glacier-eq-cli hardware push FILE [--device SELECTOR] --yes
  glacier-eq-cli hardware apply FILE [--device SELECTOR] --yes
  glacier-eq-cli hardware live FILE... [--device SELECTOR] --yes
  glacier-eq-cli hardware raw --device SELECTOR --report-id HEX --data HEX [--read-ms N] [--count N] [--delay-ms N] --yes
  glacier-eq-cli autoeq MEASUREMENT TARGET [--bands N] [--steps N]
      [--smooth none|ie|oe] [--sample-rate HZ] [--device VID:PID]
  glacier-eq-cli profile list
  glacier-eq-cli profile show NAME
  glacier-eq-cli profile save NAME FILE [--yes]
  glacier-eq-cli profile delete NAME --yes
  glacier-eq-cli controls status [--device SELECTOR]
  glacier-eq-cli controls filter MODE|amp h|ab|gain low|high [--device SELECTOR] --yes
  glacier-eq-cli controls balance -15..15|mic -15..15 [--device SELECTOR] --yes
  glacier-eq-cli controls reset eq|controls|factory [--device SELECTOR] --yes

FILE defaults to stdin only for inspect/normalize/response. Mutations require --yes.
If --device is omitted, exactly one supported HID device must be attached.
Set GLACIER_TRACE=1 to print every HID report with a timestamp to stderr.
The raw command writes one HID report (report ID plus payload) and prints received
input reports as hex. Use --read-ms 0 to send without reading a response.
AutoEQ and pulled profiles go to stdout; diagnostics go to stderr.
";

const MAX_RAW_SIGNAL_COUNT: usize = 100_000;

#[derive(Debug, PartialEq)]
enum Command {
    Help,
    Devices,
    UdevRules,
    AndroidUsbFilter,
    Inspect(String),
    Normalize(String, Option<String>),
    Response(String, f64),
    Hardware {
        action: HardwareAction,
        selector: Option<String>,
        yes: bool,
    },
    AutoEq {
        measurement: String,
        target: String,
        bands: Option<usize>,
        steps: usize,
        smooth: String,
        sample_rate: Option<f32>,
        device: Option<String>,
    },
    Profile(ProfileAction),
    DawnPro {
        action: DawnProAction,
        selector: Option<String>,
        yes: bool,
    },
    Controls {
        action: ControlAction,
        selector: Option<String>,
        yes: bool,
    },
}

#[derive(Debug, PartialEq)]
enum HardwareAction {
    List,
    Pull,
    Push(String),
    Apply(String),
    /// RAM-only writes without a backup read, in order, on one connection.
    Live(Vec<String>),
    Raw(RawSignal),
}

#[derive(Debug, PartialEq)]
struct RawSignal {
    report_id: u8,
    data: Vec<u8>,
    read_ms: u64,
    count: usize,
    delay_ms: u64,
}

#[derive(Debug, PartialEq)]
enum ProfileAction {
    List,
    Show(String),
    Save {
        name: String,
        file: String,
        yes: bool,
    },
    Delete {
        name: String,
        yes: bool,
    },
}

#[derive(Debug, PartialEq)]
enum DawnProAction {
    Status,
    Filter(u8),
    Gain(bool),
    Volume(u8),
    Led(u8),
}

#[derive(Debug, PartialEq)]
enum ControlAction {
    Status,
    Filter(String),
    Amp(bool),
    Gain(bool),
    Balance(i8),
    Mic(i8),
    Reset(String),
}

fn main() -> ExitCode {
    match parse(std::env::args().skip(1).collect()).and_then(execute) {
        Ok(output) => {
            print!("{output}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn parse(args: Vec<String>) -> Result<Command, String> {
    match args.first().map(String::as_str) {
        None | Some("help" | "--help" | "-h") => Ok(Command::Help),
        Some("devices") if args.len() == 1 => Ok(Command::Devices),
        Some("udev-rules") if args.len() == 1 => Ok(Command::UdevRules),
        Some("android-usb-filter") if args.len() == 1 => Ok(Command::AndroidUsbFilter),
        Some("inspect") if args.len() <= 2 => Ok(Command::Inspect(
            args.get(1).cloned().unwrap_or_else(|| "-".into()),
        )),
        Some("normalize") if args.len() <= 3 => Ok(Command::Normalize(
            args.get(1).cloned().unwrap_or_else(|| "-".into()),
            args.get(2).cloned(),
        )),
        Some("response") if args.len() <= 3 => Ok(Command::Response(
            args.get(1).cloned().unwrap_or_else(|| "-".into()),
            args.get(2)
                .map_or(Ok(96_000.0), |value| number(value, "sample rate"))?,
        )),
        Some("hardware") => parse_hardware(&args[1..]),
        Some("autoeq") => parse_autoeq_command(&args[1..]),
        Some("profile") => parse_profile(&args[1..]),
        Some("controls") => parse_controls(&args[1..]),
        Some("dawn-pro") => parse_dawn_pro(&args[1..]),
        Some(command) => Err(format!("unknown command or extra arguments: {command}")),
    }
}

fn parse_hardware(args: &[String]) -> Result<Command, String> {
    let (mut args, selector, yes) = common_device_options(args)?;
    let action = match args.first().map(String::as_str) {
        Some("list") if args.len() == 1 && selector.is_none() => HardwareAction::List,
        Some("pull") if args.len() == 1 => HardwareAction::Pull,
        Some("push") if args.len() == 2 => HardwareAction::Push(args.remove(1)),
        Some("apply") if args.len() == 2 => HardwareAction::Apply(args.remove(1)),
        Some("live") if args.len() >= 2 => HardwareAction::Live(args.split_off(1)),
        Some("raw") => HardwareAction::Raw(parse_raw_signal(&args[1..])?),
        _ => return Err("invalid hardware command".into()),
    };
    Ok(Command::Hardware {
        action,
        selector,
        yes,
    })
}

fn parse_raw_signal(args: &[String]) -> Result<RawSignal, String> {
    let mut args = args.to_vec();
    let report_id = take_option(&mut args, "--report-id")?
        .ok_or_else(|| "raw requires --report-id".to_string())
        .and_then(|value| parse_hex_byte(&value, "report ID"))?;
    let data = take_data_option(&mut args)?
        .ok_or_else(|| "raw requires --data".to_string())
        .and_then(|value| parse_hex_bytes(&value))?;
    let read_ms = take_option(&mut args, "--read-ms")?
        .map_or(Ok(250), |value| integer_u64(&value, "read timeout"))?;
    let count =
        take_option(&mut args, "--count")?.map_or(Ok(1), |value| integer(&value, "count"))?;
    let delay_ms = take_option(&mut args, "--delay-ms")?
        .map_or(Ok(0), |value| integer_u64(&value, "delay"))?;

    if !args.is_empty() {
        return Err(format!("unexpected raw argument: {}", args[0]));
    }
    if data.is_empty() {
        return Err("raw data must contain at least one byte".into());
    }
    if count == 0 {
        return Err("raw count must be at least 1".into());
    }
    if count > MAX_RAW_SIGNAL_COUNT {
        return Err(format!("raw count must not exceed {MAX_RAW_SIGNAL_COUNT}"));
    }
    if read_ms > 10_000 {
        return Err("raw read timeout must be between 0 and 10000 ms".into());
    }
    if delay_ms > 10_000 {
        return Err("raw delay must be between 0 and 10000 ms".into());
    }

    Ok(RawSignal {
        report_id,
        data,
        read_ms,
        count,
        delay_ms,
    })
}

fn parse_autoeq_command(args: &[String]) -> Result<Command, String> {
    let mut args = args.to_vec();
    let bands = take_option(&mut args, "--bands")?
        .map(|value| integer(&value, "bands"))
        .transpose()?;
    let steps =
        take_option(&mut args, "--steps")?.map_or(Ok(2000), |value| integer(&value, "steps"))?;
    let smooth = take_option(&mut args, "--smooth")?.unwrap_or_else(|| "ie".into());
    let sample_rate = take_option(&mut args, "--sample-rate")?
        .map(|value| number(&value, "sample rate"))
        .transpose()?;
    let device = take_option(&mut args, "--device")?;
    if args.len() != 2 {
        return Err("autoeq requires MEASUREMENT and TARGET files".into());
    }
    Ok(Command::AutoEq {
        measurement: args.remove(0),
        target: args.remove(0),
        bands,
        steps,
        smooth,
        sample_rate,
        device,
    })
}

fn parse_profile(args: &[String]) -> Result<Command, String> {
    let mut args = args.to_vec();
    let yes = take_flag(&mut args, "--yes");
    let action = match args.first().map(String::as_str) {
        Some("list") if args.len() == 1 && !yes => ProfileAction::List,
        Some("show") if args.len() == 2 && !yes => ProfileAction::Show(args.remove(1)),
        Some("save") if args.len() == 3 => ProfileAction::Save {
            name: args[1].clone(),
            file: args[2].clone(),
            yes,
        },
        Some("delete") if args.len() == 2 => ProfileAction::Delete {
            name: args[1].clone(),
            yes,
        },
        _ => return Err("invalid profile command".into()),
    };
    Ok(Command::Profile(action))
}

fn parse_dawn_pro(args: &[String]) -> Result<Command, String> {
    let (args, selector, yes) = common_device_options(args)?;
    let action = match args.first().map(String::as_str) {
        Some("status") if args.len() == 1 => DawnProAction::Status,
        Some("filter") if args.len() == 2 => {
            let value = number::<u8>(&args[1], "filter")?;
            if value > 4 {
                return Err("Dawn Pro filter must be 0..4".into());
            }
            DawnProAction::Filter(value)
        }
        Some("gain") if args.len() == 2 => DawnProAction::Gain(match args[1].as_str() {
            "low" => false,
            "high" => true,
            _ => return Err("Dawn Pro gain must be low or high".into()),
        }),
        Some("volume") if args.len() == 2 => {
            let value = number::<u8>(&args[1], "volume step")?;
            if value > 60 {
                return Err("Dawn Pro volume step must be 0..60".into());
            }
            DawnProAction::Volume(value)
        }
        Some("led") if args.len() == 2 => {
            let value = number::<u8>(&args[1], "LED mode")?;
            if value > 2 {
                return Err("Dawn Pro LED mode must be 0..2".into());
            }
            DawnProAction::Led(value)
        }
        _ => return Err("invalid dawn-pro command".into()),
    };
    Ok(Command::DawnPro {
        action,
        selector,
        yes,
    })
}

fn parse_controls(args: &[String]) -> Result<Command, String> {
    let (mut args, selector, yes) = common_device_options(args)?;
    let action = match args.first().map(String::as_str) {
        Some("status") if args.len() == 1 => ControlAction::Status,
        Some("filter") if args.len() == 2 => ControlAction::Filter(args.remove(1)),
        Some("amp") if args.len() == 2 => ControlAction::Amp(match args[1].as_str() {
            "h" | "class-h" => false,
            "ab" | "class-ab" => true,
            _ => return Err("amp mode must be h or ab".into()),
        }),
        Some("gain") if args.len() == 2 => ControlAction::Gain(match args[1].as_str() {
            "low" => false,
            "high" => true,
            _ => return Err("gain must be low or high".into()),
        }),
        Some("balance") if args.len() == 2 => ControlAction::Balance(number(&args[1], "balance")?),
        Some("mic") if args.len() == 2 => ControlAction::Mic(number(&args[1], "mic")?),
        Some("reset")
            if args.len() == 2 && matches!(args[1].as_str(), "eq" | "controls" | "factory") =>
        {
            ControlAction::Reset(args.remove(1))
        }
        _ => return Err("invalid controls command".into()),
    };
    Ok(Command::Controls {
        action,
        selector,
        yes,
    })
}

fn common_device_options(args: &[String]) -> Result<(Vec<String>, Option<String>, bool), String> {
    let mut args = args.to_vec();
    let selector = take_option(&mut args, "--device")?;
    let yes = take_flag(&mut args, "--yes");
    Ok((args, selector, yes))
}

fn take_option(args: &mut Vec<String>, name: &str) -> Result<Option<String>, String> {
    let Some(index) = args.iter().position(|argument| argument == name) else {
        return Ok(None);
    };
    if index + 1 >= args.len() || args[index + 1].starts_with("--") {
        return Err(format!("{name} requires a value"));
    }
    let value = args.remove(index + 1);
    args.remove(index);
    if args.iter().any(|argument| argument == name) {
        return Err(format!("{name} may be specified once"));
    }
    Ok(Some(value))
}

fn take_data_option(args: &mut Vec<String>) -> Result<Option<String>, String> {
    let name = "--data";
    let Some(index) = args.iter().position(|argument| argument == name) else {
        return Ok(None);
    };
    let mut values = Vec::new();
    while index + 1 < args.len() && !args[index + 1].starts_with("--") {
        values.push(args.remove(index + 1));
    }
    args.remove(index);
    if args.iter().any(|argument| argument == name) {
        return Err(format!("{name} may be specified once"));
    }
    if values.is_empty() {
        return Err(format!("{name} requires a value"));
    }
    Ok(Some(values.join(" ")))
}

fn take_flag(args: &mut Vec<String>, name: &str) -> bool {
    let found = args.iter().any(|argument| argument == name);
    args.retain(|argument| argument != name);
    found
}

fn number<T: std::str::FromStr>(value: &str, label: &str) -> Result<T, String> {
    value
        .parse()
        .map_err(|_| format!("invalid {label}: {value}"))
}

fn integer(value: &str, label: &str) -> Result<usize, String> {
    number(value, label)
}

fn integer_u64(value: &str, label: &str) -> Result<u64, String> {
    number(value, label)
}

fn parse_hex_byte(value: &str, label: &str) -> Result<u8, String> {
    let digits = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
        .unwrap_or(value);
    if digits.is_empty() || digits.len() > 2 {
        return Err(format!("invalid hexadecimal {label}: {value}"));
    }
    u8::from_str_radix(digits, 16).map_err(|_| format!("invalid hexadecimal {label}: {value}"))
}

fn parse_hex_bytes(value: &str) -> Result<Vec<u8>, String> {
    let has_separators = value
        .chars()
        .any(|character| matches!(character, ' ' | '\t' | ',' | ':'));
    let compact = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
        .unwrap_or(value);
    if !has_separators && compact.len() > 2 {
        if !compact.len().is_multiple_of(2) {
            return Err(format!("raw data must contain complete hex bytes: {value}"));
        }
        return compact
            .as_bytes()
            .as_chunks::<2>()
            .0
            .iter()
            .map(|chunk| {
                // Multi-byte characters can straddle a 2-byte chunk, so the
                // chunk may not be valid UTF-8; report cleanly, never panic.
                let token = std::str::from_utf8(chunk)
                    .map_err(|_| format!("invalid hexadecimal data byte: {value}"))?;
                parse_hex_byte(token, "data byte")
            })
            .collect();
    }

    value
        .split([' ', '\t', ',', ':'])
        .filter(|token| !token.is_empty())
        .map(|token| parse_hex_byte(token, "data byte"))
        .collect()
}

fn execute(command: Command) -> Result<String, String> {
    require_confirmation(&command)?;
    match command {
        Command::Help => Ok(HELP.into()),
        Command::Devices => Ok(supported_devices()),
        Command::UdevRules => Ok(glacier_core::device::udev::rules()),
        Command::AndroidUsbFilter => Ok(glacier_core::device::android_usb::usb_device_filter()),
        Command::Inspect(path) => inspect(&path),
        Command::Normalize(path, device) => normalize(&path, device.as_deref()),
        Command::Response(path, sample_rate) => response(&path, sample_rate),
        Command::Hardware {
            action, selector, ..
        } => execute_hardware(action, selector.as_deref()),
        Command::AutoEq {
            measurement,
            target,
            bands,
            steps,
            smooth,
            sample_rate,
            device,
        } => autoeq(
            &measurement,
            &target,
            bands,
            steps,
            &smooth,
            sample_rate,
            device.as_deref(),
        ),
        Command::Profile(action) => execute_profile(action),
        Command::Controls {
            action, selector, ..
        } => execute_controls(action, selector.as_deref()),
        Command::DawnPro {
            action, selector, ..
        } => execute_dawn_pro(action, selector.as_deref()),
    }
}

fn require_confirmation(command: &Command) -> Result<(), String> {
    let confirmed = match command {
        Command::Hardware { action, yes, .. } => {
            !matches!(
                action,
                HardwareAction::Push(_)
                    | HardwareAction::Apply(_)
                    | HardwareAction::Live(_)
                    | HardwareAction::Raw(_)
            ) || *yes
        }
        Command::Controls { action, yes, .. } => matches!(action, ControlAction::Status) || *yes,
        Command::DawnPro { action, yes, .. } => matches!(action, DawnProAction::Status) || *yes,
        Command::Profile(ProfileAction::Delete { yes, .. }) => *yes,
        _ => true,
    };
    if confirmed {
        Ok(())
    } else {
        Err("mutation requires explicit --yes".into())
    }
}

const MAX_TEXT_BYTES: u64 = 1 << 20;

fn read_bounded_text(reader: impl Read, label: &str) -> Result<String, String> {
    let mut text = String::new();
    reader
        .take(MAX_TEXT_BYTES + 1)
        .read_to_string(&mut text)
        .map_err(|error| format!("failed to read {label}: {error}"))?;
    if text.len() as u64 > MAX_TEXT_BYTES {
        return Err("input exceeds 1 MiB".into());
    }
    Ok(text)
}

fn read_text(path: &str) -> Result<String, String> {
    if path == "-" {
        return read_bounded_text(std::io::stdin(), "stdin");
    }

    let file =
        std::fs::File::open(path).map_err(|error| format!("failed to read {path}: {error}"))?;
    let metadata = file
        .metadata()
        .map_err(|error| format!("failed to stat {path}: {error}"))?;
    if metadata.len() > MAX_TEXT_BYTES {
        return Err(format!(
            "input file exceeds {} MiB",
            MAX_TEXT_BYTES / (1 << 20)
        ));
    }
    read_bounded_text(file, path)
}

fn read_peq(path: &str) -> Result<(PEQData, Option<String>, Vec<String>), String> {
    parse_autoeq_text(&read_text(path)?)
}

fn supported_devices() -> String {
    let mut output = String::from("usb_id,bands,protocol,status,device\n");
    for device in SUPPORTED_DEVICES {
        let id = device.product_id.map_or_else(
            || format!("{:04x}:*", device.vendor_id),
            |product| format!("{:04x}:{product:04x}", device.vendor_id),
        );
        output.push_str(&format!(
            "{id},{},{},{},{}\n",
            device.caps.num_bands, device.protocol.id, device.status, device.name
        ));
    }
    output
}

fn inspect(path: &str) -> Result<String, String> {
    let (peq, name, warnings) = read_peq(path)?;
    let mut output = String::new();
    if let Some(name) = name {
        output.push_str(&format!("Profile: {name}\n"));
    }
    output.push_str(&format!(
        "Preamp: {:+.2} dB\nBands: {} ({} enabled)\n\n#  On  Type  Frequency     Gain      Q\n",
        peq.global_gain,
        peq.filters.len(),
        peq.filters.iter().filter(|filter| filter.enabled).count()
    ));
    for filter in &peq.filters {
        output.push_str(&format!(
            "{:<2} {:<3} {:<5} {:>7} Hz  {:+6.2} dB  {:>5.2}\n",
            filter.index + 1,
            if filter.enabled { "yes" } else { "no" },
            autoeq_token(filter.filter_type),
            filter.freq,
            filter.gain,
            filter.q
        ));
    }
    for warning in warnings {
        eprintln!("warning: {warning}");
    }
    Ok(output)
}

fn normalize(path: &str, device_id: Option<&str>) -> Result<String, String> {
    let (peq, _, mut warnings) = read_peq(path)?;
    let normalized = match device_id {
        None => {
            let mut peq = peq;
            warnings.extend(peq.clamp_to_capabilities(&DESKTOP_DAC_CAPS));
            peq
        }
        Some(id) => {
            let (vendor, product) = parse_usb_id(id)?;
            let profile = get_supported_device(vendor, product)
                .ok_or_else(|| format!("unsupported USB device {id}"))?;
            // Same full normalization the push path uses — which now returns
            // its clamp warnings directly, so the clone-for-warnings pass is
            // gone. Protocol preamp quantization (e.g. 0.1 dB steps) is
            // reflected in the output.
            let (normalized, device_warnings) = normalize_peq_for_profile(peq, profile)?;
            warnings.extend(device_warnings);
            normalized
        }
    };
    for warning in warnings {
        eprintln!("warning: {warning}");
    }
    Ok(peq_to_autoeq(&normalized))
}

fn print_warnings(warnings: &[String]) {
    for warning in warnings {
        eprintln!("warning: {warning}");
    }
}

fn parse_usb_id(id: &str) -> Result<(u16, u16), String> {
    let (vendor, product) = id
        .split_once(':')
        .ok_or_else(|| format!("invalid USB ID {id}; expected VID:PID"))?;
    Ok((
        u16::from_str_radix(vendor, 16)
            .map_err(|_| format!("invalid hexadecimal vendor ID: {vendor}"))?,
        u16::from_str_radix(product, 16)
            .map_err(|_| format!("invalid hexadecimal product ID: {product}"))?,
    ))
}

fn response(path: &str, sample_rate: f64) -> Result<String, String> {
    glacier_core::eq::iir_math::validate_dsp_sample_rate(sample_rate)?;
    let (peq, _, warnings) = read_peq(path)?;
    for warning in warnings {
        eprintln!("warning: {warning}");
    }
    let frequencies: Vec<f32> = (0..=200)
        .map(|index| 20.0_f32 * 1000.0_f32.powf(index as f32 / 200.0))
        .collect();
    let mut values = vec![peq.global_gain as f32; frequencies.len()];
    for filter in peq.filters.iter().filter(|filter| filter.enabled) {
        accumulate_response_values(
            filter.filter_type,
            filter.freq as f64,
            filter.gain,
            filter.q,
            sample_rate,
            &frequencies,
            &mut values,
        );
    }
    if values.iter().any(|value| !value.is_finite()) {
        return Err("response contains non-finite values; check profile gain and Q".into());
    }
    let mut output = String::from("frequency_hz,response_db\n");
    for (frequency, value) in frequencies.iter().zip(values) {
        output.push_str(&format!("{frequency:.2},{value:.4}\n"));
    }
    Ok(output)
}

#[allow(clippy::too_many_arguments)]
fn autoeq(
    measurement: &str,
    target: &str,
    bands: Option<usize>,
    steps: usize,
    smooth: &str,
    sample_rate: Option<f32>,
    device: Option<&str>,
) -> Result<String, String> {
    if measurement == "-" && target == "-" {
        return Err("measurement and target cannot both use stdin".into());
    }
    let measurement = parse_curve_text(&read_text(measurement)?)?;
    let target = parse_curve_text(&read_text(target)?)?;
    let profile = device
        .map(|id| {
            let (vendor, product) = parse_usb_id(id)?;
            get_supported_device(vendor, product)
                .ok_or_else(|| format!("unsupported USB device {id}"))
        })
        .transpose()?;
    let bands = bands.unwrap_or_else(|| profile.map_or(10, |p| p.caps.num_bands));
    let sample_rate =
        sample_rate.unwrap_or_else(|| profile.map_or(96_000.0, |p| p.caps.dsp_sample_rate as f32));
    let target_device = profile.map_or(
        glacier_core::autoeq::AutoEqTarget::capabilities(None),
        |p| glacier_core::autoeq::AutoEqTarget::device(&p.caps, p.protocol),
    );
    let peq = glacier_core::autoeq::run_autoeq_with_target(
        &measurement,
        &target,
        bands,
        steps,
        smooth,
        sample_rate,
        target_device,
    )?;
    Ok(peq_to_autoeq(&peq))
}

fn execute_profile(action: ProfileAction) -> Result<String, String> {
    let store = glacier_platform::profiles::store()?;
    match action {
        ProfileAction::List => {
            let mut output = String::from("name,modified\n");
            for profile in store.list()? {
                output.push_str(&format!(
                    "{},{}\n",
                    profile.name,
                    profile
                        .modified
                        .map_or_else(String::new, |value| value.to_string())
                ));
            }
            Ok(output)
        }
        ProfileAction::Show(name) => Ok(peq_to_autoeq(&store.load(&name)?.data)),
        ProfileAction::Save { name, file, yes } => {
            let (peq, _, warnings) = read_peq(&file)?;
            for warning in warnings {
                eprintln!("warning: {warning}");
            }
            if yes {
                store.save(&name, &peq)?;
            } else if !store.save_if_absent(&name, &peq)? {
                return Err("profile exists; pass --yes to overwrite".into());
            }
            Ok(String::new())
        }
        ProfileAction::Delete { name, .. } => {
            store.delete(&name)?;
            Ok(String::new())
        }
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios", target_arch = "wasm32")))]
fn ensure_complete_hid_write(expected: usize, actual: usize) -> Result<(), String> {
    // Windows pads short payloads to the device's output report length and
    // reports the padded length. Only a result shorter than our payload is a
    // partial write.
    if actual >= expected {
        Ok(())
    } else {
        Err(format!(
            "Short HID write: expected at least {expected} bytes, actual {actual}"
        ))
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios", target_arch = "wasm32")))]
struct FoundDevice {
    path: std::ffi::CString,
    display_path: String,
    vendor: u16,
    product: u16,
    name: String,
}

#[cfg(not(any(target_os = "android", target_os = "ios", target_arch = "wasm32")))]
fn found_devices() -> Result<Vec<FoundDevice>, String> {
    Ok(glacier_platform::hid::scan()?
        .into_iter()
        .map(|found| FoundDevice {
            path: std::ffi::CString::new(found.path.clone()).unwrap_or_default(),
            display_path: found.path,
            vendor: found.profile.vendor_id,
            product: found.profile.product_id.unwrap_or(0),
            name: found.profile_name,
        })
        .collect())
}

#[cfg(not(any(target_os = "android", target_os = "ios", target_arch = "wasm32")))]
fn select_device<'a>(
    devices: &'a [FoundDevice],
    selector: Option<&str>,
) -> Result<&'a FoundDevice, String> {
    let matches: Vec<_> = match selector {
        None => devices.iter().collect(),
        Some(selector) if selector.contains(':') => {
            let (vendor, product) = parse_usb_id(selector)?;
            devices
                .iter()
                .filter(|device| device.vendor == vendor && device.product == product)
                .collect()
        }
        Some(path) => devices
            .iter()
            .filter(|device| device.display_path == path)
            .collect(),
    };
    match matches.as_slice() {
        [device] => Ok(device),
        [] => Err("no matching supported HID device".into()),
        _ => Err("multiple supported devices match; pass --device PATH".into()),
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios", target_arch = "wasm32")))]
fn with_hid_device<T>(
    selector: Option<&str>,
    operation: impl FnOnce(&FoundDevice, &hidapi::HidDevice) -> Result<T, String>,
) -> Result<T, String> {
    let api = hidapi::HidApi::new().map_err(|error| error.to_string())?;
    let devices = found_devices()?;
    let selected = select_device(&devices, selector)?;
    let device = api.open_path(&selected.path).map_err(|error| {
        let message = format!("failed to open {}: {error}", selected.display_path);
        if message.to_lowercase().contains("permission denied") {
            format!("{message}; install Glacier EQ's udev rules, reload udev, and replug the DAC")
        } else {
            message
        }
    })?;
    // hidraw nodes can be reassigned between enumeration and open; abort
    // rather than operate on the wrong device.
    let opened = device
        .get_device_info()
        .map_err(|error| format!("opened device info unavailable: {error}"))?;
    if opened.vendor_id() != selected.vendor || opened.product_id() != selected.product {
        return Err(format!(
            "device at {} changed while opening (now {:04x}:{:04x}); rescan and retry",
            selected.display_path,
            opened.vendor_id(),
            opened.product_id()
        ));
    }
    let reopened = glacier_core::device::get_supported_device_with_name(
        opened.vendor_id(),
        opened.product_id(),
        opened.product_string(),
    );
    if reopened.map(|profile| profile.name) != Some(selected.name.as_str()) {
        return Err("USB product identity changed while opening; rescan and retry".into());
    }
    operation(selected, &device)
}

#[cfg(not(any(target_os = "android", target_os = "ios", target_arch = "wasm32")))]
fn with_identity<T>(
    selector: Option<&str>,
    operation: impl FnOnce(&DeviceIdentity) -> Result<T, String>,
) -> Result<T, String> {
    let devices = found_devices()?;
    let selected = select_device(&devices, selector)?;
    eprintln!("device: {}", selected.name);
    let identity = DeviceIdentity {
        path: selected.display_path.clone(),
        vendor_id: selected.vendor,
        product_id: selected.product,
        profile_name: selected.name.clone(),
    };
    operation(&identity)
}

#[cfg(not(any(target_os = "android", target_os = "ios", target_arch = "wasm32")))]
fn execute_command(
    identity: &DeviceIdentity,
    command: DeviceCommand,
) -> Result<DeviceOutcome, String> {
    let progress = |message: &str, percentage: f32| eprintln!("{percentage:>3.0}% {message}");
    let hooks = glacier_platform::hid::Hooks {
        progress: Some(&progress),
        on_elevated_spawn: None,
    };
    glacier_platform::hid::execute(identity, &hooks, command)
}

#[cfg(not(any(target_os = "android", target_os = "ios", target_arch = "wasm32")))]
fn execute_hardware(action: HardwareAction, selector: Option<&str>) -> Result<String, String> {
    let action = match action {
        HardwareAction::Raw(signal) => return execute_raw_signal(signal, selector),
        other => other,
    };
    if action == HardwareAction::List {
        let mut output = String::from("path,usb_id,device\n");
        for device in found_devices()? {
            output.push_str(&format!(
                "{},{:04x}:{:04x},{}\n",
                device.display_path, device.vendor, device.product, device.name
            ));
        }
        return Ok(output);
    }
    with_identity(selector, |identity| match action {
        HardwareAction::Pull => match execute_command(identity, DeviceCommand::Pull)? {
            DeviceOutcome::Read(read) => {
                print_warnings(&read.warnings);
                Ok(peq_to_autoeq(&read.peq))
            }
            _ => Err("Unexpected outcome from device read".into()),
        },
        HardwareAction::Push(file) => {
            let (peq, _, warnings) = read_peq(&file)?;
            for warning in warnings {
                eprintln!("warning: {warning}");
            }
            match execute_command(
                identity,
                DeviceCommand::Push {
                    peq,
                    skip_verification: false,
                    melody_slot: None,
                    fiio_slot: None,
                },
            )? {
                DeviceOutcome::Write(write) => {
                    print_warnings(&write.warnings);
                    Ok(String::new())
                }
                _ => Err("Unexpected outcome from device write".into()),
            }
        }
        HardwareAction::Apply(file) => {
            let (peq, _, warnings) = read_peq(&file)?;
            for warning in warnings {
                eprintln!("warning: {warning}");
            }
            match execute_command(identity, DeviceCommand::Apply { peq })? {
                DeviceOutcome::Write(write) => {
                    print_warnings(&write.warnings);
                    Ok(String::new())
                }
                _ => Err("Unexpected outcome from device write".into()),
            }
        }
        HardwareAction::Live(files) => {
            let progress =
                |message: &str, percentage: f32| eprintln!("{percentage:>3.0}% {message}");
            let hooks = glacier_platform::hid::Hooks {
                progress: Some(&progress),
                on_elevated_spawn: None,
            };
            glacier_platform::hid::with_session(identity, &hooks, |session, _profile| {
                for file in &files {
                    let (peq, _, warnings) = read_peq(file)?;
                    for warning in warnings {
                        eprintln!("warning: {warning}");
                    }
                    let (_, applied) = glacier_core::device::block_on(session.live_apply(peq))?;
                    print_warnings(&applied);
                }
                Ok(String::new())
            })
        }
        HardwareAction::List | HardwareAction::Raw(_) => unreachable!(),
    })
}

#[cfg(not(any(target_os = "android", target_os = "ios", target_arch = "wasm32")))]
fn execute_raw_signal(signal: RawSignal, selector: Option<&str>) -> Result<String, String> {
    with_hid_device(selector, |selected, device| {
        eprintln!("device: {}", selected.name);
        let mut frame = Vec::with_capacity(signal.data.len() + 1);
        frame.push(signal.report_id);
        frame.extend_from_slice(&signal.data);
        let mut output = String::new();

        for attempt in 0..signal.count {
            let written = device.write(&frame).map_err(|error| error.to_string())?;
            ensure_complete_hid_write(frame.len(), written)?;
            output.push_str(&format!(
                "sent[{}/{}]: {}\n",
                attempt + 1,
                signal.count,
                format_hex(&frame)
            ));

            if signal.read_ms > 0 {
                let mut response = [0u8; 512];
                let length = device
                    .read_timeout(&mut response, signal.read_ms as i32)
                    .map_err(|error| error.to_string())?;
                if length == 0 {
                    output.push_str("response: timeout\n");
                } else {
                    output.push_str(&format!("response: {}\n", format_hex(&response[..length])));
                }
            }
            if attempt + 1 < signal.count && signal.delay_ms > 0 {
                std::thread::sleep(std::time::Duration::from_millis(signal.delay_ms));
            }
        }
        Ok(output)
    })
}

#[cfg(not(any(target_os = "android", target_os = "ios", target_arch = "wasm32")))]
fn format_hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(not(any(target_os = "android", target_os = "ios", target_arch = "wasm32")))]
fn execute_dawn_pro(action: DawnProAction, selector: Option<&str>) -> Result<String, String> {
    use glacier_core::device::dawn_pro::{PRODUCT_ID, VENDOR_ID};
    with_identity(selector.or(Some("2fc6:f06a")), |identity| {
        if identity.vendor_id != VENDOR_ID || identity.product_id != PRODUCT_ID {
            return Err("dawn-pro commands require the original Dawn Pro (2FC6:F06A)".into());
        }
        let hooks = glacier_platform::hid::Hooks::default();
        match action {
            DawnProAction::Status => {
                let status = glacier_platform::hid::dawn_status(identity, &hooks)?;
                Ok(format!(
                    "filter,gain,led,volume_step,attenuation_code\n{},{},{},{},0x{:02X}\n",
                    status.filter,
                    if status.high_gain { "high" } else { "low" },
                    status.led,
                    status.volume_step,
                    status.volume_raw,
                ))
            }
            DawnProAction::Filter(value) => {
                glacier_platform::hid::dawn_set(identity, &hooks, "filter", value)?;
                Ok("applied and verified by readback\n".into())
            }
            DawnProAction::Gain(high) => {
                glacier_platform::hid::dawn_set(identity, &hooks, "gain", u8::from(high))?;
                Ok("applied and verified by readback\n".into())
            }
            DawnProAction::Volume(step) => {
                glacier_platform::hid::dawn_set(identity, &hooks, "volume", step)?;
                Ok("applied and verified by readback\n".into())
            }
            DawnProAction::Led(value) => {
                glacier_platform::hid::dawn_set(identity, &hooks, "led", value)?;
                Ok("applied and verified by readback\n".into())
            }
        }
    })
}

#[cfg(any(target_os = "android", target_os = "ios", target_arch = "wasm32"))]
fn execute_dawn_pro(_: DawnProAction, _: Option<&str>) -> Result<String, String> {
    Err("direct Dawn Pro HID is available only on desktop".into())
}

#[cfg(not(any(target_os = "android", target_os = "ios", target_arch = "wasm32")))]
fn execute_controls(action: ControlAction, selector: Option<&str>) -> Result<String, String> {
    with_identity(selector, |identity| match action {
        ControlAction::Status => match execute_command(identity, DeviceCommand::UtilityStatus)? {
            DeviceOutcome::Utility(status) => Ok(format!(
                "supported,filter_mode,amp_mode,gain_mode,mic_db,balance\n{},{},{},{},{},{}\n",
                status.supported,
                status.filter_mode,
                if status.amp_mode_class_ab { "ab" } else { "h" },
                if status.high_gain_mode { "high" } else { "low" },
                status.mic_volume_db,
                status.channel_balance
            )),
            _ => Err("Unexpected outcome from device control".into()),
        },
        ControlAction::Filter(mode) => {
            execute_command(identity, DeviceCommand::FilterMode { mode })?;
            Ok(String::new())
        }
        ControlAction::Amp(ab) => {
            execute_command(identity, DeviceCommand::AmpMode { class_ab: ab })?;
            Ok(String::new())
        }
        ControlAction::Gain(high) => {
            execute_command(identity, DeviceCommand::GainMode { high })?;
            Ok(String::new())
        }
        ControlAction::Balance(value) => {
            execute_command(identity, DeviceCommand::Balance { balance: value })?;
            Ok(String::new())
        }
        ControlAction::Mic(value) => {
            execute_command(identity, DeviceCommand::MicVolume { db: value })?;
            Ok(String::new())
        }
        ControlAction::Reset(kind) if kind == "eq" => {
            execute_command(
                identity,
                DeviceCommand::ResetEq {
                    melody_slot: None,
                    fiio_slot: None,
                },
            )?;
            Ok(String::new())
        }
        ControlAction::Reset(kind) if kind == "controls" => {
            execute_command(identity, DeviceCommand::ResetControls)?;
            Ok(String::new())
        }
        ControlAction::Reset(_) => {
            execute_command(identity, DeviceCommand::FactoryReset)?;
            Ok(String::new())
        }
    })
}

#[cfg(any(target_os = "android", target_os = "ios", target_arch = "wasm32"))]
fn execute_hardware(_: HardwareAction, _: Option<&str>) -> Result<String, String> {
    Err("direct HID is available only on desktop".into())
}
#[cfg(any(target_os = "android", target_os = "ios", target_arch = "wasm32"))]
fn execute_controls(_: ControlAction, _: Option<&str>) -> Result<String, String> {
    Err("direct HID is available only on desktop".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_line(line: &str) -> Result<Command, String> {
        parse(line.split_whitespace().map(str::to_string).collect())
    }

    #[test]
    fn filters_read_stdin_by_default() {
        assert_eq!(parse_line("inspect"), Ok(Command::Inspect("-".into())));
        assert_eq!(
            parse_line("normalize"),
            Ok(Command::Normalize("-".into(), None))
        );
        assert_eq!(
            parse_line("response eq.txt 48000"),
            Ok(Command::Response("eq.txt".into(), 48_000.0))
        );
    }

    #[test]
    fn device_options_may_appear_anywhere() {
        let expected = Ok(Command::Hardware {
            action: HardwareAction::Push("eq.txt".into()),
            selector: Some("3302:43e6".into()),
            yes: true,
        });
        assert_eq!(
            parse_line("hardware push eq.txt --device 3302:43e6 --yes"),
            expected
        );
        assert_eq!(
            parse_line("hardware --yes --device 3302:43e6 push eq.txt"),
            expected
        );
        assert!(parse_line("hardware push eq.txt --device").is_err());
        assert!(parse_line("hardware pull --device a --device b").is_err());
    }

    #[test]
    fn every_mutation_needs_yes() {
        for line in [
            "hardware push eq.txt",
            "hardware apply eq.txt",
            "hardware live a.txt b.txt",
            "hardware raw --report-id 4b --data 80 0c",
            "controls gain high",
            "controls reset factory",
            "dawn-pro led 1",
            "profile delete Flat",
        ] {
            let command = parse_line(line).expect(line);
            assert!(require_confirmation(&command).is_err(), "{line}");
            let command = parse_line(&format!("{line} --yes")).expect(line);
            assert!(require_confirmation(&command).is_ok(), "{line} --yes");
        }
        for line in ["hardware pull", "controls status", "dawn-pro status"] {
            assert!(require_confirmation(&parse_line(line).unwrap()).is_ok());
        }
    }

    #[test]
    fn raw_data_accepts_common_hex_spellings() {
        for spelling in ["800c00", "0x800c00", "80 0c 00", "80:0c:00", "80,0C,00"] {
            assert_eq!(
                parse_hex_bytes(spelling),
                Ok(vec![0x80, 0x0c, 0]),
                "{spelling}"
            );
        }
        assert!(parse_hex_bytes("800").is_err());
        assert!(parse_hex_bytes("8é0").is_err());
    }

    #[test]
    fn out_of_range_values_are_rejected_before_any_io() {
        for line in [
            "dawn-pro volume 61",
            "dawn-pro filter 5",
            "controls gain medium",
            "hardware raw --report-id 4b --data 80 --count 0",
            "hardware raw --report-id 100 --data 80",
            "autoeq only-one.txt",
            "bogus",
        ] {
            assert!(parse_line(line).is_err(), "{line}");
        }
    }
}
