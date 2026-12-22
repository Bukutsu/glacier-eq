// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Golden transcripts of everything a session puts on the wire, one file per
//! protocol family. A refactor must not change them. After an intended
//! protocol change, regenerate with `UPDATE_WIRE=1 cargo test --test wire`
//! and review the diff like code.

use std::cell::RefCell;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::rc::Rc;

use glacier_core::device::emulator::{demo_eq, Emulator};
use glacier_core::device::session::DeviceCommand;
use glacier_core::device::{block_on, DeviceIo, DeviceProfile, DeviceSession, SUPPORTED_DEVICES};
use glacier_core::PEQData;

struct Recorder {
    dac: Emulator,
    log: Rc<RefCell<String>>,
}

impl DeviceIo for Recorder {
    async fn write(&mut self, data: &[u8]) -> Result<(), String> {
        // Trailing zeros are frame padding; keep the length instead.
        let used = data
            .iter()
            .rposition(|byte| *byte != 0)
            .map_or(0, |i| i + 1);
        let mut log = self.log.borrow_mut();
        let _ = write!(log, "  {:>2} ", data.len());
        for byte in &data[..used] {
            let _ = write!(log, "{byte:02x}");
        }
        log.push('\n');
        DeviceIo::write(&mut self.dac, data).await
    }

    async fn read(&mut self, timeout_ms: i32) -> Result<Vec<u8>, String> {
        self.dac.read(timeout_ms).await
    }

    fn reads_include_report_id(&self) -> bool {
        true
    }

    async fn sleep_ms(&mut self, ms: u64) {
        if ms > 0 {
            let _ = writeln!(self.log.borrow_mut(), "  sleep {ms}");
        }
    }
}

fn profile(name: &str) -> &'static DeviceProfile {
    SUPPORTED_DEVICES
        .iter()
        .find(|profile| profile.name == name)
        .unwrap_or_else(|| panic!("{name} is not in the catalog"))
}

fn eq(profile: &DeviceProfile) -> PEQData {
    let mut eq = demo_eq(profile.caps.num_bands);
    eq.global_gain = -3.0;
    for (index, filter) in eq.filters.iter_mut().enumerate() {
        filter.gain = index as f64 * 0.5 - 1.5;
        filter.q = 0.8 + index as f64 * 0.1;
        filter.enabled = index != 2;
    }
    eq
}

fn transcript(name: &str) -> String {
    let profile = profile(name);
    let bank = profile.protocol.user_eq_slots().last().copied();
    let mut commands: Vec<(&str, DeviceCommand)> = vec![("firmware", DeviceCommand::Firmware)];
    if profile.protocol.has_hardware_eq() {
        let push = |skip_verification| DeviceCommand::Push {
            peq: eq(profile),
            skip_verification,
            melody_slot: None,
            fiio_slot: bank,
        };
        commands.extend([
            ("pull", DeviceCommand::Pull),
            ("push", push(false)),
            ("push unverified", push(true)),
        ]);
        if profile.caps.supports_ram_apply {
            commands.push((
                "live apply",
                DeviceCommand::LiveApply {
                    peq: eq(profile),
                    melody_slot: bank.filter(|slot| *slot >= 160),
                },
            ));
        }
        if profile.controls != Some(glacier_core::device::Controls::Melody) {
            commands.push(("apply", DeviceCommand::Apply { peq: eq(profile) }));
            if let Some(slot) = bank {
                commands.push(("select bank", DeviceCommand::UserEqBank { slot }));
            }
        }
    }
    commands.push(("utility status", DeviceCommand::UtilityStatus));
    commands.push(("balance", DeviceCommand::Balance { balance: -3 }));
    commands.push(("reset controls", DeviceCommand::ResetControls));
    commands.push(("factory reset", DeviceCommand::FactoryReset));

    let mut output = String::new();
    for (label, command) in commands {
        let log = Rc::new(RefCell::new(String::new()));
        let io = Recorder {
            dac: Emulator::new(profile, &demo_eq(profile.caps.num_bands)).expect("emulator"),
            log: log.clone(),
        };
        let mut session = DeviceSession::from_io(io, profile, None, 0);
        let outcome = match block_on(session.execute(command)) {
            Ok(outcome) => serde_json::to_string(&outcome).expect("outcome serializes"),
            Err(error) => format!("error: {error}"),
        };
        let _ = writeln!(output, "{label}\n{}  = {outcome}\n", log.borrow());
    }
    output
}

fn check(name: &str) {
    let actual = transcript(name);
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/wire")
        .join(format!("{}.txt", name.to_lowercase().replace(' ', "-")));
    if std::env::var_os("UPDATE_WIRE").is_some() {
        std::fs::write(&file, actual).expect("write transcript");
        return;
    }
    let expected = std::fs::read_to_string(&file).expect("read transcript");
    let mut section = "";
    for (line, (expected, actual)) in expected.lines().zip(actual.lines()).enumerate() {
        if !expected.starts_with(' ') && !expected.is_empty() {
            section = expected;
        }
        assert_eq!(expected, actual, "{name}, {section}, line {}", line + 1);
    }
    assert_eq!(expected.lines().count(), actual.lines().count(), "{name}");
}

macro_rules! wire {
    ($($test:ident: $name:literal),* $(,)?) => {
        $(#[test] fn $test() { check($name); })*
    };
}

wire! {
    walkplay: "EPZ TP35 Pro",
    moondrop: "Moondrop Dawn Pro 2",
    cayin: "Cayin RU3",
    ja11: "FiiO JA11",
    ka_series: "FiiO KA15",
    ka17: "FiiO KA17",
    melody: "SNOWSKY Melody",
    btr13: "FIIO BTR13",
    btr15: "FIIO BTR15",
    k13: "FIIO K13",
}

/// Every registered profile must survive a write and read it back.
#[test]
fn every_profile_round_trips_through_the_emulator() {
    for profile in SUPPORTED_DEVICES {
        let bank = profile.protocol.user_eq_slots().first().copied();
        let dac = Emulator::new(profile, &demo_eq(profile.caps.num_bands)).expect(profile.name);
        if !profile.protocol.has_hardware_eq() {
            continue;
        }
        let mut session = DeviceSession::from_io(dac, profile, None, 0);
        let pushed = block_on(session.execute(DeviceCommand::Push {
            peq: eq(profile),
            skip_verification: false,
            melody_slot: None,
            fiio_slot: bank,
        }));
        if let Err(error) = pushed {
            panic!("{}: {error}", profile.name);
        }
    }
}
