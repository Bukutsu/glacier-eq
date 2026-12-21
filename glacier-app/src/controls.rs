// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Pure control-panel rules shared by simulated and real devices: which
//! keys a family exposes, their ranges, and when a change needs an
//! explicit confirmation before it is applied.

/// JA11 state controls, in read order.
pub const JA11_KEYS: [&str; 3] = ["microphone", "uac", "volume"];

/// Cayin controls that can be read back, in read order. The typed
/// counterpart (Ru3Control variants) lives with the Cayin transport.
pub const CAYIN_READABLE_KEYS: [&str; 10] = [
    "eq_mode",
    "volume",
    "output_mode",
    "gain",
    "balance",
    "filter",
    "brightness",
    "auto_off",
    "theme",
    "uac",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlFamily {
    Ja11,
    Cayin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlConfirm {
    /// A volume jump of more than 10 steps above the current value.
    VolumeJump,
    /// This control always asks before applying (output mode, UAC).
    Always,
}

/// JA11 value ceiling for a control: volume is a 0..60 output level,
/// microphone and UAC are switches.
pub fn ja11_max(key: &str) -> i32 {
    if key == "volume" { 60 } else { 1 }
}

/// Whether applying the target to a control must be confirmed first.
/// A volume increase of more than 10 steps above the current value is
/// confirmed on both families; on Cayin, output-mode and UAC changes
/// are always confirmed because they can renegotiate the USB link.
pub fn confirm_rule(
    family: ControlFamily,
    control: &str,
    current: Option<i32>,
    target: i32,
) -> Option<ControlConfirm> {
    if control == "volume" && current.is_some_and(|value| target > value + 10) {
        return Some(ControlConfirm::VolumeJump);
    }
    match family {
        ControlFamily::Ja11 => None,
        ControlFamily::Cayin if matches!(control, "output_mode" | "uac") => {
            Some(ControlConfirm::Always)
        }
        ControlFamily::Cayin => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_jump_over_ten_steps_needs_confirmation_on_both_families() {
        for family in [ControlFamily::Ja11, ControlFamily::Cayin] {
            assert_eq!(
                confirm_rule(family, "volume", Some(20), 31),
                Some(ControlConfirm::VolumeJump)
            );
            assert_eq!(confirm_rule(family, "volume", Some(20), 30), None);
            assert_eq!(confirm_rule(family, "volume", Some(20), 10), None);
            assert_eq!(confirm_rule(family, "volume", None, 60), None);
        }
    }

    #[test]
    fn cayin_output_mode_and_uac_always_confirm_but_ja11_uac_does_not() {
        for control in ["output_mode", "uac"] {
            assert_eq!(
                confirm_rule(ControlFamily::Cayin, control, Some(0), 1),
                Some(ControlConfirm::Always)
            );
        }
        assert_eq!(confirm_rule(ControlFamily::Ja11, "uac", Some(0), 1), None);
        assert_eq!(confirm_rule(ControlFamily::Cayin, "gain", Some(0), 2), None);
    }

    #[test]
    fn ja11_max_matches_the_control_ranges() {
        assert_eq!(ja11_max("volume"), 60);
        assert_eq!(ja11_max("microphone"), 1);
        assert_eq!(ja11_max("uac"), 1);
    }
}
