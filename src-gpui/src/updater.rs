// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Native in-app update support, check, verified download and install.
//!
//! Talks to the same Tauri updater endpoint and verifies artifacts with the
//! same minisign public key. Packaged builds (Linux AppImage, Windows NSIS)
//! can replace themselves; development and unknown builds stay unsupported.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use base64::Engine as _;
use minisign_verify::{PublicKey, Signature};
use serde_json::Value;

use crate::settings;

pub const UPDATE_ENDPOINT: &str =
    "https://github.com/Bukutsu/glacier-eq/releases/latest/download/latest.json";
/// Public key from src-tauri/tauri.conf.json (minisign key id 9411C90E8264B780).
const UPDATE_PUBLIC_KEY: &str = "RWSAt2SCDskRlP6kLxuRjo3xOQAhS50pxOV4fxXvrvzgTtZMyUScsXRD";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnsupportedReason {
    SystemPackage,
    Unpackaged,
}

impl UnsupportedReason {
    pub fn key(self) -> &'static str {
        match self {
            Self::SystemPackage => "settings:updates.unsupported.systemPackage",
            Self::Unpackaged => "settings:updates.unsupported.unpackaged",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateKind {
    AppImage,
    Nsis,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UpdateSupport {
    pub supported: bool,
    pub reason: Option<UnsupportedReason>,
    pub kind: Option<UpdateKind>,
}

pub fn detect_support() -> UpdateSupport {
    let override_kind = std::env::var("GLACIER_EQ_UPDATE_KIND").ok();
    let build_kind = option_env!("GLACIER_EQ_UPDATE_KIND");
    let kind = override_kind.as_deref().or(build_kind);
    match kind {
        Some("system") => UpdateSupport {
            supported: false,
            reason: Some(UnsupportedReason::SystemPackage),
            kind: None,
        },
        Some("appimage") => UpdateSupport {
            supported: true,
            reason: None,
            kind: Some(UpdateKind::AppImage),
        },
        Some("nsis") => UpdateSupport {
            supported: true,
            reason: None,
            kind: Some(UpdateKind::Nsis),
        },
        _ => {
            if !cfg!(debug_assertions) {
                #[cfg(target_os = "linux")]
                {
                    if std::env::var_os("APPIMAGE")
                        .filter(|value| !value.is_empty())
                        .is_some_and(|path| Path::new(&path).is_file())
                    {
                        return UpdateSupport {
                            supported: true,
                            reason: None,
                            kind: Some(UpdateKind::AppImage),
                        };
                    }
                }
            }
            UpdateSupport {
                supported: false,
                reason: Some(UnsupportedReason::Unpackaged),
                kind: None,
            }
        }
    }
}

fn platform_key(kind: UpdateKind) -> &'static str {
    match kind {
        UpdateKind::AppImage => "linux-x86_64-appimage",
        UpdateKind::Nsis => "windows-x86_64-nsis",
    }
}

#[derive(Clone, Debug)]
pub struct AvailableUpdate {
    pub version: String,
    pub notes: Option<String>,
    pub url: String,
    pub signature: String,
    pub kind: UpdateKind,
}

#[derive(Clone, Debug)]
pub enum UpdateState {
    Unsupported(UnsupportedReason),
    Idle,
    Checking,
    UpToDate,
    Available,
    Downloading {
        version: String,
        progress: f32,
        total_known: bool,
    },
    Ready {
        version: String,
    },
    Restarting {
        version: String,
    },
    Error {
        message: String,
    },
}

#[derive(Clone, Debug, Default)]
pub struct UpdateProgress {
    pub received: Arc<AtomicU64>,
    pub total: Arc<AtomicU64>,
}

impl UpdateProgress {
    pub fn percent(&self) -> (f32, bool) {
        let total = self.total.load(Ordering::Relaxed);
        let received = self.received.load(Ordering::Relaxed);
        if total == 0 {
            return (0.0, false);
        }
        (received.min(total) as f32 / total as f32, true)
    }
}

fn parse_version(version: &str) -> Option<(u64, u64, u64, Option<String>)> {
    let trimmed = version.trim().trim_start_matches('v');
    let (core, pre) = match trimmed.split_once('-') {
        Some((core, pre)) => (core, Some(pre.to_string())),
        None => (trimmed, None),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch, pre))
}

/// True when `candidate` is strictly newer than `current`.
pub fn is_newer_version(candidate: &str, current: &str) -> bool {
    let (Some(candidate), Some(current)) = (parse_version(candidate), parse_version(current))
    else {
        return false;
    };
    if candidate.0 != current.0 {
        return candidate.0 > current.0;
    }
    if candidate.1 != current.1 {
        return candidate.1 > current.1;
    }
    if candidate.2 != current.2 {
        return candidate.2 > current.2;
    }
    match (&candidate.3, &current.3) {
        (Some(_), None) => false,
        (None, Some(_)) => true,
        (Some(left), Some(right)) => left > right,
        (None, None) => false,
    }
}

fn parse_update_response(
    body: &str,
    kind: UpdateKind,
    current_version: &str,
) -> Result<Option<AvailableUpdate>, String> {
    let value: Value =
        serde_json::from_str(body).map_err(|error| format!("Invalid update feed: {error}"))?;
    let version = value
        .get("version")
        .and_then(Value::as_str)
        .ok_or_else(|| "Update feed is missing a version".to_string())?
        .to_string();
    if !is_newer_version(&version, current_version) {
        return Ok(None);
    }
    let notes = value
        .get("notes")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|notes| !notes.is_empty())
        .map(str::to_string);
    let platform = value
        .get("platforms")
        .and_then(Value::as_object)
        .and_then(|platforms| platforms.get(platform_key(kind)))
        .ok_or_else(|| format!("Update feed has no build for {}", platform_key(kind)))?;
    let url = platform
        .get("url")
        .and_then(Value::as_str)
        .ok_or_else(|| "Update platform entry is missing a URL".to_string())?
        .to_string();
    let signature = platform
        .get("signature")
        .and_then(Value::as_str)
        .ok_or_else(|| "Update platform entry is missing a signature".to_string())?
        .to_string();
    Ok(Some(AvailableUpdate {
        version,
        notes,
        url,
        signature,
        kind,
    }))
}

pub fn check_for_update(
    kind: UpdateKind,
    current_version: &str,
) -> Result<Option<AvailableUpdate>, String> {
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(30))
        .user_agent(format!("Glacier-EQ/{current_version}"))
        .build()
        .map_err(|error| format!("Could not create HTTP client: {error}"))?;
    let response = client
        .get(UPDATE_ENDPOINT)
        .send()
        .map_err(|error| error.to_string())?;
    if !response.status().is_success() {
        return Err(format!("GitHub returned {}", response.status()));
    }
    let body = response.text().map_err(|error| error.to_string())?;
    parse_update_response(&body, kind, current_version)
}

fn verify_signature(bytes: &[u8], signature_b64: &str) -> Result<(), String> {
    let signature_text = base64::engine::general_purpose::STANDARD
        .decode(signature_b64.trim())
        .map_err(|error| format!("Could not decode update signature: {error}"))?;
    let signature_text = String::from_utf8(signature_text)
        .map_err(|error| format!("Invalid update signature: {error}"))?;
    let signature = Signature::decode(&signature_text)
        .map_err(|error| format!("Invalid update signature: {error}"))?;
    let public_key = PublicKey::from_base64(UPDATE_PUBLIC_KEY)
        .map_err(|error| format!("Invalid update public key: {error}"))?;
    let mut verifier = public_key
        .verify_stream(&signature)
        .map_err(|error| format!("Update signature verification failed: {error}"))?;
    verifier.update(bytes);
    verifier
        .finalize()
        .map_err(|error| format!("Update signature verification failed: {error}"))
}

pub fn updates_dir() -> Result<PathBuf, String> {
    Ok(settings::data_dir()?.join("updates"))
}

fn artifact_path(update: &AvailableUpdate) -> Result<PathBuf, String> {
    let name = update
        .url
        .rsplit('/')
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or("update-artifact")
        .split('?')
        .next()
        .unwrap_or("update-artifact");
    let safe: String = name
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_'))
        .collect();
    let safe = if safe.is_empty() {
        "update-artifact".to_string()
    } else {
        safe
    };
    Ok(updates_dir()?.join(safe))
}

pub fn download_update(
    update: &AvailableUpdate,
    progress: &UpdateProgress,
) -> Result<PathBuf, String> {
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(600))
        .user_agent(format!("Glacier-EQ/{}", update.version))
        .build()
        .map_err(|error| format!("Could not create HTTP client: {error}"))?;
    let mut response = client
        .get(&update.url)
        .send()
        .map_err(|error| error.to_string())?;
    if !response.status().is_success() {
        return Err(format!("Download failed: {}", response.status()));
    }
    let total = response.content_length().unwrap_or(0);
    progress.total.store(total, Ordering::Relaxed);
    let directory = updates_dir()?;
    fs::create_dir_all(&directory)
        .map_err(|error| format!("Could not create update directory: {error}"))?;
    let destination = artifact_path(update)?;
    let temporary = destination.with_extension(format!("part.{}", std::process::id()));
    let mut file = fs::File::create(&temporary)
        .map_err(|error| format!("Could not create update file: {error}"))?;
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 64 * 1024];
    let result = (|| -> Result<(), String> {
        loop {
            let read = response
                .read(&mut chunk)
                .map_err(|error| format!("Download failed: {error}"))?;
            if read == 0 {
                break;
            }
            file.write_all(&chunk[..read])
                .map_err(|error| format!("Could not write update file: {error}"))?;
            bytes.extend_from_slice(&chunk[..read]);
            progress
                .received
                .store(bytes.len() as u64, Ordering::Relaxed);
        }
        file.flush()
            .map_err(|error| format!("Could not write update file: {error}"))?;
        drop(file);
        verify_signature(&bytes, &update.signature)?;
        if destination.exists() {
            let _ = fs::remove_file(&destination);
        }
        fs::rename(&temporary, &destination)
            .map_err(|error| format!("Could not store update file: {error}"))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result?;
    Ok(destination)
}

/// Installs a verified update and restarts the app. Returns an error without
/// touching the running installation when support or artifacts are missing.
pub fn install_update(path: &Path, kind: UpdateKind) -> Result<(), String> {
    match kind {
        UpdateKind::AppImage => {
            let target = std::env::var_os("APPIMAGE")
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
                .ok_or_else(|| "APPIMAGE is not set; cannot replace the AppImage".to_string())?;
            let parent = target
                .parent()
                .ok_or_else(|| "AppImage path has no parent".to_string())?;
            let temporary = parent.join(format!(".glacier-eq-update-{}", std::process::id()));
            fs::copy(path, &temporary)
                .map_err(|error| format!("Could not stage update: {error}"))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&temporary, fs::Permissions::from_mode(0o755))
                    .map_err(|error| format!("Could not mark update executable: {error}"))?;
            }
            fs::rename(&temporary, &target)
                .map_err(|error| format!("Could not replace AppImage: {error}"))?;
            std::process::Command::new(&target)
                .spawn()
                .map_err(|error| format!("Could not restart updated app: {error}"))?;
            std::process::exit(0);
        }
        UpdateKind::Nsis => {
            #[cfg(target_os = "windows")]
            {
                std::process::Command::new(path)
                    .arg("/S")
                    .spawn()
                    .map_err(|error| format!("Could not start installer: {error}"))?;
                std::process::exit(0);
            }
            #[cfg(not(target_os = "windows"))]
            {
                let _ = path;
                Err("This update package can only be installed on Windows".to_string())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_comparison_handles_release_and_prerelease() {
        assert!(is_newer_version("0.21.0", "0.20.0"));
        assert!(is_newer_version("0.20.1", "0.20.0"));
        assert!(!is_newer_version("0.20.0", "0.20.0"));
        assert!(!is_newer_version("0.19.9", "0.20.0"));
        assert!(is_newer_version("0.20.0", "0.20.0-rc.1"));
        assert!(!is_newer_version("0.20.0-rc.1", "0.20.0"));
        assert!(!is_newer_version("garbage", "0.20.0"));
    }

    #[test]
    fn parses_tauri_update_feed_and_platform() {
        let feed = r#"{
            "version": "9.9.9",
            "notes": "Big changes",
            "platforms": {
                "linux-x86_64-appimage": {"url": "https://example.com/app.AppImage", "signature": "sig"},
                "windows-x86_64-nsis": {"url": "https://example.com/setup.exe", "signature": "win"}
            }
        }"#;
        let update = parse_update_response(feed, UpdateKind::AppImage, "0.20.0")
            .unwrap()
            .unwrap();
        assert_eq!(update.version, "9.9.9");
        assert_eq!(update.notes.as_deref(), Some("Big changes"));
        assert_eq!(update.url, "https://example.com/app.AppImage");
        let windows = parse_update_response(feed, UpdateKind::Nsis, "0.20.0")
            .unwrap()
            .unwrap();
        assert_eq!(windows.url, "https://example.com/setup.exe");
        let current = parse_update_response(feed, UpdateKind::AppImage, "9.9.9").unwrap();
        assert!(current.is_none());
    }

    #[test]
    fn update_feed_missing_platform_is_reported() {
        let feed = r#"{"version":"9.9.9","platforms":{}}"#;
        assert!(parse_update_response(feed, UpdateKind::AppImage, "0.20.0").is_err());
    }
}
