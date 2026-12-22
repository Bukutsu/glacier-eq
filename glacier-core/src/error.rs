// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Device errors: a kind that code acts on and a message that people read.
//! Policy never looks at message text; only `from_transport` does, because
//! that is all some operating systems and browsers give us.

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    /// The DAC is gone or its connection was closed.
    Disconnected,
    /// The operating system refused access to the DAC.
    PermissionDenied,
    /// No acceptable reply arrived; the message distinguishes silence from
    /// replies rejected by the frame/command matcher.
    ReadTimeout,
    /// A global-gain read that could not be told apart from a late reply.
    UncorrelatedGain,
    /// The DAC stayed silent on a read it must answer.
    Unresponsive,
    /// The readback of a push differs from what was written.
    VerifyMismatch,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceError {
    kind: ErrorKind,
    message: String,
}

impl DeviceError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }

    pub fn disconnected(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Disconnected, message)
    }

    /// Classifies an error that a HID backend only describes in words.
    /// Transports call this once, where the error enters the app.
    pub fn from_transport(error: impl fmt::Display) -> Self {
        let message = error.to_string();
        let kind = classify(&message);
        Self { kind, message }
    }

    pub fn kind(&self) -> ErrorKind {
        self.kind
    }

    pub fn is_disconnected(&self) -> bool {
        self.kind == ErrorKind::Disconnected
    }

    pub fn is_permission_denied(&self) -> bool {
        self.kind == ErrorKind::PermissionDenied
    }

    /// Says what was being done: `Push write failed: <message>`.
    pub fn context(mut self, action: impl fmt::Display) -> Self {
        self.message = format!("{action}: {}", self.message);
        self
    }

    /// Adds what happened next: `<message>; previous state restored`.
    pub fn note(mut self, note: impl fmt::Display) -> Self {
        self.message = format!("{}; {note}", self.message);
        self
    }
}

impl fmt::Display for DeviceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for DeviceError {}

impl From<String> for DeviceError {
    fn from(message: String) -> Self {
        Self::new(ErrorKind::Other, message)
    }
}

impl From<&str> for DeviceError {
    fn from(message: &str) -> Self {
        Self::new(ErrorKind::Other, message)
    }
}

impl From<DeviceError> for String {
    fn from(error: DeviceError) -> Self {
        error.message
    }
}

fn classify(message: &str) -> ErrorKind {
    const PERMISSION: &[&str] = &["permission denied", "access is denied"];
    const DISCONNECTED: &[&str] = &[
        "no such device",
        "device not found",
        "disconnected",
        "not open",
        "io error",
        "transfer failed",
        "no longer exists",
        "no longer authorized",
        "no device connected",
        "no supported dac connected",
        "device is closed",
        "device closed",
        "device is not connected",
        "device must be opened",
        "0x0000048f",
    ];
    // Windows' errno 5 is ERROR_ACCESS_DENIED; elsewhere it is EIO, which
    // follows a USB reset.
    const PERMISSION_CODES: &[i32] = if cfg!(target_os = "windows") {
        &[5]
    } else {
        &[1, 13]
    };
    const DISCONNECTED_CODES: &[i32] = if cfg!(target_os = "windows") {
        &[1167]
    } else {
        &[5, 19]
    };
    let lower = message.to_lowercase();
    let code = lower
        .split("os error ")
        .nth(1)
        .map(|rest| rest.trim_end_matches(|c: char| !c.is_ascii_digit()))
        .and_then(|digits| digits.parse::<i32>().ok());
    let mentions = |needles: &[&str]| needles.iter().any(|needle| lower.contains(needle));
    let has_code = |codes: &[i32]| code.is_some_and(|code| codes.contains(&code));
    if has_code(PERMISSION_CODES) || mentions(PERMISSION) {
        ErrorKind::PermissionDenied
    } else if has_code(DISCONNECTED_CODES) || mentions(DISCONNECTED) {
        ErrorKind::Disconnected
    } else {
        ErrorKind::Other
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(not(target_os = "windows"))]
    fn transport_messages_are_classified_once() {
        for (message, kind) in [
            ("No such device (os error 19)", ErrorKind::Disconnected),
            ("Input/output error (os error 5)", ErrorKind::Disconnected),
            (
                "Permission denied (os error 13)",
                ErrorKind::PermissionDenied,
            ),
            // Not EIO: the old substring match read "os error 5" here.
            ("Broken thing (os error 52)", ErrorKind::Other),
            ("Short HID write", ErrorKind::Other),
        ] {
            assert_eq!(
                DeviceError::from_transport(message).kind(),
                kind,
                "{message}"
            );
        }
    }

    #[test]
    fn context_keeps_the_kind() {
        let error = DeviceError::disconnected("gone")
            .context("Push write failed")
            .note("rollback failed: gone");
        assert!(error.is_disconnected());
        assert_eq!(
            error.to_string(),
            "Push write failed: gone; rollback failed: gone"
        );
    }
}
