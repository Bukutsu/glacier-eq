// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! The app's state, split by subject. Each model is a GPUI entity that owns
//! its data and its background work. Views read models, call their methods and
//! redraw when they change; models never know which views exist.

mod curves;
mod dac;
mod editor;
mod online;
mod profiles;
mod settings;
mod updates;

pub use curves::{CurveKind, Curves, ImportError};
pub use dac::{Connected, Dac, Link, PULLED_NAME};
pub use editor::Editor;
pub use online::Online;
pub use profiles::{Profiles, SaveError};
pub use settings::Settings;
pub use updates::{State as UpdateState, Updates};

use gpui_kit::*;

use crate::settings::AppSettings;
use glacier_app::editor::Document;

/// Handles to every model, for views to keep.
#[derive(Clone)]
pub struct Models {
    pub settings: Entity<Settings>,
    pub editor: Entity<Editor>,
    pub profiles: Entity<Profiles>,
    pub curves: Entity<Curves>,
    pub online: Entity<Online>,
    pub dac: Entity<Dac>,
    pub updates: Entity<Updates>,
}

impl Models {
    pub fn new(settings: AppSettings, cx: &mut App) -> Self {
        let settings = cx.new(|_| Settings::new(settings));
        let editor = cx.new(|cx| Editor::new(settings.clone(), cx));
        let profiles = cx.new(|_| Profiles::load());
        let dac = cx.new(|cx| Dac::new(settings.clone(), editor.clone(), profiles.clone(), cx));
        Self {
            settings,
            editor,
            profiles,
            curves: cx.new(|_| Curves::load()),
            online: cx.new(|_| Online::new()),
            dac,
            updates: cx.new(|_| Updates::new()),
        }
    }
}

impl Models {
    pub fn settings<'a>(&self, cx: &'a App) -> &'a Settings {
        self.settings.read(cx)
    }

    pub fn dac<'a>(&self, cx: &'a App) -> &'a Dac {
        self.dac.read(cx)
    }

    pub fn doc<'a>(&self, cx: &'a App) -> &'a Document {
        self.editor.read(cx).document()
    }
}
