// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

use std::process::Command;

#[test]
fn closed_pipe_is_a_quiet_exit() {
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    let output = Command::new(env!("CARGO_BIN_EXE_glacier-eq-cli"))
        .arg("devices")
        .stdout(writer)
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
}

#[cfg(target_os = "linux")]
#[test]
fn full_output_device_reports_failure_without_panicking() {
    let output = Command::new(env!("CARGO_BIN_EXE_glacier-eq-cli"))
        .arg("devices")
        .stdout(
            std::fs::OpenOptions::new()
                .write(true)
                .open("/dev/full")
                .unwrap(),
        )
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.starts_with(b"error: could not write stdout"));
}
