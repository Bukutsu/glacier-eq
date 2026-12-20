// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Add-curve modal (AddTraceModal.tsx): offline measurement database plus
//! curve-file import.

use glacier_core::autoeq::parse_curve_text;

use super::*;

pub(super) enum AddMeasurementError {
    Capacity,
    Unsaved(String),
}

const TARGET_KEYWORDS: &[&str] = &[
    "target",
    "harman",
    "ief",
    "diffuse field",
    "diffuse-field",
    "diffuse_field",
    "free field",
    "free-field",
    "free_field",
    "house curve",
    "house-curve",
    "house_curve",
    "housecurve",
    "preference",
    "tilt",
    "df-neutral",
    "df_neutral",
    "jm-1",
    "soundid",
    "reference",
    "bass boost",
    "bass-boost",
    "bass_boost",
    "autoeq target",
    "autoeq-target",
    "autoeq_target",
    "peqdb",
    "endgame",
    "hifiendgame",
    "compensation",
];

const MEASUREMENT_KEYWORDS: &[&str] = &[
    "measurement",
    "meas",
    "raw",
    "sample",
    "coupler",
    "coupled",
    "711",
    "5128",
    "iec",
    "spl",
    "sweep",
];

fn classify_import_is_target(name: &str, content: &str, point_count: usize) -> bool {
    let header: String = content
        .lines()
        .take(30)
        .filter(|line| {
            let trimmed = line.trim_start().to_lowercase();
            trimmed.starts_with("#")
                || trimmed.starts_with("/")
                || trimmed.starts_with("*")
                || trimmed.starts_with(";")
                || trimmed.starts_with("frequency")
                || trimmed.starts_with("freq")
        })
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    if TARGET_KEYWORDS.iter().any(|kw| header.contains(kw)) {
        return true;
    }
    if MEASUREMENT_KEYWORDS.iter().any(|kw| header.contains(kw)) {
        return false;
    }
    let lower_name = name.to_lowercase();
    let is_target_name = TARGET_KEYWORDS.iter().any(|kw| lower_name.contains(kw));
    let is_meas_name = MEASUREMENT_KEYWORDS
        .iter()
        .any(|kw| lower_name.contains(kw));
    if is_target_name && !is_meas_name {
        return true;
    }
    if is_meas_name {
        return false;
    }
    (2..=45).contains(&point_count)
}

impl GlacierApp {
    pub(super) fn close_trace_modal_for_key(&mut self, cx: &mut Context<Self>) {
        self.trace_modal_kind = None;
        self.trace_error = None;
        self.trace_search_seq = self.trace_search_seq.wrapping_add(1);
        cx.notify();
    }

    fn close_trace_modal(&mut self, cx: &mut Context<Self>) {
        self.close_trace_modal_for_key(cx);
    }

    pub(super) fn prepare_trace_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.trace_error = None;
        self.trace_search_seq = self.trace_search_seq.wrapping_add(1);
        self.online.search_applied.clear();
        self.online.selected_owner.clear();
        self.online.results.clear();
        self.online.result_total = 0;
        self.online.result_owners.clear();
        self.online.loaded_ids.clear();
        self.trace_search_input.update(cx, |input, cx| {
            input.set_value("", window, cx);
        });
        if self.online.downloaded {
            if self.online.database.is_some() {
                self.apply_trace_search(cx);
                self.sync_trace_owner_select(window, cx);
                self.online.focus_search = true;
            } else {
                self.load_online_index(cx);
            }
        } else {
            self.sync_trace_owner_select(window, cx);
        }
        cx.notify();
    }

    pub(super) fn on_trace_search_changed(&mut self, cx: &mut Context<Self>) {
        self.trace_search_seq = self.trace_search_seq.wrapping_add(1);
        let seq = self.trace_search_seq;
        let query = self
            .trace_search_input
            .read(cx)
            .value()
            .trim()
            .to_lowercase();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.trace_search_seq == seq {
                    this.online.search_applied = query;
                    this.apply_trace_search(cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn apply_trace_search(&mut self, cx: &mut Context<Self>) {
        let owner = self.online.selected_owner.clone();
        let owner = if owner.is_empty() {
            None
        } else {
            Some(owner.as_str())
        };
        if let Some(database) = &self.online.database {
            let (results, total, owners) = database.find(&self.online.search_applied, owner);
            self.online.results = results.into_iter().cloned().collect();
            self.online.result_total = total;
            self.online.result_owners = owners;
        } else {
            self.online.results.clear();
            self.online.result_total = 0;
            self.online.result_owners.clear();
        }
        cx.notify();
    }

    fn all_online_owners(&self) -> Vec<String> {
        let Some(database) = &self.online.database else {
            return Vec::new();
        };
        let mut owners: Vec<String> = Vec::new();
        for device in &database.devices {
            if !owners.contains(&device.source) {
                owners.push(device.source.clone());
            }
        }
        owners.sort();
        owners
    }

    pub(super) fn sync_trace_owner_select(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let all_label = self.t("library:addTraceModal.allOwners");
        let owners = self.all_online_owners();
        let mut items = vec![all_label.clone()];
        items.extend(owners.iter().map(|owner| SharedString::from(owner.clone())));
        let selected = if self.online.selected_owner.is_empty() {
            all_label
        } else {
            SharedString::from(self.online.selected_owner.clone())
        };
        self.trace_owner_select.update(cx, |select, cx| {
            select.set_items(items, window, cx);
            select.set_selected_value(&selected, window, cx);
        });
    }

    pub(super) fn load_online_index(&mut self, cx: &mut Context<Self>) {
        if self.online.loading_index {
            return;
        }
        self.online.loading_index = true;
        self.trace_error = None;
        cx.notify();
        let epoch = self.online.download_epoch;
        self.spawn_background_task(
            cx,
            online_db::OnlineDatabase::load_cached,
            move |this, result, window, cx| {
                this.online.loading_index = false;
                if epoch != this.online.download_epoch {
                    cx.notify();
                    return;
                }
                match result {
                    Ok(Some(database)) => {
                        this.online.downloaded = true;
                        this.online.database = Some(database);
                        this.apply_trace_search(cx);
                        this.sync_trace_owner_select(window, cx);
                        if this.trace_modal_kind.is_some() {
                            this.online.focus_search = true;
                        }
                    }
                    Ok(None) => {
                        this.online.downloaded = false;
                        this.online.database = None;
                    }
                    Err(error) => {
                        // Unreadable cache: discard it so the next open
                        // starts clean (TS openDb recovery deletes too).
                        let _ = online_db::OnlineDatabase::clear_cache();
                        crate::diagnostics::record(
                            crate::diagnostics::Level::Warn,
                            "storage",
                            format!("Discarded unreadable online database cache: {error}"),
                        );
                        this.online.downloaded = false;
                        this.online.database = None;
                        let message = this.tr_args(
                            "library:onlineDatabase.failedToLoadOnlineSearchManifest",
                            &[("error", &error)],
                        );
                        this.trace_error = Some(message.clone());
                        this.show_toast(message, ToastKind::Error, cx);
                    }
                }
                cx.notify();
            },
        );
    }

    fn schedule_online_progress_poll(&mut self, cx: &mut Context<Self>) {
        if !self.online.downloading {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(120))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.online.downloading {
                    cx.notify();
                    this.schedule_online_progress_poll(cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn download_online_database(&mut self, cx: &mut Context<Self>) {
        if self.online.downloading || self.trace_modal_kind.is_none() {
            return;
        }
        self.trace_error = None;
        self.online.downloading = true;
        let epoch = self.online.download_epoch;
        let progress = online_db::DownloadProgress::new();
        self.online.progress = Some(progress.clone());
        cx.notify();
        self.schedule_online_progress_poll(cx);
        self.spawn_background_task_async(
            cx,
            move || async move { online_db::download_database(&progress).await },
            move |this, result, window, cx| {
                this.online.downloading = false;
                this.online.progress = None;
                if epoch != this.online.download_epoch {
                    cx.notify();
                    return;
                }
                match result {
                    Ok(database) => {
                        let count = database.curve_count();
                        this.online.downloaded = true;
                        this.online.database = Some(database);
                        this.online.selected_owner.clear();
                        this.apply_trace_search(cx);
                        this.sync_trace_owner_select(window, cx);
                        if this.trace_modal_kind.is_some() {
                            this.online.focus_search = true;
                            let _ = window;
                            let count_text = count.to_string();
                            let message = this.tr_args(
                                "library:addTraceModal.downloaded",
                                &[("count", &count_text)],
                            );
                            this.show_toast(message, ToastKind::Success, cx);
                        }
                        crate::diagnostics::record(
                            crate::diagnostics::Level::Info,
                            "traces",
                            format!("Downloaded online measurement database: {count} curves"),
                        );
                    }
                    Err(error) => {
                        crate::diagnostics::record(
                            crate::diagnostics::Level::Error,
                            "traces",
                            format!("Online database download failed: {error}"),
                        );
                        let message = this.tr_args(
                            "library:addTraceModal.couldNotDownloadDatabase",
                            &[("error", &error), ("err", &error)],
                        );
                        this.trace_error = Some(message.clone());
                        this.show_toast(message, ToastKind::Error, cx);
                    }
                }
                cx.notify();
            },
        );
    }

    pub(super) fn clear_online_cache(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match online_db::OnlineDatabase::clear_cache() {
            Ok(()) => {
                self.online.download_epoch = self.online.download_epoch.wrapping_add(1);
                self.online.downloaded = false;
                self.online.database = None;
                self.online.search_applied.clear();
                self.online.selected_owner.clear();
                self.online.results.clear();
                self.online.result_total = 0;
                self.online.result_owners.clear();
                self.online.loaded_ids.clear();
                self.online.cache_open = false;
                self.online.focus_search = false;
                self.trace_error = None;
                self.trace_search_seq = self.trace_search_seq.wrapping_add(1);
                self.trace_search_input.update(cx, |input, cx| {
                    input.set_value("", window, cx);
                });
                self.sync_trace_owner_select(window, cx);
                self.show_toast(
                    self.t("library:addTraceModal.databaseCacheCleared"),
                    ToastKind::Success,
                    cx,
                );
            }
            Err(error) => {
                let message = self.tr_args(
                    "library:addTraceModal.couldNotClearCache",
                    &[("error", &error), ("err", &error)],
                );
                self.trace_error = Some(message.clone());
                self.show_toast(message, ToastKind::Error, cx);
            }
        }
        cx.notify();
    }

    pub(super) fn request_clear_online_cache(&mut self, cx: &mut Context<Self>) {
        self.open_confirm(
            ConfirmState {
                title: self.t("library:addTraceModal.clearDatabaseCache"),
                message: self.t("library:addTraceModal.clearCacheMessage"),
                confirm_label: self.t("library:addTraceModal.clearCache"),
                cancel_label: self.t("shell:actions.cancel"),
                danger: true,
                action: ConfirmAction::ClearTraceCache,
            },
            cx,
        );
    }

    fn add_measurement_trace(
        &mut self,
        name: String,
        points: Vec<(f32, f32)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), AddMeasurementError> {
        if self.tuning_measurements.len() >= crate::traces_persist::TRACE_LIBRARY_LIMIT {
            let limit = crate::traces_persist::TRACE_LIBRARY_LIMIT.to_string();
            let message = self.tr_args("library:traces.collectionLimit", &[("limit", &limit)]);
            self.show_toast(message, ToastKind::Error, cx);
            return Err(AddMeasurementError::Capacity);
        }
        let id = self.fresh_measurement_id();
        self.tuning_measurements.push(TraceData {
            id: id.clone(),
            name: name.clone(),
            points,
        });
        self.visible_measurement_ids.push(id.clone());
        let items = tuning_view::measurement_select_items(&self.tuning_measurements);
        let selected = items.last().cloned().unwrap_or_default();
        self.tuning_measurement_select.update(cx, |select, cx| {
            select.set_items(items, window, cx);
            select.set_selected_value(&selected, window, cx);
        });
        self.tuning_measurement_id = Some(id);
        self.sync_tuning_target_select(window, cx);
        self.persist_traces()
            .map_err(AddMeasurementError::Unsaved)?;
        Ok(())
    }

    pub(super) fn load_online_device(
        &mut self,
        device: online_db::OnlineDevice,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.online.loading_device.is_some() {
            return;
        }
        self.online.loading_device = Some(device.id.clone());
        self.trace_error = None;
        let points = self
            .online
            .database
            .as_ref()
            .ok_or_else(|| "Online database is not loaded".to_string())
            .and_then(|database| database.load_points(&device.id));
        match points {
            Ok(points) => {
                let name = format!("{} {} ({})", device.brand, device.name, device.source);
                match self.add_measurement_trace(name, points, window, cx) {
                    Ok(()) => {}
                    Err(AddMeasurementError::Capacity) => {
                        self.online.loading_device = None;
                        cx.notify();
                        return;
                    }
                    Err(AddMeasurementError::Unsaved(error)) => {
                        self.online.loading_device = None;
                        let message = self.tr_args(
                            "library:addTraceModal.couldNotLoad",
                            &[
                                ("name", &device.brand),
                                ("name2", &device.name),
                                ("error", &error),
                                ("err", &error),
                            ],
                        );
                        self.trace_error = Some(message.clone());
                        self.show_toast(message, ToastKind::Error, cx);
                        cx.notify();
                        return;
                    }
                }
                self.online.loaded_ids.insert(device.id.clone());
                self.online.loading_device = None;
                self.trace_modal_kind = None;
                let message = self.tr_args(
                    "library:addTraceModal.loaded",
                    &[("name", &device.brand), ("name2", &device.name)],
                );
                self.show_toast(message, ToastKind::Success, cx);
                crate::diagnostics::record(
                    crate::diagnostics::Level::Info,
                    "traces",
                    format!("Added online measurement: {}", device.id),
                );
            }
            Err(error) => {
                self.online.loading_device = None;
                let message = self.tr_args(
                    "library:addTraceModal.couldNotLoad",
                    &[
                        ("name", &device.brand),
                        ("name2", &device.name),
                        ("error", &error),
                        ("err", &error),
                    ],
                );
                self.trace_error = Some(message.clone());
                self.show_toast(message, ToastKind::Error, cx);
            }
        }
        cx.notify();
    }

    pub(super) fn begin_trace_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.draft_pending() {
            return;
        }
        let kind = self.trace_modal_kind.unwrap_or(TraceImportKind::General);
        let prompt = match kind {
            TraceImportKind::General => self.t("library:addTraceModal.importFile"),
            TraceImportKind::Measurement => self.t("library:tuningPanel.addMeasurement"),
        };
        let options = PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(prompt),
        };
        let receiver = {
            let app: &mut App = cx.borrow_mut();
            app.prompt_for_paths(options)
        };
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = receiver.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let name = path
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Curve".to_string());
            let name_for_parse = name.clone();
            let parsed = cx
                .background_executor()
                .spawn(async move {
                    let content = crate::textfile::read_import_file(&path)?;
                    let raw_points: Vec<(f64, f64)> = parse_curve_text(&content)?;
                    let points = crate::traces_persist::validate_import_points(&raw_points)?;
                    let is_target = kind == TraceImportKind::General
                        && classify_import_is_target(&name_for_parse, &content, points.len());
                    Ok::<_, String>((points, is_target))
                })
                .await;
            let (points, is_target) = match parsed {
                Ok(parsed) => parsed,
                Err(error) => {
                    let _ = this.update_in(cx, |this, _window, cx| {
                        let message = this.tr_args(
                            "library:addTraceModal.couldNotImportFile",
                            &[("error", &error), ("err", &error)],
                        );
                        this.trace_error = Some(message.clone());
                        this.show_toast(message, ToastKind::Error, cx);
                        cx.notify();
                    });
                    return;
                }
            };
            let point_count = points.len().to_string();
            let _ = this.update_in(cx, |this, window, cx| {
                this.trace_modal_kind = None;
                this.trace_error = None;
                if is_target {
                    let custom_count = this
                        .builtin_targets
                        .iter()
                        .filter(|target| !this.builtin_target_ids.contains(&target.id))
                        .count();
                    if custom_count >= crate::traces_persist::TRACE_LIBRARY_LIMIT {
                        let limit = crate::traces_persist::TRACE_LIBRARY_LIMIT.to_string();
                        let message =
                            this.tr_args("library:traces.collectionLimit", &[("limit", &limit)]);
                        this.trace_error = Some(message.clone());
                        this.show_toast(message, ToastKind::Error, cx);
                    } else {
                        let id = this.fresh_target_id();
                        this.builtin_targets.push(TraceData {
                            id: id.clone(),
                            name: name.clone(),
                            points,
                        });
                        this.active_target_ids.push(id);
                        this.sync_tuning_target_select(window, cx);
                        match this.persist_traces() {
                            Ok(()) => {
                                let message = this.tr_args(
                                    "library:addTraceModal.loadedTarget",
                                    &[("name", &name), ("count", &point_count)],
                                );
                                this.show_toast(message, ToastKind::Success, cx);
                            }
                            Err(error) => {
                                let message = this.tr_args(
                                    "library:addTraceModal.couldNotImportFile",
                                    &[("error", &error), ("err", &error)],
                                );
                                this.trace_error = Some(message.clone());
                                this.show_toast(message, ToastKind::Error, cx);
                            }
                        }
                    }
                } else {
                    match this.add_measurement_trace(name.clone(), points, window, cx) {
                        Ok(()) => {
                            let message = this.tr_args(
                                "library:addTraceModal.loadedMeasurement",
                                &[("name", &name), ("count", &point_count)],
                            );
                            this.show_toast(message, ToastKind::Success, cx);
                        }
                        Err(AddMeasurementError::Capacity) => {}
                        Err(AddMeasurementError::Unsaved(error)) => {
                            let message = this.tr_args(
                                "library:addTraceModal.couldNotImportFile",
                                &[("error", &error), ("err", &error)],
                            );
                            this.trace_error = Some(message.clone());
                            this.show_toast(message, ToastKind::Error, cx);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn quality_pick_label(&self, quality: &online_db::Quality) -> (String, Hsla) {
        let muted = design::muted();
        let prefix = if !quality.confident {
            if quality.rank == 1 && quality.of >= online_db::MIN_MEASUREMENTS_FOR_PICK {
                self.t("library:addTraceModal.noConsensusPrefix")
            } else {
                SharedString::default()
            }
        } else if quality.rank == 1 {
            self.t("library:addTraceModal.bestPickPrefix")
        } else if quality.agreement > online_db::UNUSUAL_AGREEMENT_DB {
            self.t("library:addTraceModal.unusualCurvePrefix")
        } else if quality.rank <= 3 {
            self.t("library:addTraceModal.goodPickPrefix")
        } else {
            SharedString::default()
        };
        let rank = quality.rank.to_string();
        let total = quality.of.to_string();
        let rank_text = self.tr_args(
            "library:addTraceModal.rankOf",
            &[("rank", &rank), ("total", &total)],
        );
        let color = if quality.confident && quality.agreement > online_db::UNUSUAL_AGREEMENT_DB {
            design::orange()
        } else if quality.confident && quality.rank <= 3 {
            design::teal()
        } else {
            muted
        };
        (format!("{prefix}{rank_text}"), color)
    }

    pub(super) fn render_trace_modal(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(kind) = self.trace_modal_kind else {
            return div().into_any_element();
        };
        let muted = design::muted();
        let foreground = design::text();
        let title = match kind {
            TraceImportKind::General => self.t("library:addTraceModal.addACurve"),
            TraceImportKind::Measurement => self.t("library:tuningPanel.addMeasurement"),
        };
        let close_label = self.tr_args("shell:actions.close", &[("title", &title)]);
        let description = self.t("library:addTraceModal.description");
        let field_label = self.t("library:addTraceModal.headphoneOrBrand");
        let download_help = self.t("library:addTraceModal.downloadHelp");
        let download_label = self.t("library:addTraceModal.downloadDatabase");
        let import_label = self.t("library:addTraceModal.importFile");
        let file_kind = if kind == TraceImportKind::Measurement {
            self.t("library:tuningPanel.measurement")
        } else {
            self.t("library:addTraceModal.measurementOrTargetFile")
        };
        let file_ext = self.t("library:addTraceModal.csvOrTxt");
        let owner_label = self.t("library:addTraceModal.measurementOwner");
        let loading_manifest = self.online.loading_index
            || (self.online.downloaded
                && self.online.database.is_none()
                && !self.online.downloading);
        let can_search = self.online.downloaded
            && self.online.database.is_some()
            && !loading_manifest
            && !self.online.downloading;
        let raw_query = self
            .trace_search_input
            .read(cx)
            .value()
            .trim()
            .to_lowercase();
        let search_pending = raw_query != self.online.search_applied;
        let query_empty = self.online.search_applied.is_empty();

        let search_field = div()
            .w_full()
            .h(px(36.))
            .px(px(14.))
            .flex()
            .items_center()
            .rounded(px(6.))
            .border_1()
            .border_color(design::input_border())
            .bg(design::field())
            .child(
                Input::new(&self.trace_search_input)
                    .aria_label(field_label.clone())
                    .disabled(!can_search)
                    .appearance(false)
                    .bordered(false)
                    .focus_bordered(false)
                    .flex_1()
                    .min_w(px(0.))
                    .h_full()
                    .p(px(0.))
                    .text_size(px(TYPE_BODY))
                    .text_color(foreground),
            );

        let mut search_children: Vec<AnyElement> = Vec::new();
        search_children.push(
            div()
                .text_size(px(TYPE_LABEL))
                .font_medium()
                .text_color(foreground)
                .child(field_label)
                .into_any_element(),
        );
        search_children.push(search_field.into_any_element());

        if self.online.downloaded && self.online.database.is_some() {
            let owner_select = div()
                .w_full()
                .mt(px(2.))
                .gap(px(6.))
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(TYPE_LABEL))
                        .font_medium()
                        .text_color(foreground)
                        .child(owner_label.clone()),
                )
                .child(
                    Select::new(&self.trace_owner_select)
                        .disabled(loading_manifest || self.online.database.is_none())
                        .accessibility_label(owner_label)
                        .w_full()
                        .h(px(36.))
                        .px(px(10.))
                        .rounded(px(6.))
                        .bg(design::field())
                        .border_color(design::input_border())
                        .text_color(foreground)
                        .text_size(px(TYPE_LABEL)),
                );
            search_children.push(owner_select.into_any_element());

            let status_text = if loading_manifest {
                self.t("library:addTraceModal.loadingIndex")
            } else if search_pending {
                self.t("library:addTraceModal.searching")
            } else if query_empty {
                self.t("library:addTraceModal.searchByBrandOrModelName")
            } else if self.online.result_total == 0 {
                self.t("library:addTraceModal.noMatchingMeasurements")
            } else if self.online.result_total > 50 {
                let total = self.online.result_total.to_string();
                self.tr_args(
                    "library:addTraceModal.limitedMatches",
                    &[("shown", "50"), ("total", &total)],
                )
            } else {
                let count = self.online.result_total.to_string();
                self.tr_args("library:addTraceModal.matchesFound", &[("count", &count)])
            };
            search_children.push(
                div()
                    .min_h(px(28.))
                    .text_size(px(TYPE_SMALL))
                    .line_height(relative(1.4))
                    .text_color(muted)
                    .child(status_text)
                    .into_any_element(),
            );

            let results = self.online.results.clone();
            let loading_device = self.online.loading_device.clone();
            let mut results_scroll = design::v_scroll("trace-results-scroll")
                .w_full()
                .flex_1()
                .min_h(px(0.));
            if loading_manifest || search_pending {
                results_scroll = results_scroll.child(
                    div()
                        .w_full()
                        .py(px(24.))
                        .text_align(TextAlign::Center)
                        .text_size(px(TYPE_SMALL))
                        .text_color(muted)
                        .child(if loading_manifest {
                            self.t("library:addTraceModal.loadingMeasurements")
                        } else {
                            self.t("library:addTraceModal.searchingMeasurements")
                        }),
                );
            } else if query_empty {
                results_scroll = results_scroll.child(
                    v_flex()
                        .w_full()
                        .items_center()
                        .justify_center()
                        .gap(px(8.))
                        .py(px(32.))
                        .px(px(16.))
                        .child(
                            Icon::new(AssetIcon::Search)
                                .with_size(px(20.))
                                .text_color(muted),
                        )
                        .child(
                            div()
                                .text_size(px(TYPE_SMALL))
                                .line_height(relative(1.5))
                                .text_align(TextAlign::Center)
                                .text_color(muted)
                                .child(self.t("library:addTraceModal.searchHeadphoneMeasurements")),
                        )
                        .child(
                            div()
                                .text_size(px(TYPE_SMALL))
                                .line_height(relative(1.5))
                                .text_align(TextAlign::Center)
                                .text_color(muted)
                                .child(self.t("library:addTraceModal.searchHelp")),
                        ),
                );
            } else if results.is_empty() {
                results_scroll = results_scroll.child(
                    v_flex()
                        .w_full()
                        .items_center()
                        .justify_center()
                        .gap(px(8.))
                        .py(px(32.))
                        .px(px(16.))
                        .child(
                            div()
                                .text_size(px(TYPE_SMALL))
                                .line_height(relative(1.5))
                                .text_align(TextAlign::Center)
                                .text_color(muted)
                                .child(self.t("library:addTraceModal.noMeasurementsFound")),
                        )
                        .child(
                            div()
                                .text_size(px(TYPE_SMALL))
                                .line_height(relative(1.5))
                                .text_align(TextAlign::Center)
                                .text_color(muted)
                                .child(self.t("library:addTraceModal.noMatchesHint")),
                        ),
                );
            } else {
                if results.iter().any(|device| device.quality.is_some()) {
                    results_scroll = results_scroll.child(
                        div()
                            .w_full()
                            .px(px(10.))
                            .py(px(8.))
                            .border_b_1()
                            .border_color(design::border_subtle())
                            .text_size(px(TYPE_SMALL))
                            .line_height(relative(1.4))
                            .text_color(muted)
                            .child(self.t("library:addTraceModal.rankHelp")),
                    );
                }
                for (index, device) in results.iter().enumerate() {
                    let name = format!("{} {}", device.brand, device.name);
                    let added = self.online.loaded_ids.contains(&device.id);
                    let adding = loading_device.as_deref() == Some(device.id.as_str());
                    let add_label = if added {
                        self.tr_args("library:addTraceModal.added", &[("name", &name)])
                    } else {
                        self.tr_args("library:addTraceModal.addMeasurement", &[("name", &name)])
                    };
                    let button_text = if added {
                        self.t("library:addTraceModal.addedButton")
                    } else if adding {
                        self.t("library:addTraceModal.adding")
                    } else {
                        self.t("library:addTraceModal.add")
                    };
                    let mut meta = h_flex().items_center().flex_wrap().gap(px(12.));
                    let owner_text = format!(
                        "{}: {}",
                        self.t("library:addTraceModal.measurementOwner"),
                        device.source
                    );
                    meta = meta.child(
                        div()
                            .text_size(px(TYPE_SMALL))
                            .line_height(relative(1.4))
                            .text_color(muted)
                            .child(owner_text),
                    );
                    if let Some(quality) = &device.quality {
                        let (label, color) = self.quality_pick_label(quality);
                        meta = meta.child(
                            div()
                                .text_size(px(TYPE_SMALL))
                                .font_medium()
                                .text_color(color)
                                .child(label),
                        );
                    }
                    if let Some(price) = device.price {
                        meta = meta.child(
                            div()
                                .text_size(px(TYPE_SMALL))
                                .text_color(muted)
                                .child(format!("{}{}", "$", price)),
                        );
                    }
                    let device_for_click = (*device).clone();
                    let row = h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap(px(12.))
                        .px(px(10.))
                        .py(px(8.))
                        .min_h(px(60.))
                        .border_b_1()
                        .border_color(design::border_subtle())
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w(px(0.))
                                .gap(px(4.))
                                .child(
                                    div()
                                        .text_size(px(TYPE_LABEL))
                                        .font_medium()
                                        .line_height(relative(1.4))
                                        .text_color(foreground)
                                        .child(name.clone()),
                                )
                                .child(meta),
                        )
                        .child(
                            Button::new(("trace-add", index))
                                .secondary()
                                .disabled(loading_device.is_some() || added)
                                .h(px(36.))
                                .px(px(10.))
                                .rounded(px(6.))
                                .accessibility_label(add_label)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.load_online_device(device_for_click.clone(), window, cx);
                                }))
                                .child(button_text),
                        );
                    results_scroll = results_scroll.child(row);
                }
            }
            search_children.push(
                v_flex()
                    .w_full()
                    .h(px(240.))
                    .flex_none()
                    .flex_col()
                    .overflow_hidden()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(design::border_subtle())
                    .bg(design::bg_dark())
                    .child(results_scroll)
                    .into_any_element(),
            );
        } else if loading_manifest {
            search_children.push(
                div()
                    .w_full()
                    .py(px(8.))
                    .text_size(px(TYPE_LABEL))
                    .line_height(relative(1.5))
                    .text_color(muted)
                    .child(self.t("library:addTraceModal.loadingIndex"))
                    .into_any_element(),
            );
        } else if self.online.downloading {
            // Unknown content length: don't claim 0% forever; show an
            // indeterminate label and a partial bar instead.
            let (progress_label, bar_fraction) = match self
                .online
                .progress
                .as_ref()
                .and_then(|progress| progress.percent())
            {
                Some(percent) => {
                    let percent_text = ((percent * 100.0).round() as i32).to_string();
                    (
                        self.tr_args(
                            "library:addTraceModal.downloadProgress",
                            &[("percent", &percent_text)],
                        ),
                        percent.clamp(0.0, 1.0),
                    )
                }
                None => (self.t("library:addTraceModal.downloadingIndex"), 0.4),
            };
            search_children.push(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(TYPE_LABEL))
                            .line_height(relative(1.5))
                            .text_color(muted)
                            .child(progress_label.clone()),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(px(4.))
                            .rounded_full()
                            .bg(design::surface_soft())
                            .child(
                                div()
                                    .h_full()
                                    .w(relative(if bar_fraction > 0.0 {
                                        bar_fraction
                                    } else {
                                        0.001
                                    }))
                                    .rounded_full()
                                    .bg(design::primary()),
                            ),
                    )
                    .into_any_element(),
            );
        } else {
            search_children.push(
                v_flex()
                    .w_full()
                    .items_start()
                    .gap(px(12.))
                    .pt(px(4.))
                    .child(
                        div()
                            .text_size(px(TYPE_LABEL))
                            .line_height(relative(1.5))
                            .text_color(muted)
                            .child(download_help),
                    )
                    .child(
                        Button::new("trace-download-database")
                            .secondary()
                            .h(px(36.))
                            .px(px(12.))
                            .rounded(px(6.))
                            .accessibility_label(download_label.clone())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.download_online_database(cx);
                            }))
                            .child(download_label),
                    )
                    .into_any_element(),
            );
        }

        let mut search_card = v_flex()
            .w_full()
            .flex_col()
            .gap(px(8.))
            .p(px(14.))
            .rounded(px(10.))
            .border_1()
            .border_color(design::border_subtle())
            .bg(design::popover());
        for child in search_children {
            search_card = search_card.child(child);
        }

        let file_row = h_flex()
            .w_full()
            .items_center()
            .gap(px(16.))
            .p(px(14.))
            .pt(px(12.))
            .pb(px(12.))
            .rounded(px(10.))
            .border_1()
            .border_color(design::border_subtle())
            .bg(design::popover())
            .child(
                Button::new("trace-import-file")
                    .secondary()
                    .h(px(36.))
                    .px(px(12.))
                    .rounded(px(6.))
                    .flex_none()
                    .accessibility_label(import_label.clone())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.begin_trace_import(window, cx);
                    }))
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(8.))
                            .child(Icon::new(AssetIcon::Upload).with_size(px(16.)))
                            .child(
                                div()
                                    .text_size(px(TYPE_LABEL))
                                    .font_medium()
                                    .child(import_label),
                            ),
                    ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w(px(0.))
                    .gap(px(0.))
                    .child(
                        div()
                            .text_size(px(TYPE_SMALL))
                            .line_height(relative(1.5))
                            .text_color(foreground)
                            .child(file_kind),
                    )
                    .child(
                        div()
                            .text_size(px(TYPE_SMALL))
                            .line_height(relative(1.5))
                            .text_color(muted)
                            .child(file_ext),
                    ),
            );

        let mut body = v_flex()
            .w_full()
            .flex_col()
            .gap(px(16.))
            .px(px(20.))
            .pb(px(20.))
            .child(
                div()
                    .text_size(px(TYPE_LABEL))
                    .line_height(relative(1.5))
                    .text_color(muted)
                    .child(description),
            );
        if let Some(error) = &self.trace_error {
            body = body.child(
                div()
                    .w_full()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(design::destructive_foreground().opacity(0.4))
                    .px(px(12.))
                    .py(px(10.))
                    .text_size(px(TYPE_SMALL))
                    .line_height(relative(1.5))
                    .text_color(design::destructive_foreground())
                    .child(error.clone()),
            );
        }
        body = body.child(search_card).child(file_row);

        if self.online.downloaded {
            let total_count = self
                .online
                .database
                .as_ref()
                .map(|database| database.total_count.to_string());
            let cache_title = self.t("library:addTraceModal.offlineDatabase");
            let cache_meta = match total_count {
                Some(count) => {
                    self.tr_args("library:addTraceModal.curveCount", &[("count", &count)])
                }
                None => self.t("library:addTraceModal.savedOnThisDevice"),
            };
            let mut cache = v_flex().w_full().flex_col().gap(px(8.));
            let cache_header = Button::new("trace-cache-toggle")
                .ghost()
                .w_full()
                .h(px(32.))
                .px(px(0.))
                .rounded(px(0.))
                .accessibility_label(cache_title.clone())
                .on_click(cx.listener(|this, _, _, cx| {
                    this.online.cache_open = !this.online.cache_open;
                    cx.notify();
                }))
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .text_size(px(TYPE_SMALL))
                                .text_color(muted)
                                .child(cache_title),
                        )
                        .child(
                            div()
                                .flex_1()
                                .text_size(px(TYPE_SMALL))
                                .text_color(muted)
                                .child(cache_meta),
                        )
                        .child(
                            Icon::new(if self.online.cache_open {
                                AssetIcon::ChevronUp
                            } else {
                                AssetIcon::ChevronDown
                            })
                            .with_size(px(14.))
                            .text_color(muted),
                        ),
                );
            cache = cache.child(cache_header);
            if self.online.cache_open {
                let clear_label = self.t("library:addTraceModal.clearCache");
                let help = self.t("library:addTraceModal.clearCacheHelp");
                cache = cache
                    .child(
                        div()
                            .text_size(px(TYPE_SMALL))
                            .line_height(relative(1.5))
                            .text_color(muted)
                            .child(help),
                    )
                    .child(
                        Button::new("trace-clear-cache")
                            .ghost()
                            .disabled(
                                self.online.downloading || self.online.loading_device.is_some(),
                            )
                            .h(px(36.))
                            .px(px(12.))
                            .rounded(px(6.))
                            .accessibility_label(clear_label.clone())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.request_clear_online_cache(cx);
                            }))
                            .child(clear_label),
                    );
            }
            body = body.child(
                div()
                    .w_full()
                    .pt(px(8.))
                    .border_t_1()
                    .border_color(design::border_subtle())
                    .child(cache),
            );
        }

        div()
            .id("trace-backdrop")
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .right(px(0.))
            .bottom(px(0.))
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x00000073))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.close_trace_modal(cx)),
            )
            .child(
                v_flex()
                    .focus_trap("trace-modal", &self.trace_modal_focus)
                    .role(Role::Dialog)
                    .aria_label(title.clone())
                    .w(px(640.))
                    .max_w(px(640.))
                    .max_h(relative(0.85))
                    .overflow_hidden()
                    .rounded(px(10.))
                    .border_1()
                    .border_color(design::border())
                    .bg(design::popover())
                    .shadow_lg()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap(px(16.))
                            .pt(px(20.))
                            .pb(px(12.))
                            .px(px(24.))
                            .child(
                                div()
                                    .text_size(px(TYPE_BODY))
                                    .font_semibold()
                                    .line_height(relative(1.4))
                                    .text_color(foreground)
                                    .child(title),
                            )
                            .child(
                                Button::new("trace-close")
                                    .ghost()
                                    .h(px(36.))
                                    .w(px(36.))
                                    .p(px(0.))
                                    .rounded(px(6.))
                                    .accessibility_label(close_label)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.close_trace_modal(cx);
                                    }))
                                    .child(
                                        Icon::new(AssetIcon::X)
                                            .with_size(px(16.))
                                            .text_color(muted),
                                    ),
                            ),
                    )
                    .child(
                        design::v_scroll("trace-modal-scroll")
                            .flex_1()
                            .min_h(px(0.))
                            .child(body),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod classify_tests {
    use super::classify_import_is_target;

    #[test]
    fn classifier_matches_ts_precedence() {
        // Sparse curves default to target; measurement keywords in the
        // filename win over target keywords; header hints win over names.
        assert!(classify_import_is_target("flat", "", 3));
        assert!(!classify_import_is_target("raw-target", "", 3));
        assert!(!classify_import_is_target("raw", "", 100));
        assert!(classify_import_is_target("target", "", 100));
        assert!(classify_import_is_target("meas", "# Harman target\n", 100));
        assert!(!classify_import_is_target(
            "target",
            "# measurement sweep\n",
            100
        ));
        assert!(!classify_import_is_target("curve", "", 100));
    }
}
