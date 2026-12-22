// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Installs the rule through pkexec from a private staging directory.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use super::{RULES, UdevStatus};

const DEST_PATH: &str = "/etc/udev/rules.d/69-glacier-eq.rules";

const PACKAGE_PATH: &str = "/usr/lib/udev/rules.d/69-glacier-eq.rules";

const LEGACY_PATH: &str = "/etc/udev/rules.d/99-glacier-eq.rules";

fn normalize(content: &str) -> String {
    content
        .replace("\r\n", "\n")
        .trim_end_matches('\n')
        .to_string()
}

pub fn status() -> UdevStatus {
    fn read_rules(path: &str) -> Option<String> {
        fs::read_to_string(path).ok()
    }
    let installed_content = read_rules(DEST_PATH);
    let package_content = read_rules(PACKAGE_PATH);
    let legacy_exists = fs::symlink_metadata(LEGACY_PATH).is_ok();
    let active = installed_content.as_ref().or(package_content.as_ref());
    let installed = active.is_some() || legacy_exists;
    let up_to_date =
        !legacy_exists && active.is_some_and(|content| normalize(content) == normalize(RULES));
    let dest_path = if installed_content.is_some() {
        DEST_PATH
    } else if package_content.is_some() {
        PACKAGE_PATH
    } else {
        DEST_PATH
    };
    UdevStatus {
        supported: true,
        installed,
        up_to_date,
        package_managed: package_content.is_some(),
        dest_path: dest_path.to_string(),
    }
}

fn find_pkexec() -> Option<PathBuf> {
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let candidate = dir.join("pkexec");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    for fixed in ["/usr/bin/pkexec", "/usr/local/bin/pkexec"] {
        let path = PathBuf::from(fixed);
        if path.is_file() {
            return Some(path);
        }
    }
    None
}

fn shell_quote(path: &str) -> Result<String, String> {
    if path.is_empty() || path.contains('\'') || path.contains('\n') {
        return Err("Refused: unexpected path while building privileged command".into());
    }
    Ok(format!("'{path}'"))
}

struct StagedRules {
    dir: PathBuf,
    file: PathBuf,
}

impl Drop for StagedRules {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.file);
        let _ = fs::remove_dir(&self.dir);
    }
}

fn stage_rules() -> Result<StagedRules, String> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    for _ in 0..10 {
        let nonce = crate::clock::SystemTime::now()
            .duration_since(crate::clock::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("glacier-eq-udev-{}-{nonce}", std::process::id()));
        match fs::create_dir(&dir) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(format!("Failed to create private rules directory: {error}")),
        }
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))
            .map_err(|error| format!("Failed to secure private rules directory: {error}"))?;
        let file = dir.join("rules");
        let write_result = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&file)
            .and_then(|mut output| {
                output
                    .write_all(RULES.as_bytes())
                    .and_then(|_| output.sync_all())
            });
        if let Err(error) = write_result {
            let _ = fs::remove_file(&file);
            let _ = fs::remove_dir(&dir);
            return Err(format!("Failed to stage rules file: {error}"));
        }
        return Ok(StagedRules { dir, file });
    }
    Err("Failed to allocate a private rules staging directory".into())
}

fn pkexec_missing_error() -> String {
    "pkexec not found. Install polkit or copy the udev rule manually.".to_string()
}

fn run_privileged(script: &str) -> Result<(), String> {
    let pkexec = find_pkexec().ok_or_else(pkexec_missing_error)?;
    // The privileged helper times out after 120s; a hung polkit prompt must not
    // pin a background task forever.
    const TIMEOUT: std::time::Duration = std::time::Duration::from_secs(120);
    let mut child = std::process::Command::new(pkexec)
        .args(["sh", "-c", script])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|error| format!("Failed to launch privileged helper: {error}"))?;
    let deadline = std::time::Instant::now() + TIMEOUT;
    let status = loop {
        match child
            .try_wait()
            .map_err(|error| format!("Failed to wait for privileged helper: {error}"))?
        {
            Some(status) => break status,
            None if std::time::Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Authorization timed out. No changes were made.".into());
            }
            None => std::thread::sleep(std::time::Duration::from_millis(100)),
        }
    };
    let mut stderr = String::new();
    if let Some(mut pipe) = child.stderr.take() {
        use std::io::Read as _;
        let _ = pipe.read_to_string(&mut stderr);
    }
    let output = std::process::Output {
        status,
        stdout: Vec::new(),
        stderr: stderr.into_bytes(),
    };
    if output.status.success() {
        return Ok(());
    }
    if matches!(output.status.code(), Some(126) | Some(127)) {
        return Err("Authorization cancelled or failed. No changes were made.".into());
    }
    let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if detail.is_empty() {
        Err(format!(
            "Privileged command failed with status {}. Changes may not have been applied.",
            output.status
        ))
    } else {
        Err(format!("Privileged command failed: {detail}"))
    }
}

pub fn install() -> Result<(), String> {
    if find_pkexec().is_none() {
        return Err(pkexec_missing_error());
    }
    let staged = stage_rules()?;
    let staged_path = staged.file.to_string_lossy().into_owned();
    let quoted_tmp = shell_quote(&staged_path)?;
    let quoted_dest = shell_quote(DEST_PATH)?;
    let quoted_legacy = shell_quote(LEGACY_PATH)?;
    let dest_dir = shell_quote("/etc/udev/rules.d")?;
    let script = format!(
        "umask 077; tmp_dest=$(mktemp {dest_dir}/.glacier-eq.rules.XXXXXX) \
         && trap 'rm -f -- \"$tmp_dest\"' EXIT \
         && cp -- {quoted_tmp} \"$tmp_dest\" \
         && chmod 644 \"$tmp_dest\" \
         && mv -f -- \"$tmp_dest\" {quoted_dest} \
         && rm -f -- {quoted_legacy} \
         && udevadm control --reload-rules \
         && udevadm trigger --subsystem-match=hidraw --action=change"
    );
    let result = run_privileged(&script);
    drop(staged);
    result?;
    match fs::read_to_string(DEST_PATH) {
        Ok(content) if normalize(&content) == normalize(RULES) => Ok(()),
        Ok(_) => Err("Install ran but the installed file differs from the bundled rules.".into()),
        Err(error) => Err(format!("Install ran but verification failed: {error}")),
    }
}

pub fn uninstall() -> Result<(), String> {
    if Path::new(PACKAGE_PATH).is_file()
        && !Path::new(DEST_PATH).exists()
        && !Path::new(LEGACY_PATH).exists()
    {
        return Err("The rule belongs to a system package; remove that instead.".into());
    }
    if find_pkexec().is_none() {
        return Err(pkexec_missing_error());
    }
    let dest = shell_quote(DEST_PATH)?;
    let legacy = shell_quote(LEGACY_PATH)?;
    let script = format!(
        "rm -f -- {dest} {legacy} \
         && udevadm control --reload-rules \
         && udevadm trigger --subsystem-match=hidraw --action=change"
    );
    run_privileged(&script)?;
    if Path::new(DEST_PATH).exists() || Path::new(LEGACY_PATH).exists() {
        return Err("Remove ran but the rules file still exists.".into());
    }
    Ok(())
}
