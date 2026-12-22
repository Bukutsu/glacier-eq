// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! The downloadable measurement database.

use std::rc::Rc;

use glacier_platform::clock::Duration;
use gpui_kit::*;

use crate::diagnostics::{Level, record};
use crate::i18n::tr;
use crate::online_db::{self, DownloadProgress, OnlineDatabase};
use crate::ui::Notice;

pub enum Online {
    /// No usable database. A download can replace an unreadable cache.
    Missing,
    /// Cached on disk but not read yet.
    Cached,
    Reading {
        _task: Task<()>,
    },
    Downloading {
        progress: DownloadProgress,
        _task: Task<()>,
        _redraw: Task<()>,
    },
    Ready(Rc<OnlineDatabase>),
}

impl EventEmitter<Notice> for Online {}

impl Online {
    pub fn new() -> Self {
        if online_db::is_downloaded() {
            Self::Cached
        } else {
            Self::Missing
        }
    }

    pub fn database(&self) -> Option<&Rc<OnlineDatabase>> {
        match self {
            Self::Ready(database) => Some(database),
            _ => None,
        }
    }

    /// Reads the cache if there is one and it is not in memory yet.
    pub fn open(&mut self, cx: &mut Context<Self>) {
        if !matches!(self, Self::Cached) {
            return;
        }
        let read = cx.background_spawn(async { online_db::load_cached() });
        *self = Self::Reading {
            _task: cx.spawn(async move |this, cx| {
                let result = read.await;
                let _ = this.update(cx, |this, cx| {
                    *this = match result {
                        Ok(Some(database)) => Self::Ready(Rc::new(database)),
                        Ok(None) => Self::Missing,
                        Err(error) => {
                            record(
                                Level::Warn,
                                "storage",
                                format!("Could not read online database cache: {error}"),
                            );
                            cx.emit(Notice::error(tr(
                                "library:onlineDatabase.failedToLoadOnlineSearchManifest",
                                &[("error", &error)],
                            )));
                            Self::Missing
                        }
                    };
                    cx.notify();
                });
            }),
        };
        cx.notify();
    }

    pub fn download(&mut self, cx: &mut Context<Self>) {
        if !matches!(self, Self::Missing) {
            return;
        }
        let progress = DownloadProgress::new();
        let download = {
            let progress = progress.clone();
            let work = async move { online_db::download_database(&progress).await };
            // Browser requests live on the main thread.
            #[cfg(target_family = "wasm")]
            let work = cx.foreground_executor().spawn(work);
            #[cfg(not(target_family = "wasm"))]
            let work = cx.background_spawn(work);
            work
        };
        let task = cx.spawn(async move |this, cx| {
            let result = download.await;
            let _ = this.update(cx, |this, cx| {
                this.finish_download(result, cx);
                cx.notify();
            });
        });
        let observed = progress.clone();
        let redraw = cx.spawn(async move |this, cx| {
            let mut previous = None;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(120))
                    .await;
                let current = observed.percent();
                if current == previous {
                    continue;
                }
                previous = current;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    return;
                }
            }
        });
        *self = Self::Downloading {
            progress,
            _task: task,
            _redraw: redraw,
        };
        cx.notify();
    }

    fn finish_download(&mut self, result: Result<OnlineDatabase, String>, cx: &mut Context<Self>) {
        match result {
            Ok(database) => {
                let count = database.curve_count().to_string();
                record(
                    Level::Info,
                    "traces",
                    format!(
                        "Downloaded online measurement database: {count} curves, {} skipped",
                        database.skipped
                    ),
                );
                cx.emit(Notice::success(tr(
                    "library:addTraceModal.downloaded",
                    &[("count", &count)],
                )));
                *self = Self::Ready(Rc::new(database));
            }
            Err(error) => {
                record(
                    Level::Error,
                    "traces",
                    format!("Online database download failed: {error}"),
                );
                cx.emit(Notice::error(tr(
                    "library:addTraceModal.couldNotDownloadDatabase",
                    &[("error", &error), ("err", &error)],
                )));
                *self = Self::Missing;
            }
        }
    }

    /// Deletes the cache. Dropping a running download or read cancels it.
    pub fn clear(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        online_db::clear_cache()?;
        *self = Self::Missing;
        cx.notify();
        Ok(())
    }
}
