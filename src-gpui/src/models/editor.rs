// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! The EQ on screen: the document, its computed curves, and the draft that
//! survives a crash.

use glacier_app::draft::{DraftRecovery, EditorDraft};
use glacier_app::editor::{Document, Target};
use glacier_core::PEQData;
use glacier_core::eq::graph::{compute_band_responses, compute_response_curve};
use glacier_core::profiles::{DEFAULT_PROFILE_NAME, profile_identity_key};
use glacier_platform::clock::Duration;
use gpui_kit::*;

use super::Settings;
use crate::diagnostics::{Level, record};
use crate::draft;
use crate::graph::CurvePoint;
use crate::i18n::{t, tr};
use crate::ui::Notice;

/// Writing the draft on every slider tick would be wasteful.
const DRAFT_DELAY: Duration = Duration::from_millis(400);

pub struct Editor {
    document: Document,
    settings: Entity<Settings>,
    curve: Vec<CurvePoint>,
    band_curves: Vec<Option<Vec<CurvePoint>>>,
    curve_error: bool,
    /// Drawn instead of the document while the DAC plays something else for
    /// comparison. Editing is locked meanwhile.
    preview: Option<PEQData>,
    recovery: DraftRecovery,
    written_draft: String,
    write_draft: Option<Task<()>>,
    draft_failed: bool,
    _settings: Subscription,
    _quit: Subscription,
}

impl EventEmitter<Notice> for Editor {}

impl Editor {
    pub fn new(settings: Entity<Settings>, cx: &mut Context<Self>) -> Self {
        let (recovery, written_draft) = draft::load();
        let mut document = Document::default();
        document.auto_preamp = !settings.read(cx).get().show_preamp.unwrap_or(false);
        let mut editor = Self {
            document,
            curve: Vec::new(),
            band_curves: Vec::new(),
            curve_error: false,
            preview: None,
            recovery,
            written_draft,
            write_draft: None,
            draft_failed: false,
            _settings: cx.observe(&settings, |this, _, cx| {
                this.compute_curves(cx);
                cx.notify();
            }),
            _quit: cx.on_app_quit(|this, _| {
                this.save_draft();
                async {}
            }),
            settings,
        };
        editor.compute_curves(cx);
        editor
    }

    pub fn document(&self) -> &Document {
        &self.document
    }

    pub fn curve(&self) -> &[CurvePoint] {
        &self.curve
    }

    pub fn band_curves(&self) -> &[Option<Vec<CurvePoint>>] {
        &self.band_curves
    }

    pub fn curve_failed(&self) -> bool {
        self.curve_error
    }

    /// Whether changes are refused: an old draft waits for a decision, or the
    /// DAC is playing something else for comparison.
    pub fn is_locked(&self) -> bool {
        self.has_pending_draft() || self.preview.is_some()
    }

    pub fn has_pending_draft(&self) -> bool {
        self.recovery.is_pending()
    }

    pub fn recovery(&self) -> &DraftRecovery {
        &self.recovery
    }

    /// Runs one edit and, if it reports a change, updates everything that
    /// depends on the EQ.
    pub fn edit(
        &mut self,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut Document) -> bool,
    ) -> bool {
        let changed = !self.is_locked() && edit(&mut self.document);
        if changed {
            self.changed(cx);
        }
        changed
    }

    /// Remembers an undo step for the gesture that starts now.
    pub fn checkpoint(&mut self) {
        if !self.is_locked() {
            self.document.checkpoint();
        }
    }

    pub fn load(&mut self, name: &str, peq: &PEQData, cx: &mut Context<Self>) {
        self.edit(cx, |document| {
            document.load(name, peq);
            true
        });
    }

    pub fn load_unsaved(&mut self, name: &str, peq: &PEQData, cx: &mut Context<Self>) {
        self.edit(cx, |document| {
            document.load_unsaved(name, peq);
            true
        });
    }

    pub fn mark_saved(&mut self, name: &str, cx: &mut Context<Self>) {
        self.document.mark_saved(name);
        self.changed(cx);
    }

    pub fn rename(&mut self, name: &str, cx: &mut Context<Self>) {
        self.document.rename(name);
        self.changed(cx);
    }

    /// Fits the EQ to another DAC. A pending draft keeps its own shape.
    pub fn retarget(&mut self, target: Target, cx: &mut Context<Self>) {
        self.document.retarget(target);
        self.changed(cx);
    }

    /// Draws another EQ and locks editing, or goes back to normal.
    pub fn set_preview(&mut self, preview: Option<PEQData>, cx: &mut Context<Self>) {
        self.preview = preview;
        self.compute_curves(cx);
        cx.notify();
    }

    pub fn set_auto_preamp(&mut self, auto: bool, cx: &mut Context<Self>) {
        self.document.set_auto_preamp(auto);
        self.settings.update(cx, |settings, cx| {
            settings.change(cx, |settings| settings.show_preamp = Some(!auto));
        });
        self.changed(cx);
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.compute_curves(cx);
        self.write_draft = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DRAFT_DELAY).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(error) = this.save_draft() {
                    let message = tr("editor:draft.saveFailed", &[("error", &error)]);
                    cx.emit(Notice::error(message));
                }
            });
        }));
        cx.notify();
    }

    fn compute_curves(&mut self, cx: &App) {
        let level = self.settings.read(cx).get().graph_view_mode() == "level";
        let peq = self.preview.as_ref().unwrap_or(self.document.peq());
        let target = self.document.target();
        let rate = target.caps.dsp_sample_rate;
        let curve = compute_response_curve(peq, level, rate, target.model);
        let bands = compute_band_responses(peq, rate, target.model);
        self.curve_error = curve.is_err() || bands.is_err();
        self.band_curves = bands.unwrap_or_else(|_| vec![None; peq.filters.len()]);
        self.curve = curve.unwrap_or_default();
    }

    /// Writes unsaved changes to disk, or clears the draft when there are
    /// none. Returns an error only the first time in a row.
    fn save_draft(&mut self) -> Option<String> {
        if self.has_pending_draft() {
            return None;
        }
        let draft = self.document.is_dirty().then(|| EditorDraft {
            version: 1,
            name: self.document.name().to_string(),
            peq: self.document.peq().clone(),
        });
        let value = serde_json::to_string(&draft).expect("a draft is plain data");
        if value == self.written_draft {
            return None;
        }
        match draft::write_value(&value) {
            Ok(()) => {
                self.written_draft = value;
                self.draft_failed = false;
                None
            }
            Err(error) => {
                let first = !std::mem::replace(&mut self.draft_failed, true);
                first.then(|| {
                    record(Level::Error, "draft", error.clone());
                    error
                })
            }
        }
    }

    pub fn restore_draft(&mut self, cx: &mut Context<Self>) {
        let DraftRecovery::Pending(draft) =
            std::mem::replace(&mut self.recovery, DraftRecovery::None)
        else {
            return;
        };
        let unnamed = draft.name.is_empty()
            || profile_identity_key(&draft.name) == profile_identity_key(DEFAULT_PROFILE_NAME);
        let name = if unnamed {
            t("editor:draft.recovered").to_string()
        } else {
            draft.name
        };
        self.load_unsaved(&name, &draft.peq, cx);
        cx.emit(Notice::success(t("editor:draft.restoredNotice")));
    }

    pub fn discard_draft(&mut self, cx: &mut Context<Self>) {
        self.recovery = DraftRecovery::None;
        self.changed(cx);
    }
}
