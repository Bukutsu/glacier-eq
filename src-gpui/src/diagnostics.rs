// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! In-process diagnostic event log for the GPUI spike.

use std::sync::{LazyLock, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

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

const MAX_EVENTS: usize = 2_000;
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

pub fn record(level: Level, source: &str, message: impl Into<String>) {
    let event = Event {
        timestamp: timestamp_now(),
        level,
        source: source.to_string(),
        message: message.into(),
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

pub fn format_report(events: &[Event]) -> String {
    let mut report = String::from("Glacier EQ diagnostic report\n");
    report.push_str(&format!("Events: {}\n\n", events.len()));
    for event in events {
        report.push_str(&format!(
            "{} {:<5} [{}] {}\n",
            event.timestamp,
            event.level.label(),
            event.source,
            event.message
        ));
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_record_and_format() {
        record(Level::Info, "test", "hello");
        let events = snapshot();
        assert!(events.iter().any(|event| event.message == "hello"));
        let report = format_report(&events);
        assert!(report.contains("INFO"));
        assert!(report.contains("[test] hello"));
    }
}
