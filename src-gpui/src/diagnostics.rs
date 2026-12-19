// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! In-process diagnostic event log for the GPUI spike.

use std::sync::{LazyLock, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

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

fn timestamp_now() -> String {
    let duration = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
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

pub fn record(level: Level, source: &str, message: impl Into<String>) {
    let event = Event {
        timestamp: timestamp_now(),
        level,
        source: source.to_string(),
        message: sanitize_message(&message.into()),
    };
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
    let duration = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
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
