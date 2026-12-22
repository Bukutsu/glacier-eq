// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! User preferences, saved on every change.

use glacier_platform::clock::Duration;
use gpui_kit::*;

use crate::i18n::{t, tr};
use crate::settings::{self, AppSettings};
use crate::ui::{Notice, NoticeKind};

pub struct Settings {
    saved: AppSettings,
    /// These last until the app closes.
    pub show_graph: bool,
    pub debug_auto_discard: bool,
}

impl EventEmitter<Notice> for Settings {}

impl Settings {
    pub fn new(saved: AppSettings) -> Self {
        Self {
            saved,
            show_graph: true,
            debug_auto_discard: false,
        }
    }

    pub fn get(&self) -> &AppSettings {
        &self.saved
    }

    /// Changes preferences and saves them. Returns whether saving worked; the
    /// change applies to this session either way.
    pub fn change(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut AppSettings)) -> bool {
        edit(&mut self.saved);
        cx.notify();
        match settings::save(&self.saved) {
            Ok(()) => true,
            Err(error) => {
                let message = tr("settings:persistence.saveFailed", &[("error", &error)]);
                cx.emit(Notice::error(message));
                false
            }
        }
    }

    /// After the third successful save to a real DAC, asks once for a star.
    /// The count is stored first: if that fails, asking again could not be
    /// ruled out, so it does not ask at all.
    pub fn count_save_to_dac(&mut self, cx: &mut Context<Self>) {
        const KEY: &str = "glacier-star-prompt";
        const ASK_AT: u64 = 3;
        let count = |settings: &AppSettings| {
            settings
                .extra
                .get(KEY)
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0)
        };
        let saves = count(&self.saved) + 1;
        if saves > ASK_AT {
            return;
        }
        let saved = self.change(cx, |settings| {
            settings.extra.insert(KEY.to_string(), saves.into());
        });
        if !saved || saves < ASK_AT {
            return;
        }
        cx.spawn(async move |this, cx| {
            // Let the "saved" notice be read first.
            cx.background_executor()
                .timer(Duration::from_millis(4_500))
                .await;
            let _ = this.update(cx, |_, cx| {
                cx.emit(Notice {
                    link: Some((
                        t("shell:starPrompt.action"),
                        "https://github.com/Bukutsu/glacier-eq".to_string(),
                    )),
                    ..Notice::new(NoticeKind::Info, t("shell:starPrompt.message"))
                });
            });
        })
        .detach();
    }
}
