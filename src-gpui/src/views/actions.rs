// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! What the user can do from more than one place: toolbar, shortcuts and tabs.

use std::path::PathBuf;

use glacier_core::autoeq::peq_to_autoeq;
use glacier_core::eq::graph::{default_peq, format_db};
use glacier_core::profiles::DEFAULT_PROFILE_NAME;
use gpui_kit::*;

use super::banks::BankChooser;
use crate::diagnostics::{Level, record};
use crate::i18n::{t, tr};
use crate::models::{Models, SaveError};
use crate::ui::{Confirm, Notice};

actions!(
    glacier,
    [Undo, Redo, SaveProfile, ResetEq, ReadFromDac, WriteToDac]
);

pub fn bind_keys(cx: &mut App) {
    // The keymap parser spells the platform shortcut modifier out.
    #[cfg(target_os = "macos")]
    const PRIMARY: &str = "cmd";
    #[cfg(not(target_os = "macos"))]
    const PRIMARY: &str = "ctrl";
    let shell = Some("Shell");
    cx.bind_keys([
        KeyBinding::new(
            Box::leak(format!("{PRIMARY}-z").into_boxed_str()),
            Undo,
            shell,
        ),
        KeyBinding::new(
            Box::leak(format!("{PRIMARY}-shift-z").into_boxed_str()),
            Redo,
            shell,
        ),
        KeyBinding::new(
            Box::leak(format!("{PRIMARY}-y").into_boxed_str()),
            Redo,
            shell,
        ),
        KeyBinding::new(
            Box::leak(format!("{PRIMARY}-s").into_boxed_str()),
            SaveProfile,
            shell,
        ),
        KeyBinding::new(
            Box::leak(format!("{PRIMARY}-shift-r").into_boxed_str()),
            ResetEq,
            shell,
        ),
        KeyBinding::new(
            Box::leak(format!("{PRIMARY}-r").into_boxed_str()),
            ReadFromDac,
            shell,
        ),
        KeyBinding::new(
            Box::leak(format!("{PRIMARY}-enter").into_boxed_str()),
            WriteToDac,
            shell,
        ),
    ]);
}

pub fn undo(models: &Models, cx: &mut App) {
    if !models.dac(cx).is_busy() {
        models
            .editor
            .update(cx, |editor, cx| editor.edit(cx, |doc| doc.undo()));
    }
}

pub fn redo(models: &Models, cx: &mut App) {
    if !models.dac(cx).is_busy() {
        models
            .editor
            .update(cx, |editor, cx| editor.edit(cx, |doc| doc.redo()));
    }
}

/// Runs `then` right away if the editor has nothing to lose, or after the
/// user agrees to lose it.
pub fn replacing_edits(
    question: Confirm,
    models: &Models,
    window: &mut Window,
    cx: &mut App,
    then: impl Fn(&Models, &mut Window, &mut App) + 'static,
) {
    if !models.doc(cx).is_dirty() {
        return then(models, window, cx);
    }
    let models = models.clone();
    question.ask(window, cx, move |_, window, cx| then(&models, window, cx));
}

pub fn discard_for_profile() -> Confirm {
    Confirm {
        title: t("library:loadProfile.discardChanges"),
        message: t("library:loadProfile.discardMessage"),
        action: t("library:loadProfile.discardAndLoad"),
        danger: false,
    }
}

pub fn discard_for_dac() -> Confirm {
    Confirm {
        title: t("device:pullEq.discardChanges"),
        message: t("device:pullEq.discardConfirmation"),
        action: t("device:pullEq.discardAndRead"),
        danger: false,
    }
}

/// Asks, then acts on the DAC the question was about. If it was unplugged or
/// swapped while the dialog was open, nothing happens to the new one.
pub fn ask_about_dac(
    question: Confirm,
    models: &Models,
    window: &mut Window,
    cx: &mut App,
    then: impl Fn(&Models, &mut Window, &mut App) + 'static,
) {
    let session = models.dac(cx).session_id();
    let models = models.clone();
    question.ask(window, cx, move |_, window, cx| {
        if models.dac(cx).is_session(session) {
            then(&models, window, cx);
        } else {
            Notice::error(t("device:useDeviceSession.deviceDisconnected")).show(window, cx);
        }
    });
}

pub fn read_from_dac(models: &Models, window: &mut Window, cx: &mut App) {
    if !models.dac(cx).can_use_eq(cx) {
        return;
    }
    let pull = |models: &Models, _: &mut Window, cx: &mut App| {
        models.dac.update(cx, |dac, cx| dac.pull(cx));
    };
    if models.doc(cx).is_dirty() {
        ask_about_dac(discard_for_dac(), models, window, cx, pull);
    } else {
        pull(models, window, cx);
    }
}

/// `3 bands` and `-4.0 dB`, for confirmations.
pub fn eq_summary(models: &Models, cx: &App) -> (String, String) {
    let eq = models.doc(cx).peq();
    let bands = eq.filters.iter().filter(|filter| filter.enabled).count();
    (bands.to_string(), format_db(eq.global_gain))
}

pub fn write_to_dac(models: &Models, window: &mut Window, cx: &mut App) {
    let dac = models.dac(cx);
    let Some(connected) = dac.connected().filter(|_| dac.can_use_eq(cx)) else {
        return;
    };
    match connected.bank {
        Some(bank) => write_to_bank(bank, models, window, cx),
        None if !connected.banks().is_empty() => BankChooser::open(models, window, cx),
        None => {
            let (count, preamp) = eq_summary(models, cx);
            let question = Confirm {
                title: t("device:pushEq.writeTitle"),
                message: tr(
                    "device:pushEq.confirmWrite",
                    &[("count", &count), ("preamp", &preamp)],
                ),
                action: t("device:pushEq.writeAction"),
                danger: true,
            };
            ask_about_dac(question, models, window, cx, |models, _, cx| {
                models.dac.update(cx, |dac, cx| dac.push(None, cx));
            });
        }
    }
}

pub fn write_to_bank(bank: u8, models: &Models, window: &mut Window, cx: &mut App) {
    let dac = models.dac(cx);
    let Some(connected) = dac.connected().filter(|_| dac.can_use_eq(cx)) else {
        return;
    };
    let number = connected.bank_number(bank).to_string();
    let (count, preamp) = eq_summary(models, cx);
    let number = [("bank", number.as_str())];
    let question = Confirm {
        title: tr("device:pushEq.writeMelodyBankTitle", &number),
        message: tr(
            "device:pushEq.confirmWriteToMelodyBank",
            &[number[0], ("count", &count), ("preamp", &preamp)],
        ),
        action: tr("device:pushEq.writeMelodyBankAction", &number),
        danger: true,
    };
    ask_about_dac(question, models, window, cx, move |models, _, cx| {
        models.dac.update(cx, |dac, cx| dac.push(Some(bank), cx));
    });
}

pub fn reset_editor(models: &Models, window: &mut Window, cx: &mut App) {
    if models.editor.read(cx).is_locked() {
        return;
    }
    let models = models.clone();
    Confirm {
        title: t("editor:reset.title"),
        message: t("editor:reset.description"),
        action: t("editor:reset.confirm"),
        danger: true,
    }
    .ask(window, cx, move |_, _, cx| {
        models.editor.update(cx, |editor, cx| {
            editor.load(DEFAULT_PROFILE_NAME, &default_peq(), cx);
        });
    });
}

/// Stores the editor's EQ and names it. `Taken` is left to the caller, who
/// may ask whether to overwrite.
pub fn save_as(
    name: &str,
    overwrite: bool,
    models: &Models,
    window: &mut Window,
    cx: &mut App,
) -> Result<(), SaveError> {
    let eq = models.doc(cx).peq().clone();
    let saved = models
        .profiles
        .update(cx, |profiles, cx| profiles.save(name, &eq, overwrite, cx));
    match saved {
        Ok(name) => {
            models
                .editor
                .update(cx, |editor, cx| editor.mark_saved(&name, cx));
            Notice::success(t("library:profiles.profileSaved")).show(window, cx);
            Ok(())
        }
        Err(error) => {
            if let SaveError::Failed(error) = &error {
                let args = [("error", error.as_str())];
                Notice::error(tr("library:profiles.failedToSaveProfile", &args)).show(window, cx);
            }
            Err(error)
        }
    }
}

/// Saves changes to the stored profile being edited. Returns whether there is
/// one; otherwise the EQ needs a name first.
pub fn save_changes(models: &Models, window: &mut Window, cx: &mut App) -> bool {
    let name = models.doc(cx).name().to_string();
    if !models.profiles.read(cx).is_stored(&name) {
        return false;
    }
    if models.doc(cx).is_dirty() && !models.editor.read(cx).is_locked() {
        let _ = save_as(&name, true, models, window, cx);
    }
    true
}

fn eq_text(models: &Models, cx: &App) -> String {
    let doc = models.doc(cx);
    peq_to_autoeq(&doc.target().fit(doc.peq()))
}

pub fn copy_eq(models: &Models, window: &mut Window, cx: &mut App) {
    cx.write_to_clipboard(ClipboardItem::new_string(eq_text(models, cx)));
    Notice::success(t("editor:export.copied")).show(window, cx);
}

fn export_name(name: &str) -> String {
    let safe = |c: &char| c.is_alphanumeric() || "_-@+&.() ".contains(*c);
    let name: String = name.chars().filter(safe).collect();
    match name.trim() {
        "" => "eq_profile.txt".to_string(),
        name => format!("{name}.txt"),
    }
}

pub fn export_eq(models: &Models, window: &mut Window, cx: &mut App) {
    let text = eq_text(models, cx);
    let name = export_name(models.doc(cx).name());
    let home = ["HOME", "USERPROFILE"]
        .iter()
        .find_map(std::env::var_os)
        .map_or_else(std::env::temp_dir, PathBuf::from);
    let path = cx.prompt_for_new_path(&home, Some(&name));
    window
        .spawn(cx, async move |cx| {
            let Ok(Ok(Some(path))) = path.await else {
                return;
            };
            let written = glacier_platform::storage::atomic_write(&path, text.as_bytes());
            let notice = match written {
                Ok(()) => Notice::success(t("editor:export.success")),
                Err(error) => {
                    record(Level::Error, "export", error.clone());
                    Notice::error(tr("editor:export.failed", &[("error", &error)]))
                }
            };
            let _ = cx.update(|window, cx| notice.show(window, cx));
        })
        .detach();
}

#[cfg(test)]
mod tests {
    use super::export_name;

    #[test]
    fn exported_files_get_safe_names() {
        assert_eq!(export_name("HD 600 @ Harman"), "HD 600 @ Harman.txt");
        assert_eq!(export_name("../a:b*c"), "..abc.txt");
        assert_eq!(export_name("///"), "eq_profile.txt");
    }
}
