//! Opt-in polkit-elevated HID backend for Linux (port of the Tauri helper
//! in src-tauri/src/hid_helper.rs; protocol and guards are unchanged).
//!
//! The udev rule stays the primary permission path: direct hidapi access is
//! always tried first. Only when that fails with a permission error and the
//! user set GLACIER_EQ_ELEVATED_HID=1 does the app spawn this helper via
//! pkexec; the helper runs as root and handles raw HID read/write over
//! JSON-line IPC on stdin/stdout. The helper process is this same binary
//! invoked with --hid-helper (intercepted in main before any UI starts).
//!
//! The client refuses to elevate a binary that non-root users can replace
//! (every ancestor directory must be root-owned and not group/world
//! writable), so in practice this needs a system-installed build.
//!
//! Not yet exercised against real hardware in the GPUI build (no host here
//! lacks the udev rule); the protocol and guards mirror the Tauri version.

use glacier_core::device::HID_READ_BUFFER_BYTES;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::ffi::CString;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

#[cfg(unix)]
use std::os::unix::process::CommandExt;

/// Environment opt-in: elevated access is never implicit.
pub fn enabled() -> bool {
    parse_enabled(std::env::var("GLACIER_EQ_ELEVATED_HID").ok().as_deref())
}

fn parse_enabled(value: Option<&str>) -> bool {
    matches!(value, Some("1") | Some("true"))
}

// ── IPC protocol ────────────────────────────────────────────────────────

#[derive(Serialize, Deserialize)]
struct IpcMessage {
    id: u64,
    #[serde(flatten)]
    payload: IpcPayload,
}

const MAX_IPC_LINE_BYTES: usize = 1 << 20;
const MAX_HID_WRITE_BYTES: usize = 4096;
const MAX_HID_READ_TIMEOUT_MS: i32 = 1000;

#[derive(Serialize, Deserialize)]
#[serde(tag = "cmd", content = "args")]
enum IpcPayload {
    Open {
        path: String,
    },
    Close {
        path: String,
    },
    Write {
        path: String,
        data: Vec<u8>,
    },
    Read {
        path: String,
        timeout: i32,
    },
    #[cfg(target_os = "linux")]
    DawnProInputReport {
        path: String,
    },
    Shutdown,
}

#[derive(Serialize, Deserialize)]
struct IpcResponse {
    id: u64,
    #[serde(flatten)]
    payload: IpcResult,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "ok", content = "data")]
enum IpcResult {
    #[serde(rename = "ok")]
    Ok(Option<serde_json::Value>),
    #[serde(rename = "err")]
    Err(String),
}

// ── Elevated transport (main process side) ─────────────────────────────

pub struct ElevatedTransport {
    /// Taken once during cleanup; a background waiter owns slow-exiting children.
    child: Option<Child>,
    stdin: Option<BufWriter<ChildStdin>>,
    responses: Receiver<(u64, IpcResult)>,
    next_id: u64,
    /// Set when the helper missed a response deadline or died; termination is
    /// requested and every later request fails fast until the transport is
    /// replaced.
    dead: bool,
}

/// Upper bound for one helper round trip. Device reads are capped at 1 s
/// upstream; writes on a healthy device take milliseconds. A helper wedged on
/// suspended USB I/O must not hold the transport mutex forever.
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(10);
/// The first Open can wait for an interactive polkit prompt.
const AUTH_RESPONSE_TIMEOUT: Duration = Duration::from_secs(120);
/// Bound cleanup to roughly half a second even when a privileged helper ignores
/// EOF and cannot be killed by the unprivileged parent.
const REAP_ATTEMPTS: usize = 50;
const REAP_POLL_INTERVAL: Duration = Duration::from_millis(10);

/// Refuse to run as root anything a non-root user could replace: the binary
/// and every parent directory must be root-owned and not group/world-writable.
#[cfg(unix)]
fn ensure_root_controlled(exe: &std::path::Path) -> Result<(), String> {
    use std::os::unix::fs::MetadataExt;
    for path in exe.ancestors() {
        let meta = std::fs::metadata(path)
            .map_err(|e| format!("Cannot inspect {}: {e}", path.display()))?;
        if meta.uid() != 0 || meta.mode() & 0o022 != 0 {
            return Err(format!(
                "Refusing to elevate: {} is writable by non-root users. Install the app system-wide or fix USB permissions with the udev rules instead.",
                path.display()
            ));
        }
    }
    Ok(())
}

impl ElevatedTransport {
    pub fn spawn() -> Result<Self, String> {
        let exe = std::env::current_exe().map_err(|e| format!("Cannot resolve own path: {e}"))?;
        #[cfg(unix)]
        ensure_root_controlled(&exe)?;

        let mut command = Command::new("pkexec");
        command
            .arg(exe.as_os_str())
            .arg("--hid-helper")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        #[cfg(unix)]
        command.process_group(0);
        let mut child = command
            .spawn()
            .map_err(|e| {
                if e.kind() == std::io::ErrorKind::NotFound {
                    "pkexec not found. Install polkit (policykit-1) for automatic USB permission elevation.".to_string()
                } else {
                    format!("Failed to launch privileged helper: {e}")
                }
            })?;

        let stdin = BufWriter::new(child.stdin.take().expect("child stdin"));
        let stdout = child.stdout.take().expect("child stdout");
        let (tx, rx) = std::sync::mpsc::channel();
        thread::spawn(move || read_responses(stdout, tx));
        Ok(ElevatedTransport {
            child: Some(child),
            stdin: Some(stdin),
            responses: rx,
            next_id: 1,
            dead: false,
        })
    }

    /// True once the helper missed a response deadline or its stdout closed.
    /// The caller must drop this transport and spawn a fresh one.
    pub fn is_dead(&self) -> bool {
        self.dead
    }

    fn round_trip(&mut self, payload: IpcPayload) -> Result<IpcResult, String> {
        if self.dead {
            return Err("IPC helper is unresponsive".to_string());
        }
        let timeout = if self.next_id == 1 && matches!(&payload, IpcPayload::Open { .. }) {
            AUTH_RESPONSE_TIMEOUT
        } else {
            RESPONSE_TIMEOUT
        };
        let id = self.next_id;
        self.next_id += 1;

        let msg = IpcMessage { id, payload };
        let mut line = serde_json::to_string(&msg).map_err(|e| format!("IPC serialize: {e}"))?;
        line.push('\n');

        let Some(stdin) = self.stdin.as_mut() else {
            self.dead = true;
            return Err("IPC helper is unresponsive".to_string());
        };
        if let Err(e) = stdin.write_all(line.as_bytes()).and_then(|_| stdin.flush()) {
            // A write failure means the pipe or child is gone (e.g. the
            // helper was OOM-killed); flag it so callers replace the
            // transport instead of failing through it forever.
            self.dead = true;
            return Err(format!("IPC write: {e}"));
        }

        loop {
            match self.responses.recv_timeout(timeout) {
                Ok((resp_id, resp)) if resp_id == id => return Ok(resp),
                Ok(_) => continue, // stale response from an abandoned request
                Err(RecvTimeoutError::Timeout) => {
                    self.dead = true;
                    self.cleanup();
                    return Err("IPC timeout: privileged helper is unresponsive".to_string());
                }
                Err(RecvTimeoutError::Disconnected) => {
                    let error = self
                        .child
                        .as_mut()
                        .and_then(wait_for_child_exit)
                        .as_ref()
                        .and_then(authorization_exit_error)
                        .map(str::to_string)
                        .unwrap_or_else(|| "IPC read: EOF".to_string());
                    self.dead = true;
                    self.cleanup();
                    return Err(error);
                }
            }
        }
    }

    pub fn open(&mut self, path: &str) -> Result<(), String> {
        match self.round_trip(IpcPayload::Open { path: path.into() })? {
            IpcResult::Ok(_) => Ok(()),
            IpcResult::Err(e) => Err(e),
        }
    }

    pub fn close(&mut self, path: &str) -> Result<(), String> {
        match self.round_trip(IpcPayload::Close { path: path.into() })? {
            IpcResult::Ok(_) => Ok(()),
            IpcResult::Err(error) => Err(error),
        }
    }

    pub fn write(&mut self, path: &str, data: &[u8]) -> Result<(), String> {
        match self.round_trip(IpcPayload::Write {
            path: path.into(),
            data: data.to_vec(),
        })? {
            IpcResult::Ok(_) => Ok(()),
            IpcResult::Err(e) => Err(e),
        }
    }

    pub fn read(&mut self, path: &str, timeout: i32) -> Result<Vec<u8>, String> {
        match self.round_trip(IpcPayload::Read {
            path: path.into(),
            timeout,
        })? {
            IpcResult::Ok(v) => match v {
                Some(data) => {
                    serde_json::from_value(data).map_err(|e| format!("IPC deser read: {e}"))
                }
                None => Ok(vec![]),
            },
            IpcResult::Err(e) => Err(e),
        }
    }

    #[cfg(target_os = "linux")]
    pub fn dawn_pro_input_report(&mut self, path: &str) -> Result<Vec<u8>, String> {
        match self.round_trip(IpcPayload::DawnProInputReport { path: path.into() })? {
            IpcResult::Ok(Some(data)) => {
                serde_json::from_value(data).map_err(|e| format!("IPC deser Dawn Pro report: {e}"))
            }
            IpcResult::Ok(None) => Err("IPC Dawn Pro report is empty".into()),
            IpcResult::Err(error) => Err(error),
        }
    }

    fn cleanup(&mut self) {
        if let Some(stdin) = self.stdin.take() {
            // Healthy writes flush before waiting for a response. Discard any
            // leftover buffer so cleanup cannot block while flushing it.
            let (stdin, _) = stdin.into_parts();
            drop(stdin);
        }

        let Some(child) = self.child.take() else {
            return;
        };
        kill_and_reap(child);
    }
}

impl Drop for ElevatedTransport {
    fn drop(&mut self) {
        self.cleanup();
    }
}

/// Kills the helper's dedicated process group and reaps it, with an eventual
/// owner for slow exits. The group also covers shell wrappers spawned by
/// `pkexec`; killing only the tracked PID can leave a privileged descendant
/// holding the response pipe or continuing a udev operation.
pub(crate) fn kill_and_reap(mut child: Child) {
    if matches!(child.try_wait(), Ok(Some(_))) {
        // The tracked wrapper may already have exited while a descendant still
        // owns the privileged pipe/process group. Tear down that group before
        // returning; the PID came from the just-reaped child, not user input.
        kill_process_group(child.id());
        return;
    }
    kill_process_group(child.id());
    let _ = child.kill();
    if !poll_for_exit(REAP_ATTEMPTS, || child.try_wait(), thread::sleep).unwrap_or(false) {
        reap_in_background(child);
    }
}

#[cfg(unix)]
pub(crate) fn kill_process_group(pid: u32) {
    let Ok(pid) = i32::try_from(pid) else {
        return;
    };
    if pid > 0 {
        // SAFETY: the PID is used only as a process-group ID created by the
        // child immediately before launch; an invalid/reused group returns ESRCH.
        unsafe {
            libc::kill(-pid, libc::SIGKILL);
        }
    }
}

#[cfg(not(unix))]
pub(crate) fn kill_process_group(_pid: u32) {}

fn wait_for_child_exit(child: &mut Child) -> Option<std::process::ExitStatus> {
    for attempt in 0..REAP_ATTEMPTS {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) => {}
            Err(_) => return None,
        }
        if attempt + 1 < REAP_ATTEMPTS {
            thread::sleep(REAP_POLL_INTERVAL);
        }
    }
    None
}

fn authorization_exit_error(status: &std::process::ExitStatus) -> Option<&'static str> {
    matches!(status.code(), Some(126) | Some(127))
        .then_some("Authorization cancelled or failed. No device access was granted.")
}

fn reap_in_background(mut child: Child) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        if let Err(error) = child.wait() {
            eprintln!("glacier-eq: failed to reap privileged helper: {error}");
        }
    })
}

fn poll_for_exit<T>(
    attempts: usize,
    mut try_wait: impl FnMut() -> std::io::Result<Option<T>>,
    mut pause: impl FnMut(Duration),
) -> std::io::Result<bool> {
    for attempt in 0..attempts {
        if try_wait()?.is_some() {
            return Ok(true);
        }
        if attempt + 1 < attempts {
            pause(REAP_POLL_INTERVAL);
        }
    }
    Ok(false)
}

/// Reads helper responses on a dedicated thread so `round_trip` can bound its
/// wait with `recv_timeout` instead of blocking forever on `read_line`.
fn read_responses(stdout: ChildStdout, tx: Sender<(u64, IpcResult)>) {
    let mut reader = BufReader::new(stdout);
    loop {
        let mut resp_line = String::new();
        match reader.read_line(&mut resp_line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let resp: IpcResponse = match serde_json::from_str(&resp_line) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("--hid-helper transport: bad response: {e}");
                break;
            }
        };
        if tx.send((resp.id, resp.payload)).is_err() {
            break;
        }
    }
}

fn read_bounded_line<R: BufRead>(
    reader: &mut R,
    max_bytes: usize,
) -> Result<Option<Vec<u8>>, String> {
    let mut line = Vec::new();
    loop {
        let available = reader
            .fill_buf()
            .map_err(|error| format!("Failed to read helper request: {error}"))?;
        if available.is_empty() {
            return Ok((!line.is_empty()).then_some(line));
        }
        let newline = available.iter().position(|byte| *byte == b'\n');
        let take = newline.map(|index| index + 1).unwrap_or(available.len());
        if line.len().saturating_add(take) > max_bytes {
            reader.consume(take);
            return Err("helper request exceeds maximum line size".into());
        }
        line.extend_from_slice(&available[..take]);
        reader.consume(take);
        if newline.is_some() {
            return Ok(Some(line));
        }
    }
}

fn discard_line<R: BufRead>(reader: &mut R) -> Result<(), String> {
    loop {
        let available = reader
            .fill_buf()
            .map_err(|error| format!("Failed to discard helper request: {error}"))?;
        if available.is_empty() {
            return Ok(());
        }
        let take = available
            .iter()
            .position(|byte| *byte == b'\n')
            .map(|index| index + 1)
            .unwrap_or(available.len());
        let ended = available.get(take - 1) == Some(&b'\n');
        reader.consume(take);
        if ended {
            return Ok(());
        }
    }
}

// ── Helper server (--hid-helper process) ────────────────────────────────

pub fn run_helper() -> ! {
    #[cfg(target_os = "linux")]
    unsafe {
        let parent_before = libc::getppid();
        libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
        // If the parent died between spawn and prctl, the signal never fires
        // and this privileged process would linger until stdin EOF. Exit
        // immediately when we already lost the parent we started with.
        if libc::getppid() != parent_before {
            eprintln!("glacier-eq --hid-helper: parent died during startup");
            std::process::exit(0);
        }
    }

    let mut api = match hidapi::HidApi::new() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("glacier-eq --hid-helper: hidapi init failed: {e}");
            std::process::exit(1);
        }
    };
    let mut open: HashMap<String, hidapi::HidDevice> = HashMap::new();
    let stdin = std::io::stdin();
    let mut reader = BufReader::new(stdin.lock());

    loop {
        let line = match read_bounded_line(&mut reader, MAX_IPC_LINE_BYTES) {
            Ok(Some(line)) => line,
            Ok(None) => break,
            Err(error) => {
                eprintln!("--hid-helper: {error}");
                let _ = discard_line(&mut reader);
                continue;
            }
        };
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }

        let msg: IpcMessage = match serde_json::from_slice(&line) {
            Ok(m) => m,
            Err(e) => {
                eprintln!("--hid-helper: bad request: {e}");
                continue;
            }
        };

        let shutdown = matches!(msg.payload, IpcPayload::Shutdown);
        let result = dispatch(&mut api, &mut open, msg.payload);

        if let Ok(json) = serde_json::to_string(&IpcResponse {
            id: msg.id,
            payload: result,
        }) {
            println!("{json}");
            let _ = std::io::stdout().flush();
        }

        if shutdown {
            break;
        }
    }

    std::process::exit(0);
}

#[cfg(target_os = "linux")]
fn read_dawn_pro_input_report(device: &hidapi::HidDevice) -> Result<Vec<u8>, String> {
    let mut report = [0u8; 9];
    match device.get_input_report(&mut report) {
        Ok(length) if length <= report.len() => Ok(report[..length].to_vec()),
        Ok(length) => Err(format!(
            "Oversized Dawn Pro reply: expected at most {} bytes, got {length}",
            report.len()
        )),
        Err(error) => {
            let length = device
                .read_timeout(&mut report[1..], 500)
                .map_err(|read_error| {
                    format!("Dawn Pro report: {error}; interrupt read: {read_error}")
                })?;
            if length == 0 {
                return Err(error.to_string());
            }
            if length >= report.len() {
                return Err(format!(
                    "Oversized Dawn Pro interrupt reply: expected at most {} bytes, got {length}",
                    report.len() - 1
                ));
            }
            Ok(report[..length + 1].to_vec())
        }
    }
}

fn ensure_complete_write(expected: usize, actual: usize) -> Result<(), String> {
    // Windows pads short payloads to the device's output report length and
    // reports the padded length. Only a result shorter than our payload is a
    // partial write.
    if actual >= expected {
        Ok(())
    } else {
        Err(format!(
            "Short HID write: expected at least {expected} bytes, actual {actual}"
        ))
    }
}

fn dispatch(
    api: &mut hidapi::HidApi,
    open: &mut HashMap<String, hidapi::HidDevice>,
    payload: IpcPayload,
) -> IpcResult {
    match payload {
        IpcPayload::Open { path } => {
            if open.contains_key(&path) {
                return IpcResult::Err("already open".into());
            }
            let cpath = match CString::new(path.as_bytes()) {
                Ok(c) => c,
                Err(_) => return IpcResult::Err("invalid path".into()),
            };
            if let Err(e) = api.refresh_devices() {
                return IpcResult::Err(format!("refresh: {e}"));
            }
            // Running as root, this helper must not become a generic HID
            // read/write oracle if the unprivileged main process is
            // compromised: only open paths whose VID:PID belongs to a
            // supported DAC.
            let expected = api.device_list().find_map(|info| {
                (info.path() == cpath.as_c_str()).then(|| {
                    glacier_core::device::get_supported_device_with_name(
                        info.vendor_id(),
                        info.product_id(),
                        info.product_string(),
                    )
                    .map(|_| (info.vendor_id(), info.product_id()))
                })
            });
            let Some(Some((vendor_id, product_id))) = expected else {
                return IpcResult::Err("refused: device is not a supported DAC".into());
            };
            match api.open_path(&cpath) {
                Ok(dev) => {
                    // hidraw nodes can be reassigned between the enumeration
                    // above and this open; require the exact VID:PID we saw,
                    // not just any supported DAC (two DACs, unplug/replug).
                    let opened_ok = dev.get_device_info().is_ok_and(|info| {
                        info.vendor_id() == vendor_id && info.product_id() == product_id
                    });
                    if !opened_ok {
                        return IpcResult::Err("refused: device changed while opening".into());
                    }
                    open.insert(path, dev);
                    IpcResult::Ok(None)
                }
                Err(e) => IpcResult::Err(format!("open: {e}")),
            }
        }
        IpcPayload::Close { path } => {
            open.remove(&path);
            IpcResult::Ok(None)
        }
        IpcPayload::Write { path, data } => {
            if data.len() > MAX_HID_WRITE_BYTES {
                return IpcResult::Err("write exceeds maximum HID report size".into());
            }
            match open.get(&path) {
                Some(dev) => match dev
                    .write(&data)
                    .map_err(|error| format!("write: {error}"))
                    .and_then(|written| ensure_complete_write(data.len(), written))
                {
                    Ok(()) => IpcResult::Ok(None),
                    Err(error) => IpcResult::Err(error),
                },
                None => IpcResult::Err("device not open".into()),
            }
        }
        IpcPayload::Read { path, timeout } => {
            if !(0..=MAX_HID_READ_TIMEOUT_MS).contains(&timeout) {
                return IpcResult::Err("read timeout is outside the allowed range".into());
            }
            match open.get(&path) {
                Some(dev) => {
                    // Sized from the shared constant so this transport cannot
                    // drift from the CLI's or the plugin's.
                    let mut buf = vec![0u8; HID_READ_BUFFER_BYTES];
                    match dev.read_timeout(&mut buf, timeout) {
                        Ok(0) => IpcResult::Ok(Some(serde_json::Value::Array(vec![]))),
                        Ok(n) => {
                            buf.truncate(n);
                            // Report a serialization failure as one. Returning
                            // None here would reach ElevatedTransport::read as
                            // Ok(vec![]), which the session reads as "no report
                            // arrived in time" — a silent false timeout instead
                            // of the real fault.
                            let value = match serde_json::to_value(&buf) {
                                Ok(value) => value,
                                Err(e) => return IpcResult::Err(format!("read serialize: {e}")),
                            };
                            IpcResult::Ok(Some(value))
                        }
                        Err(e) => IpcResult::Err(format!("read: {e}")),
                    }
                }
                None => IpcResult::Err("device not open".into()),
            }
        }
        #[cfg(target_os = "linux")]
        IpcPayload::DawnProInputReport { path } => match open.get(&path) {
            Some(device) => match read_dawn_pro_input_report(device) {
                Ok(bytes) => match serde_json::to_value(bytes) {
                    Ok(value) => IpcResult::Ok(Some(value)),
                    Err(error) => IpcResult::Err(format!("Dawn Pro report serialize: {error}")),
                },
                Err(error) => IpcResult::Err(error),
            },
            None => IpcResult::Err("device not open".into()),
        },
        IpcPayload::Shutdown => IpcResult::Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn elevated_opt_in_requires_explicit_value() {
        assert!(!parse_enabled(None));
        assert!(!parse_enabled(Some("")));
        assert!(!parse_enabled(Some("0")));
        assert!(!parse_enabled(Some("yes")));
        assert!(parse_enabled(Some("1")));
        assert!(parse_enabled(Some("true")));
    }

    #[test]
    fn bounded_line_reads_until_newline_and_rejects_oversized() {
        let mut reader = BufReader::new(Cursor::new(b"hello\nrest"));
        let line = read_bounded_line(&mut reader, 64)
            .expect("line")
            .expect("some line");
        assert_eq!(line, b"hello\n");
        let mut reader = BufReader::new(Cursor::new(vec![b'x'; 128]));
        let error = read_bounded_line(&mut reader, 64).expect_err("oversized rejected");
        assert!(error.contains("maximum"), "{error}");
    }

    #[test]
    fn short_write_is_an_error() {
        assert!(ensure_complete_write(4, 4).is_ok());
        assert!(ensure_complete_write(4, 9).is_ok());
        assert!(ensure_complete_write(4, 3).is_err());
    }

    #[test]
    fn ipc_open_message_shape_matches_tauri_protocol() {
        let msg = IpcMessage {
            id: 7,
            payload: IpcPayload::Open {
                path: "/dev/hidraw9".to_string(),
            },
        };
        let json = serde_json::to_string(&msg).expect("serialize");
        assert!(json.contains(r#""id":7"#), "{json}");
        assert!(json.contains(r#""cmd":"Open""#), "{json}");
        assert!(json.contains(r#""path":"/dev/hidraw9""#), "{json}");
    }
}
