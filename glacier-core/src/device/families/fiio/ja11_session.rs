// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! JA11 controls use the same async session on native HID and WebHID.
//! Source-reviewed, not hardware-verified. No PEQ save or speculative recovery.

use super::ja11::{self, Ja11Control};
use crate::device::profile::Controls;
use crate::device::session::{DeviceIo, DeviceSession};
use crate::error::DeviceError;

impl<I: DeviceIo> DeviceSession<'_, I> {
    fn require_ja11(&self) -> Result<(), DeviceError> {
        self.require_open_transaction()?;
        if self.profile.controls == Some(Controls::Ja11) {
            Ok(())
        } else {
            Err("These controls require a JA11".into())
        }
    }

    pub async fn ja11_control(&mut self, control: Ja11Control) -> Result<u8, DeviceError> {
        self.require_ja11()?;
        let request = ja11::request(control);
        // Also settles a freshly opened interface and spaces adjacent operations.
        self.io.sleep_ms(500).await;
        self.drain().await;
        // Single-shot: late uncorrelated replies must not satisfy a retry.
        self.io.write(&request.framed()).await?;
        self.io.sleep_ms(200).await;
        let data = self
            .read_matching("JA11 control", 20, |data| {
                ja11::parse(control, data).is_ok()
            })
            .await?;
        Ok(ja11::parse(control, &data)?)
    }

    /// None means the single write was sent, but readback did not verify it.
    pub async fn set_ja11_control(
        &mut self,
        control: Ja11Control,
        value: u8,
    ) -> Result<Option<u8>, DeviceError> {
        self.require_ja11()?;
        let packet = ja11::write(control, value)?;
        // Never mutate on a missing/malformed pre-read, or substitute a default.
        let current = self.ja11_control(control).await?;
        if current == value {
            return Ok(Some(current));
        }
        // Mic/UAC may change USB interfaces, but are not PEQ Save. Do not mark
        // this transaction as restarted without observing a disconnect, and
        // never retry the mutation or synthesize a save/restart command.
        self.io.write(&packet.framed()).await?;
        // Cyfine writeAndVerify uses a 200 ms command interval. Keep the shared
        // read's existing 500 ms settle as well, then one request with bounded
        // 20 x 60 ms receives on the same live transport. No read-request retry.
        self.io.sleep_ms(200).await;
        match self.ja11_control(control).await {
            Ok(actual) if actual == value => Ok(Some(actual)),
            result if control == Ja11Control::Volume => Err(match result {
                Ok(actual) => {
                    format!("JA11 volume verification failed: expected {value}, read {actual}")
                        .into()
                }
                Err(error) => error,
            }),
            Err(error) if error.is_disconnected() => Err(error),
            _ => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::{DeviceProfile, SUPPORTED_DEVICES};
    use std::collections::VecDeque;

    /// Records every written frame and replays scripted read replies, so a
    /// test can assert the exact byte sequence a session puts on the wire.
    #[derive(Default)]
    struct RecordingIo {
        writes: Vec<Vec<u8>>,
        sleeps: Vec<u64>,
        replies: VecDeque<Vec<u8>>,
    }

    impl DeviceIo for RecordingIo {
        async fn write(&mut self, data: &[u8]) -> Result<(), DeviceError> {
            self.writes.push(data.to_vec());
            Ok(())
        }

        async fn read(&mut self, _timeout_ms: i32) -> Result<Vec<u8>, DeviceError> {
            Ok(self.replies.pop_front().unwrap_or_default())
        }

        async fn sleep_ms(&mut self, ms: u64) {
            self.sleeps.push(ms);
        }
    }

    fn ja11_profile() -> &'static DeviceProfile {
        SUPPORTED_DEVICES
            .iter()
            .find(|profile| profile.controls == Some(Controls::Ja11))
            .expect("catalog has a JA11 profile")
    }

    fn volume_reply(value: u8) -> Vec<u8> {
        vec![0xbb, 0x0b, 0, 0, 0x02, 1, value, 0, 0xee]
    }

    fn request_frame() -> Vec<u8> {
        vec![2, 0xbb, 0x0b, 0, 0, 0x02, 0, 0, 0xee]
    }

    #[test]
    fn ja11_read_writes_the_exact_request_frame() {
        let mut io = RecordingIo::default();
        // First reply is consumed by the initial drain as "nothing pending".
        io.replies.push_back(Vec::new());
        io.replies.push_back(volume_reply(42));
        let mut session = DeviceSession::from_io(io, ja11_profile(), None, 0);

        let value =
            crate::device::block_on(session.ja11_control(Ja11Control::Volume)).expect("read");

        assert_eq!(value, 42);
        assert_eq!(session.io.writes, vec![request_frame()]);
        assert_eq!(session.io.sleeps, vec![500, 200]);
    }

    #[test]
    fn ja11_set_with_current_value_sends_no_write_packet() {
        let mut io = RecordingIo::default();
        io.replies.push_back(Vec::new());
        io.replies.push_back(volume_reply(10));
        let mut session = DeviceSession::from_io(io, ja11_profile(), None, 0);

        let result = crate::device::block_on(session.set_ja11_control(Ja11Control::Volume, 10))
            .expect("set");

        assert_eq!(result, Some(10));
        assert_eq!(session.io.writes, vec![request_frame()]);
    }

    #[test]
    fn ja11_set_writes_then_reads_back() {
        let mut io = RecordingIo::default();
        io.replies.push_back(Vec::new());
        io.replies.push_back(volume_reply(42));
        io.replies.push_back(Vec::new());
        io.replies.push_back(volume_reply(10));
        let mut session = DeviceSession::from_io(io, ja11_profile(), None, 0);

        let result = crate::device::block_on(session.set_ja11_control(Ja11Control::Volume, 10))
            .expect("set");

        assert_eq!(result, Some(10));
        assert_eq!(
            session.io.writes,
            vec![
                request_frame(),
                vec![2, 0xaa, 0x0a, 0, 0, 0x02, 1, 10, 0, 0xee],
                request_frame(),
            ]
        );
    }

    #[test]
    fn ja11_control_on_wrong_profile_writes_nothing() {
        let profile = SUPPORTED_DEVICES
            .iter()
            .find(|profile| profile.controls != Some(Controls::Ja11))
            .expect("catalog has a non-JA11 profile");
        let mut session = DeviceSession::from_io(RecordingIo::default(), profile, None, 0);

        let error = crate::device::block_on(session.ja11_control(Ja11Control::Volume))
            .expect_err("non-JA11 profile must refuse JA11 controls");

        assert!(error.to_string().contains("require a JA11"), "{error}");
        assert!(session.io.writes.is_empty());
    }
}
