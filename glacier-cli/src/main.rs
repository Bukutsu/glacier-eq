// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

use glacier_core::autoeq::{autoeq_token, parse_autoeq_text, parse_curve_text, peq_to_autoeq};
use glacier_core::device::dawn_pro::{self, DawnChange};
use glacier_core::device::{
    block_on, capabilities::DESKTOP_DAC_CAPS, get_supported_device, normalize_peq_for_profile,
    DacFilterMode, Device, DeviceProfile, Progress,
};
use glacier_core::eq::iir_math::accumulate_response_values;
use glacier_core::{DeviceError, PEQData, SUPPORTED_DEVICES};
use glacier_platform::dac::{self, Session};
use std::io::{self, Read, Write};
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
  glacier-eq-cli hardware push FILE [--bank N] [--device SELECTOR] --yes
  glacier-eq-cli hardware apply FILE [--device SELECTOR] --yes
  glacier-eq-cli hardware live FILE... [--bank N] [--device SELECTOR] --yes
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
  glacier-eq-cli controls reset eq [--bank N] [--device SELECTOR] --yes
  glacier-eq-cli controls reset controls|factory [--device SELECTOR] --yes

FILE may be - for stdin, the default for inspect/normalize/response. Mutations
require --yes. --bank picks a user EQ bank, counted from 1, on DACs that have them;
Melody models need it.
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
        /// `None` reads the state.
        change: Option<DawnChange>,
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
    Push {
        file: String,
        bank: Option<usize>,
    },
    Apply(String),
    /// RAM-only writes without a backup read, in order, on one connection.
    Live {
        files: Vec<String>,
        bank: Option<usize>,
    },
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
enum ControlAction {
    Status,
    Filter(DacFilterMode),
    Amp(bool),
    Gain(bool),
    Balance(i8),
    Mic(i8),
    ResetEq { bank: Option<usize> },
    ResetControls,
    FactoryReset,
}

fn main() -> ExitCode {
    match parse(std::env::args().skip(1).collect()).and_then(execute) {
        Ok(output) => {
            let mut stdout = io::stdout().lock();
            match stdout
                .write_all(output.as_bytes())
                .and_then(|()| stdout.flush())
            {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) if error.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("error: could not write stdout: {error}");
                    ExitCode::FAILURE
                }
            }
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
    let bank = take_bank(&mut args)?;
    let action = match args.first().map(String::as_str) {
        Some("push") if args.len() == 2 => HardwareAction::Push {
            file: args.remove(1),
            bank,
        },
        Some("live") if args.len() >= 2 => HardwareAction::Live {
            files: args.split_off(1),
            bank,
        },
        _ if bank.is_some() => return Err("--bank only applies to push and live".into()),
        Some("list") if args.len() == 1 && selector.is_none() => HardwareAction::List,
        Some("pull") if args.len() == 1 => HardwareAction::Pull,
        Some("apply") if args.len() == 2 => HardwareAction::Apply(args.remove(1)),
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
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let bounded = |value: &str, label: &str, max: u8| {
        number::<u8>(value, label).and_then(|value| {
            (value <= max)
                .then_some(value)
                .ok_or_else(|| format!("Dawn Pro {label} must be 0..{max}"))
        })
    };
    let change = match args[..] {
        ["status"] => None,
        ["filter", value] => Some(DawnChange::Filter(bounded(value, "filter", 4)?)),
        ["volume", value] => Some(DawnChange::Volume(bounded(value, "volume step", 60)?)),
        ["led", value] => Some(DawnChange::Led(bounded(value, "LED mode", 2)?)),
        ["gain", "low"] => Some(DawnChange::HighGain(false)),
        ["gain", "high"] => Some(DawnChange::HighGain(true)),
        ["gain", _] => return Err("Dawn Pro gain must be low or high".into()),
        _ => return Err("invalid dawn-pro command".into()),
    };
    Ok(Command::DawnPro {
        change,
        selector,
        yes,
    })
}

fn parse_controls(args: &[String]) -> Result<Command, String> {
    let (mut args, selector, yes) = common_device_options(args)?;
    let bank = take_bank(&mut args)?;
    let action = match args.first().map(String::as_str) {
        Some("reset") if args.len() == 2 && args[1] == "eq" => ControlAction::ResetEq { bank },
        _ if bank.is_some() => return Err("--bank only applies to reset eq".into()),
        Some("status") if args.len() == 1 => ControlAction::Status,
        Some("filter") if args.len() == 2 => ControlAction::Filter(
            DacFilterMode::from_name(&args[1])
                .ok_or("filter must be FAST-LL, FAST-PC, Slow-LL, Slow-PC or NON-OS")?,
        ),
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
        Some("reset") if args.len() == 2 && args[1] == "controls" => ControlAction::ResetControls,
        Some("reset") if args.len() == 2 && args[1] == "factory" => ControlAction::FactoryReset,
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

/// A user EQ bank, counted from 1.
fn take_bank(args: &mut Vec<String>) -> Result<Option<usize>, String> {
    take_option(args, "--bank")?
        .map(|value| match integer(&value, "bank")? {
            0 => Err("banks are counted from 1".into()),
            bank => Ok(bank),
        })
        .transpose()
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
            change, selector, ..
        } => execute_dawn_pro(change, selector.as_deref()),
    }
}

fn require_confirmation(command: &Command) -> Result<(), String> {
    let confirmed = match command {
        Command::Hardware { action, yes, .. } => {
            !matches!(
                action,
                HardwareAction::Push { .. }
                    | HardwareAction::Apply(_)
                    | HardwareAction::Live { .. }
                    | HardwareAction::Raw(_)
            ) || *yes
        }
        Command::Controls { action, yes, .. } => matches!(action, ControlAction::Status) || *yes,
        Command::DawnPro { change, yes, .. } => change.is_none() || *yes,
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
    print_warnings(&warnings);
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
    print_warnings(&warnings);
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
    print_warnings(&warnings);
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
    let (peq, warnings) =
        target_device.fit(&measurement, &target, bands, steps, smooth, sample_rate)?;
    print_warnings(&warnings);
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
            print_warnings(&warnings);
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

fn select_device<'a>(devices: &'a [Device], selector: Option<&str>) -> Result<&'a Device, String> {
    let matches: Vec<_> = match selector {
        None => devices.iter().collect(),
        Some(selector) => {
            let by_path: Vec<_> = devices.iter().filter(|d| d.path == selector).collect();
            if by_path.is_empty() && selector.contains(':') {
                let id = parse_usb_id(selector)?;
                devices
                    .iter()
                    .filter(|device| (device.vendor_id, device.product_id) == id)
                    .collect()
            } else {
                by_path
            }
        }
    };
    match matches.as_slice() {
        [device] => Ok(device),
        [] => Err("no matching supported HID device".into()),
        _ => Err("multiple supported devices match; pass --device PATH".into()),
    }
}

/// Runs one operation on the selected DAC, with its progress on stderr.
fn with_dac<T>(
    selector: Option<&str>,
    operation: impl AsyncFnOnce(&mut Session<'_>, &DeviceProfile) -> Result<T, DeviceError>,
) -> Result<T, String> {
    let devices = dac::scan()?;
    let device = select_device(&devices, selector)?;
    eprintln!("device: {}", device.profile.name);
    let progress = |step: Progress| eprintln!("{:>3.0}% {step}", step.fraction() * 100.0);
    let result = block_on(dac::with_session(
        &device.identity(),
        &progress,
        async |session| operation(session, device.profile).await,
    ));
    Ok(result?)
}

/// The protocol's ID for the user's bank number.
fn bank_id(profile: &DeviceProfile, bank: Option<usize>) -> Result<Option<u8>, String> {
    let Some(number) = bank else {
        return Ok(None);
    };
    let banks = profile.protocol.user_eq_slots();
    match banks.get(number - 1) {
        Some(id) => Ok(Some(*id)),
        None if banks.is_empty() => Err(format!("{} has no EQ banks", profile.name)),
        None => Err(format!("{} has banks 1..{}", profile.name, banks.len())),
    }
}

fn read_peq_file(path: &str) -> Result<PEQData, String> {
    let (peq, _, warnings) = read_peq(path)?;
    print_warnings(&warnings);
    Ok(peq)
}

fn execute_hardware(action: HardwareAction, selector: Option<&str>) -> Result<String, String> {
    match action {
        HardwareAction::Raw(signal) => execute_raw_signal(signal, selector),
        HardwareAction::List => {
            let mut output = String::from(
                "path,usb_id,device
",
            );
            for device in dac::scan()? {
                output.push_str(&format!(
                    "{},{:04x}:{:04x},{}
",
                    device.path, device.vendor_id, device.product_id, device.profile.name
                ));
            }
            Ok(output)
        }
        HardwareAction::Pull => {
            let (peq, warnings) = with_dac(selector, async |dac, _| dac.read_eq().await)?;
            print_warnings(&warnings);
            Ok(peq_to_autoeq(&peq))
        }
        HardwareAction::Push { file, bank } => {
            let peq = read_peq_file(&file)?;
            let (_, warnings) = with_dac(selector, async |dac, profile| {
                if let Some(bank) = bank_id(profile, bank)? {
                    dac.set_write_bank(bank)?;
                }
                dac.persistent_push(peq).await
            })?;
            print_warnings(&warnings);
            Ok(String::new())
        }
        HardwareAction::Apply(file) => {
            let peq = read_peq_file(&file)?;
            let (_, warnings) = with_dac(selector, async |dac, _| dac.apply_ram(peq).await)?;
            print_warnings(&warnings);
            Ok(String::new())
        }
        HardwareAction::Live { files, bank } => with_dac(selector, async |dac, profile| {
            if let Some(bank) = bank_id(profile, bank)? {
                dac.set_write_bank(bank)?;
            }
            for file in &files {
                let (_, warnings) = dac.live_apply(read_peq_file(file)?).await?;
                print_warnings(&warnings);
            }
            Ok(String::new())
        }),
    }
}

fn execute_raw_signal(signal: RawSignal, selector: Option<&str>) -> Result<String, String> {
    let devices = dac::scan()?;
    let selected = select_device(&devices, selector)?;
    eprintln!("device: {}", selected.profile.name);
    let (mut device, _) = dac::open(&selected.identity())?;
    let mut frame = Vec::with_capacity(signal.data.len() + 1);
    frame.push(signal.report_id);
    frame.extend_from_slice(&signal.data);
    let mut output = String::new();

    for attempt in 0..signal.count {
        device.write(&frame)?;
        output.push_str(&format!(
            "sent[{}/{}]: {}\n",
            attempt + 1,
            signal.count,
            format_hex(&frame)
        ));

        if signal.read_ms > 0 {
            let response = device.read(signal.read_ms as i32)?;
            if response.is_empty() {
                output.push_str("response: timeout\n");
            } else {
                output.push_str(&format!("response: {}\n", format_hex(&response)));
            }
        }
        if attempt + 1 < signal.count && signal.delay_ms > 0 {
            std::thread::sleep(std::time::Duration::from_millis(signal.delay_ms));
        }
    }
    Ok(output)
}

fn format_hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn execute_dawn_pro(change: Option<DawnChange>, selector: Option<&str>) -> Result<String, String> {
    let original = format!("{:04x}:{:04x}", dawn_pro::VENDOR_ID, dawn_pro::PRODUCT_ID);
    let selector = selector.unwrap_or(&original);
    let Some(change) = change else {
        let state = with_dac(Some(selector), async |dac, _| dac.dawn_state().await)?;
        return Ok(format!(
            "filter,gain,led,volume_step,attenuation_code
{},{},{},{},0x{:02X}
",
            state.filter,
            if state.high_gain { "high" } else { "low" },
            state.led,
            state.volume_step,
            state.volume_raw,
        ));
    };
    with_dac(Some(selector), async |dac, _| {
        dac.set_dawn_control(change).await
    })?;
    Ok("applied and verified by readback
"
    .into())
}

fn execute_controls(action: ControlAction, selector: Option<&str>) -> Result<String, String> {
    with_dac(selector, async |dac, profile| {
        match action {
            ControlAction::Status => {
                let status = dac.utility_status().await?;
                return Ok(format!(
                    "supported,filter_mode,amp_mode,gain_mode,mic_db,balance
{},{},{},{},{},{}
",
                    status.supported,
                    status.filter_mode.name(),
                    if status.amp_mode_class_ab { "ab" } else { "h" },
                    if status.high_gain_mode { "high" } else { "low" },
                    status.mic_volume_db,
                    status.channel_balance
                ));
            }
            ControlAction::Filter(mode) => {
                dac.set_filter_mode(mode).await?;
            }
            ControlAction::Amp(class_ab) => {
                dac.set_amp_mode(class_ab).await?;
            }
            ControlAction::Gain(high) => {
                dac.set_gain_mode(high).await?;
            }
            ControlAction::Balance(value) => {
                dac.set_balance(value).await?;
            }
            ControlAction::Mic(value) => {
                dac.set_mic_volume(value).await?;
            }
            ControlAction::ResetEq { bank } => {
                if let Some(bank) = bank_id(profile, bank)? {
                    dac.set_write_bank(bank)?;
                }
                dac.reset_eq().await?;
            }
            ControlAction::ResetControls => {
                dac.reset_controls().await?;
            }
            ControlAction::FactoryReset => dac.factory_reset().await?,
        }
        Ok(String::new())
    })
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
            action: HardwareAction::Push {
                file: "eq.txt".into(),
                bank: None,
            },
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
            "hardware push eq.txt --bank 0",
            "hardware pull --bank 1",
            "controls filter LOUD",
            "bogus",
        ] {
            assert!(parse_line(line).is_err(), "{line}");
        }
    }
}
