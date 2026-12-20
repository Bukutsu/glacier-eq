// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Compatible app-settings storage for the GPUI desktop spike.
//!
//! Paths, defaults, locking and JSON shape mirror the previous desktop
//! app so both desktops share one `settings.json` without losing
//! unknown/future fields.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

#[cfg(not(target_family = "wasm"))]
use fs2::FileExt;
use serde::Serialize;
use serde_json::{Map as JsonMap, Value as JsonValue};

const APP_IDENTIFIER: &str = "com.bukutsu.glaciereq";
const MAX_SETTINGS_BYTES: u64 = 1 << 20;

fn default_theme() -> String {
    "tokyo-night".to_string()
}

const KNOWN_THEMES: &[&str] = &[
    "auto",
    "tokyo-night",
    "tokyo-night-storm",
    "tokyo-night-day",
    "nord",
    "dracula",
    "gruvbox",
    "catppuccin-mocha",
    "catppuccin-latte",
    "material-you",
];

fn migrate_theme(theme: &str) -> &str {
    match theme {
        "glacier" => "tokyo-night",
        "glacier-light" => "tokyo-night-day",
        other => other,
    }
}

fn is_known_theme(theme: &str) -> bool {
    KNOWN_THEMES.contains(&theme)
}

#[derive(Clone, Debug, Serialize)]
pub struct AppSettings {
    pub auto_pull_on_connect: bool,
    pub skip_push_verification: bool,
    pub live_apply: bool,
    pub theme: String,
    pub snap_to_iso_frequencies: bool,
    pub floating_graph_preview: bool,
    /// GPUI-migrated UI preferences live under keys the previous desktop
    /// settings struct preserves verbatim in its flattened `extra` map.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub graph_view_mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_preamp: Option<bool>,
    #[serde(flatten)]
    pub extra: JsonMap<String, JsonValue>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            auto_pull_on_connect: true,
            skip_push_verification: false,
            live_apply: true,
            theme: default_theme(),
            snap_to_iso_frequencies: true,
            floating_graph_preview: true,
            language: None,
            graph_view_mode: None,
            show_preamp: None,
            extra: JsonMap::new(),
        }
    }
}

#[cfg(target_family = "wasm")]
const WEB_SETTINGS_KEY: &str = "glacier-gpui-settings";

impl AppSettings {
    pub fn language_preference(&self) -> &str {
        self.language.as_deref().unwrap_or("system")
    }

    pub fn graph_view_mode(&self) -> String {
        match self.graph_view_mode.as_deref() {
            Some("level") => "level".to_string(),
            _ => "shape".to_string(),
        }
    }

    pub fn load() -> Self {
        #[cfg(target_family = "wasm")]
        {
            return match crate::web_storage::read(WEB_SETTINGS_KEY) {
                Ok(Some(raw)) => match serde_json::from_str::<JsonValue>(&raw) {
                    Ok(JsonValue::Object(values)) => {
                        let (mut loaded, malformed) = parse_settings_values(values);
                        if malformed {
                            crate::diagnostics::record(
                                crate::diagnostics::Level::Warn,
                                "storage",
                                "Settings contained invalid fields; using a valid copy.",
                            );
                        }
                        migrate_settings(&mut loaded, None);
                        loaded
                    }
                    _ => Self::default(),
                },
                Ok(None) => Self::default(),
                Err(error) => {
                    crate::diagnostics::record(
                        crate::diagnostics::Level::Error,
                        "storage",
                        format!("Settings load failed; using defaults: {error}"),
                    );
                    Self::default()
                }
            };
        }
        #[cfg(not(target_family = "wasm"))]
        {
            let Ok(path) = settings_path() else {
                return Self::default();
            };
            load_settings_from_path(&path)
        }
    }

    pub fn save(&self) -> Result<(), String> {
        #[cfg(target_family = "wasm")]
        {
            let content = serde_json::to_string_pretty(self)
                .map_err(|error| format!("Failed to serialize settings: {error}"))?;
            return crate::web_storage::write(WEB_SETTINGS_KEY, &content);
        }
        #[cfg(not(target_family = "wasm"))]
        {
            let path = settings_path()?;
            self.save_to_path(&path)
        }
    }

    /// Save to an explicit path (fixtures, portable runs). Never re-resolves
    /// global storage, so loading one path can never write another.
    pub fn save_to_path(&self, path: &Path) -> Result<(), String> {
        let path = path.to_path_buf();
        let directory = path
            .parent()
            .ok_or_else(|| "Settings path has no parent directory".to_string())?;
        fs::create_dir_all(directory)
            .map_err(|error| format!("Failed to create {}: {error}", directory.display()))?;
        let lock_path = path.with_file_name(".settings-operation.lock");
        let lock = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&lock_path)
            .map_err(|error| format!("Failed to open settings lock: {error}"))?;
        #[cfg(not(target_family = "wasm"))]
        lock.lock_exclusive()
            .map_err(|error| format!("Failed to lock settings: {error}"))?;
        let result = (|| {
            let content = serde_json::to_string_pretty(self)
                .map_err(|error| format!("Failed to serialize settings: {error}"))?;
            crate::fsutil::atomic_write(&path, content.as_bytes())
        })();
        #[cfg(not(target_family = "wasm"))]
        let _ = lock.unlock();
        result
    }
}

/// App data directory compatible with the previous desktop app. `GLACIER_EQ_HOME` overrides it for
/// tests and portable runs.
pub fn data_dir() -> Result<PathBuf, String> {
    #[cfg(target_family = "wasm")]
    return Ok(PathBuf::from("/glacier-eq-web"));
    #[cfg(not(target_family = "wasm"))]
    {
        let dir = if let Some(home) = std::env::var_os("GLACIER_EQ_HOME").filter(|v| !v.is_empty())
        {
            PathBuf::from(home)
        } else {
            default_data_dir()?
        };
        fs::create_dir_all(&dir)
            .map_err(|error| format!("Failed to create {}: {error}", dir.display()))?;
        Ok(dir)
    }
}

fn default_data_dir() -> Result<PathBuf, String> {
    #[cfg(target_os = "windows")]
    {
        let base = std::env::var_os("APPDATA")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .ok_or_else(|| {
                "APPDATA is not set or is not absolute; cannot resolve Glacier EQ data directory"
                    .to_string()
            })?;
        Ok(base.join(APP_IDENTIFIER))
    }
    #[cfg(not(target_os = "windows"))]
    {
        resolve_unix_data_dir(APP_IDENTIFIER)
    }
}

#[cfg(not(target_os = "windows"))]
fn resolve_unix_data_dir(identifier: &str) -> Result<PathBuf, String> {
    let xdg = std::env::var_os("XDG_DATA_HOME");
    let home = std::env::var_os("HOME");
    resolve_unix_data_dir_from(identifier, xdg.as_deref(), home.as_deref())
}

#[cfg(any(not(target_os = "windows"), test))]
fn resolve_unix_data_dir_from(
    identifier: &str,
    xdg: Option<&std::ffi::OsStr>,
    home: Option<&std::ffi::OsStr>,
) -> Result<PathBuf, String> {
    let xdg = xdg
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .filter(|path| path.is_absolute());
    let home = home
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .filter(|path| path.is_absolute());
    let base = xdg
        .or_else(|| home.map(|home| home.join(".local/share")))
        .ok_or_else(|| {
            "Neither XDG_DATA_HOME nor absolute HOME is set; cannot resolve Glacier EQ data directory"
                .to_string()
        })?;
    Ok(base.join(identifier))
}

pub fn settings_path() -> Result<PathBuf, String> {
    Ok(data_dir()?.join("settings.json"))
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct UdevStatus {
    pub supported: bool,
    pub installed: bool,
    pub up_to_date: bool,
    pub package_managed: bool,
    pub dest_path: String,
    pub has_pkexec: bool,
}

#[cfg(target_os = "linux")]
const UDEV_DEST_PATH: &str = "/etc/udev/rules.d/69-glacier-eq.rules";
#[cfg(target_os = "linux")]
const UDEV_PACKAGE_PATH: &str = "/usr/lib/udev/rules.d/69-glacier-eq.rules";
#[cfg(target_os = "linux")]
const UDEV_LEGACY_PATH: &str = "/etc/udev/rules.d/99-glacier-eq.rules";
pub(crate) const UDEV_EXPECTED_RULES: &str = include_str!("../../udev/69-glacier-eq.rules");

pub(crate) const UDEV_INSTALL_COMMAND: &str = "sudo install -m644 69-glacier-eq.rules /etc/udev/rules.d/ &&\nsudo udevadm control --reload-rules";

/// Read-only mirror of the desktop `get_udev_status` for the settings page.
/// Mutating actions are wired through the shared service in phase 1.
pub fn udev_status() -> UdevStatus {
    #[cfg(target_os = "linux")]
    {
        fn normalize(content: &str) -> String {
            content
                .replace("\r\n", "\n")
                .trim_end_matches('\n')
                .to_string()
        }
        fn read_rules(path: &str) -> Option<String> {
            fs::read_to_string(path).ok()
        }
        let installed_content = read_rules(UDEV_DEST_PATH);
        let package_content = read_rules(UDEV_PACKAGE_PATH);
        let legacy_exists = fs::symlink_metadata(UDEV_LEGACY_PATH).is_ok();
        let active = installed_content.as_ref().or(package_content.as_ref());
        let installed = active.is_some() || legacy_exists;
        let up_to_date = !legacy_exists
            && active.is_some_and(|content| normalize(content) == normalize(UDEV_EXPECTED_RULES));
        let dest_path = if installed_content.is_some() {
            UDEV_DEST_PATH
        } else if package_content.is_some() {
            UDEV_PACKAGE_PATH
        } else {
            UDEV_DEST_PATH
        };
        let has_pkexec = std::env::var_os("PATH")
            .map(|paths| std::env::split_paths(&paths).any(|dir| dir.join("pkexec").is_file()))
            .unwrap_or(false)
            || Path::new("/usr/bin/pkexec").is_file()
            || Path::new("/usr/local/bin/pkexec").is_file();
        UdevStatus {
            supported: true,
            installed,
            up_to_date,
            package_managed: package_content.is_some(),
            dest_path: dest_path.to_string(),
            has_pkexec,
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        UdevStatus {
            supported: false,
            installed: false,
            up_to_date: false,
            package_managed: false,
            dest_path: String::new(),
            has_pkexec: false,
        }
    }
}

/// One-time migration: live apply became the default. Existing installs
/// whose file carries the old explicit false from never touching the toggle
/// are flipped once; later explicit choices are respected.
fn migrate_settings(loaded: &mut AppSettings, path: Option<&Path>) {
    if !loaded.extra.contains_key("live_apply_default_v2") {
        loaded.live_apply = true;
        loaded
            .extra
            .insert("live_apply_default_v2".to_string(), JsonValue::Bool(true));
        match path {
            Some(path) => {
                let _ = loaded.save_to_path(path);
            }
            None => {
                let _ = loaded.save();
            }
        }
    }
}

fn load_settings_from_path(path: &Path) -> AppSettings {
    match read_settings_recovering(path) {
        Ok((mut loaded, recovery)) => {
            if let Some(notice) = recovery {
                eprintln!("glacier-eq-gpui: {notice}");
                crate::diagnostics::record(crate::diagnostics::Level::Warn, "storage", notice);
            }
            migrate_settings(&mut loaded, Some(path));
            loaded
        }
        Err(error) => {
            eprintln!("glacier-eq-gpui: using default settings: {error}");
            crate::diagnostics::record(
                crate::diagnostics::Level::Error,
                "storage",
                format!("Settings load failed; using defaults: {error}"),
            );
            AppSettings::default()
        }
    }
}

fn read_settings_recovering(path: &Path) -> Result<(AppSettings, Option<String>), String> {
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok((AppSettings::default(), None));
        }
        Err(error) => return Err(format!("Failed to open settings file: {error}")),
    };
    if file
        .metadata()
        .map_err(|error| format!("Failed to inspect settings file: {error}"))?
        .len()
        > MAX_SETTINGS_BYTES
    {
        drop(file);
        recover_oversized_settings(path)?;
        return Ok((
            AppSettings::default(),
            Some(
                "Settings file exceeded 1 MiB and was replaced with defaults; the original was preserved as a backup."
                    .into(),
            ),
        ));
    }
    let mut bytes = Vec::new();
    file.take(MAX_SETTINGS_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("Failed to read settings file: {error}"))?;
    if bytes.len() as u64 > MAX_SETTINGS_BYTES {
        recover_oversized_settings(path)?;
        return Ok((
            AppSettings::default(),
            Some(
                "Settings file exceeded 1 MiB and was replaced with defaults; the original was preserved as a backup."
                    .into(),
            ),
        ));
    }
    let content = match String::from_utf8(bytes) {
        Ok(content) => content,
        Err(error) => {
            let bytes = error.into_bytes();
            preserve_settings_backup(path, &bytes)?;
            let defaults = AppSettings::default();
            write_recovered_settings(path, &defaults)?;
            return Ok((
                defaults,
                Some(
                    "Settings contained invalid UTF-8 and were replaced with defaults; the original was preserved as a backup."
                        .into(),
                ),
            ));
        }
    };
    let value: JsonValue = match serde_json::from_str(&content) {
        Ok(value) => value,
        Err(error) => {
            preserve_settings_backup(path, content.as_bytes())?;
            let defaults = AppSettings::default();
            write_recovered_settings(path, &defaults)?;
            return Ok((
                defaults,
                Some(format!(
                    "Settings JSON was unreadable and was replaced with defaults; the original was preserved as a backup. ({error})"
                )),
            ));
        }
    };
    let JsonValue::Object(values) = value else {
        preserve_settings_backup(path, content.as_bytes())?;
        let defaults = AppSettings::default();
        write_recovered_settings(path, &defaults)?;
        return Ok((
            defaults,
            Some(
                "Settings JSON was not an object and was replaced with defaults; the original was preserved as a backup."
                    .into(),
            ),
        ));
    };
    let (settings, malformed) = parse_settings_values(values);
    if malformed {
        preserve_settings_backup(path, content.as_bytes())?;
        write_recovered_settings(path, &settings)?;
        return Ok((
            settings,
            Some(
                "Settings contained invalid fields and were replaced with a valid copy; the original was preserved as a backup."
                    .into(),
            ),
        ));
    }
    Ok((settings, None))
}

fn parse_settings_values(mut values: JsonMap<String, JsonValue>) -> (AppSettings, bool) {
    let mut settings = AppSettings::default();
    let mut malformed = false;
    for (field, target) in [
        ("auto_pull_on_connect", &mut settings.auto_pull_on_connect),
        (
            "skip_push_verification",
            &mut settings.skip_push_verification,
        ),
        ("live_apply", &mut settings.live_apply),
        (
            "snap_to_iso_frequencies",
            &mut settings.snap_to_iso_frequencies,
        ),
        (
            "floating_graph_preview",
            &mut settings.floating_graph_preview,
        ),
    ] {
        if let Some(value) = values.remove(field) {
            if let Some(valid) = value.as_bool() {
                *target = valid;
            } else {
                malformed = true;
            }
        }
    }
    if let Some(value) = values.remove("theme") {
        if let Some(theme) = value.as_str() {
            let migrated = migrate_theme(theme);
            if is_known_theme(migrated) {
                settings.theme = migrated.to_string();
            } else {
                // Unknown names stay intact for newer/forked builds, matching
                // Extra-map preservation from the previous desktop app.
                settings.theme = theme.to_string();
            }
        } else {
            malformed = true;
        }
    }
    if let Some(value) = values.remove("language") {
        match value {
            JsonValue::String(language) => settings.language = Some(language),
            _ => malformed = true,
        }
    }
    if let Some(value) = values.remove("graph_view_mode") {
        match value {
            JsonValue::String(mode) => settings.graph_view_mode = Some(mode),
            _ => malformed = true,
        }
    }
    if let Some(value) = values.remove("show_preamp") {
        match value {
            JsonValue::Bool(enabled) => settings.show_preamp = Some(enabled),
            _ => malformed = true,
        }
    }
    settings.extra = values;
    (settings, malformed)
}

#[cfg(test)]
fn parse_settings_str(content: &str) -> Result<AppSettings, String> {
    let value: JsonValue = serde_json::from_str(content).map_err(|error| error.to_string())?;
    let JsonValue::Object(values) = value else {
        return Err("settings JSON was not an object".to_string());
    };
    let (settings, _) = parse_settings_values(values);
    Ok(settings)
}

fn write_recovered_settings(path: &Path, settings: &AppSettings) -> Result<(), String> {
    let sanitized = serde_json::to_vec_pretty(settings)
        .map_err(|error| format!("Failed to serialize recovered settings: {error}"))?;
    crate::fsutil::atomic_write(path, &sanitized)
}

fn recover_oversized_settings(path: &Path) -> Result<(), String> {
    let backup = next_settings_backup(path);
    fs::rename(path, &backup)
        .map_err(|error| format!("Failed to preserve oversized settings: {error}"))?;
    let defaults = AppSettings::default();
    write_recovered_settings(path, &defaults)
}

fn next_settings_backup(path: &Path) -> PathBuf {
    let mut suffix = crate::clock::SystemTime::now()
        .duration_since(crate::clock::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    loop {
        let candidate = path.with_file_name(format!("settings.json.bak.{suffix}"));
        if !candidate.exists() {
            return candidate;
        }
        suffix += 1;
    }
}

fn preserve_settings_backup(path: &Path, bytes: &[u8]) -> Result<PathBuf, String> {
    let backup = next_settings_backup(path);
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&backup)
        .map_err(|error| format!("Failed to create settings backup: {error}"))?;
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|error| format!("Failed to write settings backup: {error}"))?;
    Ok(backup)
}

#[cfg(target_os = "linux")]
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

#[cfg(target_os = "linux")]
fn shell_quote(path: &str) -> Result<String, String> {
    if path.is_empty() || path.contains('\'') || path.contains('\n') {
        return Err("Refused: unexpected path while building privileged command".into());
    }
    Ok(format!("'{path}'"))
}

#[cfg(target_os = "linux")]
struct StagedRules {
    dir: PathBuf,
    file: PathBuf,
}

#[cfg(target_os = "linux")]
impl Drop for StagedRules {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.file);
        let _ = fs::remove_dir(&self.dir);
    }
}

#[cfg(target_os = "linux")]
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
                    .write_all(UDEV_EXPECTED_RULES.as_bytes())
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

#[cfg(target_os = "linux")]
fn pkexec_missing_error() -> String {
    "pkexec not found. Install polkit or copy the udev rule manually.".to_string()
}

#[cfg(target_os = "linux")]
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

#[cfg(target_os = "linux")]
pub fn install_udev_rules() -> Result<(), String> {
    fn normalize(content: &str) -> String {
        content
            .replace("\r\n", "\n")
            .trim_end_matches('\n')
            .to_string()
    }
    if find_pkexec().is_none() {
        return Err(pkexec_missing_error());
    }
    let staged = stage_rules()?;
    let staged_path = staged.file.to_string_lossy().into_owned();
    let quoted_tmp = shell_quote(&staged_path)?;
    let quoted_dest = shell_quote(UDEV_DEST_PATH)?;
    let quoted_legacy = shell_quote(UDEV_LEGACY_PATH)?;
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
    match fs::read_to_string(UDEV_DEST_PATH) {
        Ok(content) if normalize(&content) == normalize(UDEV_EXPECTED_RULES) => Ok(()),
        Ok(_) => Err("Install ran but the installed file differs from the bundled rules.".into()),
        Err(error) => Err(format!("Install ran but verification failed: {error}")),
    }
}

#[cfg(target_os = "linux")]
pub fn uninstall_udev_rules() -> Result<(), String> {
    if Path::new(UDEV_PACKAGE_PATH).is_file()
        && !Path::new(UDEV_DEST_PATH).exists()
        && !Path::new(UDEV_LEGACY_PATH).exists()
    {
        return Err("PACKAGE_MANAGED".into());
    }
    if find_pkexec().is_none() {
        return Err(pkexec_missing_error());
    }
    let dest = shell_quote(UDEV_DEST_PATH)?;
    let legacy = shell_quote(UDEV_LEGACY_PATH)?;
    let script = format!(
        "rm -f -- {dest} {legacy} \
         && udevadm control --reload-rules \
         && udevadm trigger --subsystem-match=hidraw --action=change"
    );
    run_privileged(&script)?;
    if Path::new(UDEV_DEST_PATH).exists() || Path::new(UDEV_LEGACY_PATH).exists() {
        return Err("Remove ran but the rules file still exists.".into());
    }
    Ok(())
}

#[cfg(not(target_os = "linux"))]
pub fn install_udev_rules() -> Result<(), String> {
    Err("USB permissions are only managed on Linux.".into())
}

#[cfg(not(target_os = "linux"))]
pub fn uninstall_udev_rules() -> Result<(), String> {
    Err("USB permissions are only managed on Linux.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_the_previous_desktop_settings() {
        let settings = AppSettings::default();
        assert!(settings.auto_pull_on_connect);
        assert!(!settings.skip_push_verification);
        assert!(settings.live_apply); // GPUI default-on (migrated); the previous default was off
        assert_eq!(settings.theme, "tokyo-night");
        assert!(settings.snap_to_iso_frequencies);
        assert!(settings.floating_graph_preview);
        assert_eq!(settings.language_preference(), "system");
        assert_eq!(settings.graph_view_mode(), "shape");
    }

    #[test]
    fn unknown_fields_round_trip_through_extra() {
        let parsed = parse_settings_str(
            r#"{"theme":"nord","futureSetting":{"a":1},"language":"de","graph_view_mode":"level"}"#,
        )
        .unwrap();
        assert_eq!(parsed.theme, "nord");
        assert_eq!(parsed.language_preference(), "de");
        assert_eq!(parsed.graph_view_mode(), "level");
        assert!(parsed.extra.contains_key("futureSetting"));
        let encoded = serde_json::to_string(&parsed).unwrap();
        let reparsed = parse_settings_str(&encoded).unwrap();
        assert!(reparsed.extra.contains_key("futureSetting"));
        assert_eq!(reparsed.language_preference(), "de");
    }

    #[test]
    fn corrupt_settings_are_preserved_before_defaults_replace_them() {
        let directory =
            std::env::temp_dir().join(format!("glacier-eq-settings-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&directory);
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("settings.json");
        fs::write(&path, b"{not valid json").unwrap();
        let loaded = load_settings_from_path(&path);
        assert!(loaded.auto_pull_on_connect);
        let backups: Vec<_> = fs::read_dir(&directory)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("settings.json.bak.")
            })
            .collect();
        assert_eq!(backups.len(), 1);
        assert_eq!(fs::read(backups[0].path()).unwrap(), b"{not valid json");
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn malformed_field_recovers_per_field_and_keeps_extra_keys() {
        let directory = std::env::temp_dir().join(format!(
            "glacier-eq-settings-malformed-{}-{}",
            std::process::id(),
            crate::clock::SystemTime::now()
                .duration_since(crate::clock::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("settings.json");
        fs::write(
            &path,
            r#"{"live_apply":"yes","theme":"nord","language":"de","legacyOnlyFutureKey":{"a":1}}"#,
        )
        .unwrap();
        let loaded = load_settings_from_path(&path);
        assert!(loaded.live_apply); // malformed recovers to the new default-on
        assert_eq!(loaded.theme, "nord");
        assert_eq!(loaded.language_preference(), "de");
        assert!(loaded.extra.contains_key("legacyOnlyFutureKey"));
        let saved: JsonValue = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(saved["theme"], "nord");
        assert_eq!(saved["language"], "de");
        assert_eq!(saved["live_apply"], true);
        assert_eq!(saved["legacyOnlyFutureKey"]["a"], 1);
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn oversized_settings_are_renamed_not_read_into_memory() {
        let directory = std::env::temp_dir().join(format!(
            "glacier-eq-settings-large-{}-{}",
            std::process::id(),
            crate::clock::SystemTime::now()
                .duration_since(crate::clock::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("settings.json");
        let file = fs::File::create(&path).unwrap();
        file.set_len(MAX_SETTINGS_BYTES + 1).unwrap();
        drop(file);
        let loaded = load_settings_from_path(&path);
        assert!(loaded.auto_pull_on_connect);
        let backups: Vec<_> = fs::read_dir(&directory)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("settings.json.bak.")
            })
            .collect();
        assert_eq!(backups.len(), 1);
        assert_eq!(
            fs::metadata(backups[0].path()).unwrap().len(),
            MAX_SETTINGS_BYTES + 1
        );
        assert!(path.is_file());
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn unix_data_dir_ignores_empty_and_relative_xdg() {
        let empty = std::ffi::OsStr::new("");
        let relative = std::ffi::OsStr::new("relative-data");
        let home = std::ffi::OsStr::new("/home/tester");
        assert_eq!(
            resolve_unix_data_dir_from("com.bukutsu.glaciereq", Some(empty), Some(home)).unwrap(),
            PathBuf::from("/home/tester/.local/share/com.bukutsu.glaciereq")
        );
        assert_eq!(
            resolve_unix_data_dir_from("com.bukutsu.glaciereq", Some(relative), Some(home))
                .unwrap(),
            PathBuf::from("/home/tester/.local/share/com.bukutsu.glaciereq")
        );
        assert_eq!(
            resolve_unix_data_dir_from(
                "com.bukutsu.glaciereq",
                Some(std::ffi::OsStr::new("/tmp/xdg")),
                Some(home),
            )
            .unwrap(),
            PathBuf::from("/tmp/xdg/com.bukutsu.glaciereq")
        );
    }
}
