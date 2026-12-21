// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! In-process diagnostic event log for the GPUI spike.

use glacier_platform::clock::{SystemTime, UNIX_EPOCH};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

use crate::i18n::Translator;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Error,
    Warn,
    Info,
}

impl Level {
    pub fn label(self) -> &'static str {
        match self {
            Self::Error => "ERROR",
            Self::Warn => "WARN",
            Self::Info => "INFO",
        }
    }

    pub fn lower(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warn => "warn",
            Self::Info => "info",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Event {
    pub timestamp: String,
    pub level: Level,
    pub source: String,
    pub message: String,
}

const MAX_EVENTS: usize = 3_000;
const MAX_MESSAGE_CHARS: usize = 2_000;
static EVENTS: LazyLock<Mutex<Vec<Event>>> = LazyLock::new(|| Mutex::new(Vec::new()));

// wasm32-unknown-unknown has no clock; GPUI's own web build uses web-time.
fn now_duration() -> std::time::Duration {
    #[cfg(target_family = "wasm")]
    return std::time::Duration::ZERO;
    #[cfg(not(target_family = "wasm"))]
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
}

fn timestamp_now() -> String {
    let duration = now_duration();
    let total_seconds = duration.as_secs();
    let millis = duration.subsec_millis();
    let seconds_of_day = total_seconds % 86_400;
    let hours = seconds_of_day / 3_600;
    let minutes = (seconds_of_day % 3_600) / 60;
    let seconds = seconds_of_day % 60;
    format!("{hours:02}:{minutes:02}:{seconds:02}.{millis:03}")
}

/// Flatten newlines and cap length so a crafted message cannot forge
/// extra lines in the line-oriented report (mirrors TS sanitize).
pub fn sanitize_message(message: &str) -> String {
    message
        .chars()
        .map(|ch| if ch == '\r' || ch == '\n' { ' ' } else { ch })
        .take(MAX_MESSAGE_CHARS)
        .collect()
}

static LOG_IO_LOCK: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));

fn log_path() -> Option<PathBuf> {
    glacier_platform::dirs::data_dir()
        .ok()
        .map(|dir| dir.join("diagnostics.log"))
}

/// Append one event to diagnostics.log with the desktop backend's protocol:
/// serialized rotation (>5 MiB to .log.1, hard truncate above 20 MiB)
/// under the shared .diagnostics-operation.lock file lock.
fn append_to_log_at(path: &Path, event: &Event) {
    let _guard = LOG_IO_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let lock_path = path.with_file_name(".diagnostics-operation.lock");
    let Ok(lock_file) = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&lock_path)
    else {
        return;
    };
    #[cfg(not(target_family = "wasm"))]
    if fs2::FileExt::lock_exclusive(&lock_file).is_err() {
        return;
    }
    let _locked = &lock_file;
    if let Ok(meta) = std::fs::metadata(path)
        && meta.len() > 5 * 1024 * 1024
    {
        let backup = path.with_extension("log.1");
        if std::fs::rename(path, &backup).is_err() && meta.len() > 20 * 1024 * 1024 {
            eprintln!(
                "diagnostics: rotating {} failed; truncating oversized log",
                path.display()
            );
            let _ = std::fs::File::create(path);
        }
    }
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let line = format!(
            "{} UTC [{}] [{}] {}\n",
            event.timestamp,
            event.level.label(),
            event.source,
            event.message
        );
        let _ = file.write_all(line.as_bytes());
    }
}

static FILE_LOG_ENABLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// File logging is a production concern: tests and fixtures must never
/// append to the user's real diagnostics.log, so main() opts in.
pub fn enable_file_log() {
    FILE_LOG_ENABLED.store(true, std::sync::atomic::Ordering::Relaxed);
}

fn append_to_log(event: &Event) {
    if !FILE_LOG_ENABLED.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    if let Some(path) = log_path() {
        append_to_log_at(&path, event);
    }
}

struct CoreLogger;

impl log::Log for CoreLogger {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::Level::Info && metadata.target().starts_with("glacier_core")
    }

    fn log(&self, entry: &log::Record) {
        if !self.enabled(entry.metadata()) {
            return;
        }
        let level = match entry.level() {
            log::Level::Error => Level::Error,
            log::Level::Warn => Level::Warn,
            _ => Level::Info,
        };
        record(level, "device", entry.args().to_string());
    }

    fn flush(&self) {}
}

/// Forward glacier-core log records (decoded EQ reads/writes, protocol
/// findings) into diagnostics, matching the desktop backend's CoreLogger.
pub fn install_core_logger() {
    static LOGGER: CoreLogger = CoreLogger;
    if log::set_logger(&LOGGER).is_ok() {
        log::set_max_level(log::LevelFilter::Info);
    }
}

/// Records panics to the diagnostics log before the (abort) unwind path
/// terminates the process, so crashes leave a trace like the previous
/// desktop backend's persisted log.
pub fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let payload = if let Some(text) = info.payload().downcast_ref::<&str>() {
            (*text).to_string()
        } else if let Some(text) = info.payload().downcast_ref::<String>() {
            text.clone()
        } else {
            "unknown panic".to_string()
        };
        let message = match info.location() {
            Some(location) => format!(
                "{payload} at {}:{}:{}",
                location.file(),
                location.line(),
                location.column()
            ),
            None => payload,
        };
        #[cfg(target_family = "wasm")]
        log::error!("PANIC: {message}");
        record(Level::Error, "panic", message);
    }));
}

pub fn record(level: Level, source: &str, message: impl Into<String>) {
    let event = Event {
        timestamp: timestamp_now(),
        level,
        source: source.to_string(),
        message: sanitize_message(&message.into()),
    };
    append_to_log(&event);
    #[cfg(not(target_family = "wasm"))]
    eprintln!(
        "glacier-eq-gpui [{}:{}] {}",
        event.level.lower(),
        event.source,
        event.message
    );
    if let Ok(mut events) = EVENTS.lock() {
        events.push(event);
        if events.len() > MAX_EVENTS {
            let overflow = events.len() - MAX_EVENTS;
            events.drain(..overflow);
        }
    }
}

pub fn snapshot() -> Vec<Event> {
    EVENTS
        .lock()
        .map(|events| events.clone())
        .unwrap_or_default()
}

pub fn clear() {
    if let Ok(mut events) = EVENTS.lock() {
        events.clear();
    }
}

pub struct ReportContext {
    pub generated_at: String,
    pub app_version: String,
    pub runtime: String,
    pub platform: String,
    pub architecture: Option<String>,
    pub device_name: Option<String>,
    pub device_id: Option<String>,
    pub protocol: Option<String>,
    pub transport: Option<String>,
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { y + 1 } else { y }, month, day)
}

fn iso_from_epoch(secs: i64, millis: u32) -> String {
    let days = secs.div_euclid(86_400);
    let sod = secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{millis:03}Z",
        sod / 3_600,
        (sod % 3_600) / 60,
        sod % 60
    )
}

pub fn iso_timestamp_now() -> String {
    let duration = now_duration();
    iso_from_epoch(duration.as_secs() as i64, duration.subsec_millis())
}

pub fn format_report(events: &[Event], context: &ReportContext, translator: &Translator) -> String {
    let platform = match &context.architecture {
        Some(architecture) => format!("{} ({})", context.platform, architecture),
        None => context.platform.clone(),
    };
    let device = match &context.device_name {
        Some(name) => match &context.device_id {
            Some(id) => format!("{name} ({id})"),
            None => name.clone(),
        },
        None => translator
            .t("editor:diagnostics.report.notConnected")
            .to_string(),
    };
    let mut lines = vec![
        translator.t("editor:diagnostics.report.title").to_string(),
        translator.text(
            "editor:diagnostics.report.generated",
            &[("value", &context.generated_at)],
        ),
        translator.text(
            "editor:diagnostics.report.app",
            &[("value", &context.app_version)],
        ),
        translator.text(
            "editor:diagnostics.report.runtime",
            &[("value", &context.runtime)],
        ),
        translator.text(
            "editor:diagnostics.report.platform",
            &[("value", &platform)],
        ),
        translator.text("editor:diagnostics.report.device", &[("value", &device)]),
    ];
    if let Some(protocol) = &context.protocol {
        lines.push(translator.text("editor:diagnostics.report.protocol", &[("value", protocol)]));
    }
    if let Some(transport) = &context.transport {
        lines.push(translator.text(
            "editor:diagnostics.report.transport",
            &[("value", transport)],
        ));
    }
    lines.push(String::new());
    lines.push(translator.text(
        "editor:diagnostics.report.events",
        &[("count", &events.len().to_string())],
    ));
    lines.push("----------------------------------------".to_string());
    let mut report = lines.join("\n");
    report.push('\n');
    let entries: Vec<String> = events
        .iter()
        .map(|event| {
            format!(
                "{} UTC [{}] [{}] {}",
                event.timestamp,
                event.level.label(),
                event.source,
                event.message
            )
        })
        .collect();
    report.push_str(&entries.join("\n"));
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_sanitizes_multiline_and_long_messages() {
        record(Level::Info, "test", "alpha\nbeta\r\ngamma");
        let events = snapshot();
        let found = events.iter().find(|e| e.message.contains("alpha"));
        assert!(found.is_some_and(|e| !e.message.contains('\n') && !e.message.contains('\r')));
        record(Level::Info, "test", "x".repeat(2_500));
        let events = snapshot();
        let long = events.iter().find(|e| e.message.starts_with("xxxx"));
        assert!(long.is_some_and(|e| e.message.chars().count() == 2_000));
    }

    #[test]
    fn events_record_and_format() {
        record(Level::Info, "test", "hello");
        let events = snapshot();
        assert!(events.iter().any(|event| event.message == "hello"));
        let context = ReportContext {
            generated_at: iso_from_epoch(0, 0),
            app_version: "0.0.0".to_string(),
            runtime: "Desktop".to_string(),
            platform: "linux".to_string(),
            architecture: Some("x86_64".to_string()),
            device_name: Some("Test DAC".to_string()),
            device_id: Some("3302:43E6".to_string()),
            protocol: Some("test-protocol".to_string()),
            transport: Some("HIDAPI (direct)".to_string()),
        };
        let report = format_report(&events, &context, &Translator::new("en"));
        assert!(report.contains("INFO"));
        assert!(report.contains("[test] hello"));
    }
}

#[cfg(test)]
mod log_tests {
    use super::*;

    #[test]
    fn append_rotates_oversized_log() {
        let path = std::env::temp_dir().join(format!(
            "glacier-eq-diag-log-{}-{}.log",
            std::process::id(),
            "rotate"
        ));
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(path.with_extension("log.1"));
        std::fs::File::create(&path)
            .expect("seed")
            .set_len(5 * 1024 * 1024 + 1)
            .expect("size");
        let event = Event {
            timestamp: "01:02:03.004".to_string(),
            level: Level::Info,
            source: "test".to_string(),
            message: "rotated-msg".to_string(),
        };
        append_to_log_at(&path, &event);
        let backup = path.with_extension("log.1");
        assert!(backup.exists(), "oversized log should rotate to .log.1");
        let fresh = std::fs::read_to_string(&path).expect("read fresh log");
        assert!(fresh.contains("01:02:03.004 UTC [INFO] [test] rotated-msg"));
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(&backup);
    }
}
