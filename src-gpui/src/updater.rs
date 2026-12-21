// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Native in-app update support, check, verified download and install.
//!
//! Talks to the GPUI updater endpoint and verifies artifacts with the
//! same minisign public key. Packaged builds (Linux AppImage, Windows NSIS)
//! can replace themselves; development and unknown builds stay unsupported.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use base64::Engine as _;
#[cfg(not(target_family = "wasm"))]
use minisign_verify::{PublicKey, Signature};
use semver::Version;
use serde_json::Value;

pub const UPDATE_ENDPOINT: &str =
    "https://github.com/Bukutsu/glacier-eq/releases/latest/download/latest-gpui.json";
const MAX_UPDATE_BYTES: u64 = 512 * 1024 * 1024;
const MAX_FEED_BYTES: u64 = 1024 * 1024;
/// Update signing public key (minisign key id 9411C90E8264B780).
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
    if cfg!(debug_assertions) {
        return UpdateSupport {
            supported: false,
            reason: Some(UnsupportedReason::Unpackaged),
            kind: None,
        };
    }
    match option_env!("GLACIER_EQ_UPDATE_KIND") {
        Some("system") => UpdateSupport {
            supported: false,
            reason: Some(UnsupportedReason::SystemPackage),
            kind: None,
        },
        Some("appimage") if running_appimage_target().is_ok() => UpdateSupport {
            supported: true,
            reason: None,
            kind: Some(UpdateKind::AppImage),
        },
        Some("nsis") if cfg!(target_os = "windows") => UpdateSupport {
            supported: true,
            reason: None,
            kind: Some(UpdateKind::Nsis),
        },
        _ => UpdateSupport {
            supported: false,
            reason: Some(UnsupportedReason::Unpackaged),
            kind: None,
        },
    }
}

#[cfg(target_os = "linux")]
fn running_appimage_target() -> Result<PathBuf, String> {
    let appimage = std::env::var_os("APPIMAGE")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| "APPIMAGE is not set; cannot locate the installed AppImage".to_string())?;
    let appdir = std::env::var_os("APPDIR")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| {
            "APPDIR is not set; this process is not running from an AppImage".to_string()
        })?;
    let appdir =
        fs::canonicalize(&appdir).map_err(|error| format!("Could not resolve APPDIR: {error}"))?;
    let executable = std::env::current_exe()
        .map_err(|error| format!("Could not resolve current executable: {error}"))?;
    let executable = fs::canonicalize(&executable)
        .map_err(|error| format!("Could not resolve current executable: {error}"))?;
    verify_appimage_layout(&appdir, &executable)?;
    let metadata =
        fs::metadata(&appimage).map_err(|error| format!("APPIMAGE is not accessible: {error}"))?;
    if !metadata.is_file() {
        return Err("APPIMAGE does not point to a regular file".to_string());
    }
    verify_appimage_mount(&appdir, &appimage)?;
    Ok(appimage)
}

#[cfg(any(target_os = "linux", test))]
fn verify_appimage_layout(appdir: &Path, executable: &Path) -> Result<(), String> {
    if executable.starts_with(appdir) {
        Ok(())
    } else {
        Err("APPIMAGE/APPDIR do not belong to the running process".to_string())
    }
}

#[cfg(target_os = "linux")]
fn verify_appimage_mount(appdir: &Path, appimage: &Path) -> Result<(), String> {
    let mountinfo = fs::read_to_string("/proc/self/mountinfo")
        .map_err(|error| format!("Could not inspect process mounts: {error}"))?;
    let source = mountinfo_source_for(appdir, &mountinfo)
        .ok_or_else(|| "Could not verify the running AppImage mount".to_string())?;
    let source = fs::canonicalize(&source)
        .map_err(|error| format!("Could not resolve AppImage mount source: {error}"))?;
    let target = fs::canonicalize(appimage)
        .map_err(|error| format!("Could not resolve APPIMAGE: {error}"))?;
    if source == target {
        Ok(())
    } else {
        Err("APPIMAGE does not match the running AppImage mount".to_string())
    }
}

#[cfg(any(target_os = "linux", test))]
fn decode_mount_path(field: &str) -> String {
    let mut bytes = Vec::with_capacity(field.len());
    let raw = field.as_bytes();
    let mut index = 0;
    while index < raw.len() {
        if raw[index] == b'\\' && index + 3 < raw.len() {
            let digits = &raw[index + 1..index + 4];
            if digits.iter().all(|byte| (b'0'..=b'7').contains(byte)) {
                let value = (digits[0] - b'0') * 64 + (digits[1] - b'0') * 8 + (digits[2] - b'0');
                bytes.push(value);
                index += 4;
                continue;
            }
        }
        bytes.push(raw[index]);
        index += 1;
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(any(target_os = "linux", test))]
fn mountinfo_source_for(appdir: &Path, mountinfo: &str) -> Option<PathBuf> {
    let target = decode_mount_path(appdir.to_string_lossy().as_ref());
    for line in mountinfo.lines() {
        let Some((left, right)) = line.split_once(" - ") else {
            continue;
        };
        let Some(mount_point) = left.split_whitespace().nth(4) else {
            continue;
        };
        if decode_mount_path(mount_point) != target {
            continue;
        }
        let source = right.split_whitespace().nth(1)?;
        return Some(PathBuf::from(decode_mount_path(source)));
    }
    None
}

#[cfg(not(target_os = "linux"))]
fn running_appimage_target() -> Result<PathBuf, String> {
    Err("AppImage updates are only supported on Linux".to_string())
}

fn platform_key(kind: UpdateKind) -> &'static str {
    match kind {
        UpdateKind::AppImage => "linux-x86_64-gpui-appimage",
        UpdateKind::Nsis => "windows-x86_64-gpui-nsis",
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

fn parse_version(version: &str) -> Option<Version> {
    Version::parse(version.trim().trim_start_matches('v')).ok()
}

/// True when candidate is strictly newer than current under SemVer precedence.
pub fn is_newer_version(candidate: &str, current: &str) -> bool {
    let (Some(candidate), Some(current)) = (parse_version(candidate), parse_version(current))
    else {
        return false;
    };
    candidate.cmp_precedence(&current) == std::cmp::Ordering::Greater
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

#[cfg(not(target_family = "wasm"))]
pub fn check_for_update(
    kind: UpdateKind,
    current_version: &str,
) -> Result<Option<AvailableUpdate>, String> {
    let agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_global(Some(Duration::from_secs(30)))
        .user_agent(format!("Glacier-EQ/{current_version}"))
        .build()
        .new_agent();
    let mut response = agent
        .get(UPDATE_ENDPOINT)
        .call()
        .map_err(|error| error.to_string())?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("GitHub returned {status}"));
    }
    let total: u64 = response
        .headers()
        .get("content-length")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    if total > MAX_FEED_BYTES {
        return Err("Update feed response is too large".to_string());
    }
    let mut body = Vec::new();
    response
        .body_mut()
        .as_reader()
        .take(MAX_FEED_BYTES + 1)
        .read_to_end(&mut body)
        .map_err(|error| error.to_string())?;
    if body.len() as u64 > MAX_FEED_BYTES {
        return Err("Update feed response is too large".to_string());
    }
    let body =
        String::from_utf8(body).map_err(|error| format!("Update feed is not UTF-8: {error}"))?;
    parse_update_response(&body, kind, current_version)
}
#[cfg(target_family = "wasm")]
pub fn check_for_update(
    _kind: UpdateKind,
    _current_version: &str,
) -> Result<Option<AvailableUpdate>, String> {
    Err("Updates are not available in the browser".to_string())
}

#[cfg(not(target_family = "wasm"))]
fn validate_update_url(url: &str) -> Result<String, String> {
    let parsed: ureq::http::Uri = url
        .parse()
        .map_err(|error| format!("Invalid update URL: {error}"))?;
    if parsed.scheme_str() != Some("https") {
        return Err("Update downloads require HTTPS".to_string());
    }
    if parsed.host().is_none() {
        return Err("Update URL is missing a host".to_string());
    }
    Ok(url.to_string())
}
#[cfg(target_family = "wasm")]
fn validate_update_url(url: &str) -> Result<String, String> {
    if !url.starts_with("https://") || url.len() <= "https://".len() {
        return Err("Update downloads require HTTPS".to_string());
    }
    Ok(url.to_string())
}

fn artifact_file_name(update: &AvailableUpdate) -> Result<String, String> {
    let url = validate_update_url(&update.url)?;
    let path = url.split('?').next().unwrap_or(&url);
    path.rsplit('/')
        .next()
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .ok_or_else(|| "Update URL has no artifact file name".to_string())
}

pub fn updates_dir() -> Result<PathBuf, String> {
    Ok(glacier_platform::dirs::data_dir()?.join("updates"))
}

fn artifact_path(update: &AvailableUpdate) -> Result<PathBuf, String> {
    let raw = artifact_file_name(update)?;
    let safe: String = raw
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_'))
        .collect();
    let safe = if safe.is_empty() || safe == "." || safe == ".." {
        "update-artifact".to_string()
    } else {
        safe
    };
    Ok(updates_dir()?.join(safe))
}

#[cfg(not(target_family = "wasm"))]
fn decode_update_signature(update: &AvailableUpdate) -> Result<(Signature, PublicKey), String> {
    let expected_file = artifact_file_name(update)?;
    let signature_text = base64::engine::general_purpose::STANDARD
        .decode(update.signature.trim())
        .map_err(|error| format!("Could not decode update signature: {error}"))?;
    let signature_text = String::from_utf8(signature_text)
        .map_err(|error| format!("Invalid update signature: {error}"))?;
    let signature = Signature::decode(&signature_text)
        .map_err(|error| format!("Invalid update signature: {error}"))?;
    verify_trusted_comment(signature.trusted_comment(), &expected_file, &update.version)?;
    let public_key = PublicKey::from_base64(UPDATE_PUBLIC_KEY)
        .map_err(|error| format!("Invalid update public key: {error}"))?;
    Ok((signature, public_key))
}
#[cfg(target_family = "wasm")]
fn decode_update_signature(_update: &AvailableUpdate) -> Result<((), ()), String> {
    Err("Updates are not available in the browser".to_string())
}

fn verify_trusted_comment(
    comment: &str,
    expected_file: &str,
    expected_version: &str,
) -> Result<(), String> {
    let mut file = None;
    let mut version = None;
    for token in comment.split_whitespace() {
        if let Some(value) = token.strip_prefix("file:") {
            if file.replace(value).is_some() {
                return Err("Update signature contains duplicate file metadata".to_string());
            }
        } else if let Some(value) = token.strip_prefix("version:")
            && version.replace(value).is_some()
        {
            return Err("Update signature contains duplicate version metadata".to_string());
        }
    }
    if file != Some(expected_file) {
        return Err("Update signature does not match the artifact name".to_string());
    }
    // The signer emits only timestamp/file tokens; when a version
    // token is present it must still agree with the feed.
    if version.is_some_and(|version| version != expected_version) {
        return Err("Update signature does not match the version".to_string());
    }
    Ok(())
}

#[cfg(not(target_family = "wasm"))]
fn verify_artifact_reader<R: Read>(
    reader: &mut R,
    signature: &Signature,
    public_key: &PublicKey,
) -> Result<(), String> {
    let mut verifier = public_key
        .verify_stream(signature)
        .map_err(|error| format!("Update signature verification failed: {error}"))?;
    let mut chunk = [0u8; 64 * 1024];
    loop {
        let read = reader
            .read(&mut chunk)
            .map_err(|error| format!("Could not read update artifact: {error}"))?;
        if read == 0 {
            break;
        }
        verifier.update(&chunk[..read]);
    }
    verifier
        .finalize()
        .map_err(|error| format!("Update signature verification failed: {error}"))
}
#[cfg(target_family = "wasm")]
fn verify_artifact_reader<R: Read>(
    _reader: &mut R,
    _signature: &(),
    _public_key: &(),
) -> Result<(), String> {
    Err("Updates are not available in the browser".to_string())
}

#[cfg(not(target_family = "wasm"))]
pub fn download_update(
    update: &AvailableUpdate,
    progress: &UpdateProgress,
) -> Result<PathBuf, String> {
    let url = validate_update_url(&update.url)?;
    let (signature, public_key) = decode_update_signature(update)?;
    let mut verifier = public_key
        .verify_stream(&signature)
        .map_err(|error| format!("Update signature verification failed: {error}"))?;
    let agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_global(Some(Duration::from_secs(600)))
        .user_agent(format!("Glacier-EQ/{}", update.version))
        .build()
        .new_agent();
    let mut response = agent.get(&url).call().map_err(|error| error.to_string())?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("Download failed: {status}"));
    }
    let total: u64 = response
        .headers()
        .get("content-length")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    if total > MAX_UPDATE_BYTES {
        return Err("Update artifact is too large".to_string());
    }
    progress.total.store(total, Ordering::Relaxed);
    let destination = artifact_path(update)?;
    let mut temporary =
        glacier_platform::storage::AtomicFile::create(&destination, ".glacier-eq-update-")?;
    let mut chunk = [0u8; 64 * 1024];
    let mut received = 0u64;
    let mut reader = response.body_mut().as_reader();
    loop {
        let read = reader
            .read(&mut chunk)
            .map_err(|error| format!("Download failed: {error}"))?;
        if read == 0 {
            break;
        }
        received += read as u64;
        if received > MAX_UPDATE_BYTES {
            return Err("Update artifact is too large".to_string());
        }
        temporary.write_all(&chunk[..read])?;
        verifier.update(&chunk[..read]);
        progress.received.store(received, Ordering::Relaxed);
    }
    verifier
        .finalize()
        .map_err(|error| format!("Update signature verification failed: {error}"))?;
    temporary.commit(false)?;
    progress.received.store(received, Ordering::Relaxed);
    progress.total.store(received, Ordering::Relaxed);
    Ok(destination)
}
#[cfg(target_family = "wasm")]
pub fn download_update(
    _update: &AvailableUpdate,
    _progress: &UpdateProgress,
) -> Result<PathBuf, String> {
    Err("Updates are not available in the browser".to_string())
}

/// Installs a verified update and restarts the app. Re-verifies the artifact
/// from an open handle so a file swapped after download cannot be installed.
pub fn install_update(path: &Path, update: &AvailableUpdate) -> Result<(), String> {
    let (signature, public_key) = decode_update_signature(update)?;
    let mut source =
        fs::File::open(path).map_err(|error| format!("Could not open update artifact: {error}"))?;
    verify_artifact_reader(&mut source, &signature, &public_key)?;
    {
        use std::io::{Seek, SeekFrom};
        source
            .seek(SeekFrom::Start(0))
            .map_err(|error| format!("Could not rewind update artifact: {error}"))?;
    }
    match update.kind {
        UpdateKind::AppImage => {
            let target = running_appimage_target()?;
            let mut staged =
                glacier_platform::storage::AtomicFile::create(&target, ".glacier-eq-update-")?;
            std::io::copy(&mut source, staged.file_mut())
                .map_err(|error| format!("Could not stage update: {error}"))?;
            staged.commit(true)?;
            std::process::Command::new(&target)
                .spawn()
                .map_err(|error| format!("Could not restart updated app: {error}"))?;
            std::process::exit(0);
        }
        UpdateKind::Nsis => {
            #[cfg(target_os = "windows")]
            {
                let installer = std::env::temp_dir()
                    .join(format!("glacier-eq-update-{}.exe", std::process::id()));
                let mut staged = glacier_platform::storage::AtomicFile::create(
                    &installer,
                    ".glacier-eq-install-",
                )?;
                std::io::copy(&mut source, staged.file_mut())
                    .map_err(|error| format!("Could not stage installer: {error}"))?;
                staged.commit(false)?;
                std::process::Command::new(&installer)
                    .arg("/S")
                    .spawn()
                    .map_err(|error| format!("Could not start installer: {error}"))?;
                std::process::exit(0);
            }
            #[cfg(not(target_os = "windows"))]
            {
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
        assert!(is_newer_version("0.20.0-rc.10", "0.20.0-rc.9"));
        assert!(is_newer_version("0.21.0+build.1", "0.20.0"));
        assert!(!is_newer_version("0.21", "0.20.0"));
        assert!(!is_newer_version("1.0.0+build2", "1.0.0+build1"));
    }

    #[test]
    fn update_download_requires_https_and_matches_artifact_comment() {
        let insecure = AvailableUpdate {
            version: "9.9.9".into(),
            notes: None,
            url: "http://example.com/app.AppImage".into(),
            signature: "unused".into(),
            kind: UpdateKind::AppImage,
        };
        let error = validate_update_url(&insecure.url).unwrap_err();
        assert!(error.contains("HTTPS"));
        let secure = AvailableUpdate {
            url: "https://example.com/Glacier-EQ.AppImage".into(),
            ..insecure
        };
        assert_eq!(artifact_file_name(&secure).unwrap(), "Glacier-EQ.AppImage");
        let progress = UpdateProgress::default();
        assert!(download_update(&secure, &progress).is_err());
    }

    #[test]
    fn parses_update_feed_and_platform() {
        let feed = r#"{
            "version": "9.9.9",
            "notes": "Big changes",
            "platforms": {
                "linux-x86_64-gpui-appimage": {"url": "https://example.com/app.AppImage", "signature": "sig"},
                "windows-x86_64-gpui-nsis": {"url": "https://example.com/setup.exe", "signature": "win"}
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
    fn trusted_comment_requires_exact_file_and_version_fields() {
        let comment = "timestamp:123 file:Glacier-EQ.AppImage version:1.2.3";
        assert!(verify_trusted_comment(comment, "Glacier-EQ.AppImage", "1.2.3").is_ok());
        assert!(verify_trusted_comment(comment, "Other.AppImage", "1.2.3").is_err());
        assert!(verify_trusted_comment(comment, "Glacier-EQ.AppImage", "1.2.30").is_err());
        // Signer output: timestamp + file only.
        let signed = "timestamp:1700000000\tfile:Glacier-EQ.AppImage";
        assert!(verify_trusted_comment(signed, "Glacier-EQ.AppImage", "1.2.3").is_ok());
        assert!(verify_trusted_comment(signed, "Other.AppImage", "1.2.3").is_err());
        assert!(
            verify_trusted_comment(
                "file:Glacier-EQ.AppImage file:Other version:1.2.3",
                "Glacier-EQ.AppImage",
                "1.2.3"
            )
            .is_err()
        );
    }

    #[test]
    fn mountinfo_source_matches_exact_mount_point() {
        let info = "36 35 0:32 / /tmp/.mount_Glacier rw - fuse.AppImage /home/u/Apps/Glacier-EQ.AppImage ro
";
        assert_eq!(
            mountinfo_source_for(Path::new("/tmp/.mount_Glacier"), info),
            Some(PathBuf::from("/home/u/Apps/Glacier-EQ.AppImage"))
        );
        assert_eq!(mountinfo_source_for(Path::new("/tmp/other"), info), None);
        let escaped = concat!(
            r"36 35 0:32 / /tmp/.mount_A\040B rw - fuse.AppImage /home/u/My\040App.AppImage ro",
            "\n"
        );
        assert_eq!(
            mountinfo_source_for(Path::new("/tmp/.mount_A B"), escaped),
            Some(PathBuf::from("/home/u/My App.AppImage"))
        );
    }

    #[test]
    fn appimage_marker_requires_matching_apdir() {
        assert!(
            verify_appimage_layout(
                Path::new("/tmp/.mount_glacier/usr"),
                Path::new("/tmp/.mount_glacier/usr/bin/glacier-eq-gpui")
            )
            .is_ok()
        );
        assert!(
            verify_appimage_layout(
                Path::new("/tmp/.mount_cursor/usr"),
                Path::new("/usr/bin/glacier-eq-gpui")
            )
            .is_err()
        );
    }

    #[test]
    fn update_feed_missing_platform_is_reported() {
        let feed = r#"{"version":"9.9.9","platforms":{}}"#;
        assert!(parse_update_response(feed, UpdateKind::AppImage, "0.20.0").is_err());
    }
}
