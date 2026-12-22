// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! The dialog that adds a measurement or target: from the online database or
//! from a file.

use std::collections::BTreeSet;

use glacier_app::online::{
    MIN_MEASUREMENTS_FOR_PICK, OnlineDatabase, OnlineDevice, Quality, UNUSUAL_AGREEMENT_DB,
};
use glacier_app::traces::looks_like_target;
use glacier_core::autoeq::parse_curve_text;
use glacier_platform::clock::Duration;
use gpui_kit::assets::IconName as AssetIcon;
use gpui_kit::base::Disableable as _;
use gpui_kit::component::{
    Icon, Sizable as _, Size, StyledExt as _, WindowExt as _,
    button::{Button, ButtonVariants},
    h_flex,
    input::{Input, InputEvent, InputState},
    progress::Progress,
    select::SelectEvent,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::design::{self, TYPE_BODY, TYPE_LABEL};
use crate::i18n::{t, tr};
use crate::models::{CurveKind, Curves, ImportError, Models, Online};
use crate::traces_persist::validate_import_points;
use crate::ui::{self, Choice, Choices, Confirm, Notice, small};

const SEARCH_DELAY: Duration = Duration::from_millis(150);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    /// Measurements or targets, told apart by their content.
    Any,
    Measurement,
}

pub struct AddCurve {
    models: Models,
    purpose: Purpose,
    search: Entity<InputState>,
    owner: Entity<Choices<Option<String>>>,
    /// The query the results are for.
    applied: String,
    results: Vec<OnlineDevice>,
    total: usize,
    pending_search: Option<Task<()>>,
    added: BTreeSet<String>,
    error: Option<SharedString>,
    show_cache: bool,
    /// Whether the search field was offered yet; it takes focus once it is.
    ready: bool,
    _subscriptions: [Subscription; 3],
}

impl AddCurve {
    pub fn open(purpose: Purpose, models: &Models, window: &mut Window, cx: &mut App) {
        let title = match purpose {
            Purpose::Any => t("library:addTraceModal.addACurve"),
            Purpose::Measurement => t("library:tuningPanel.addMeasurement"),
        };
        let models = models.clone();
        let view = cx.new(|cx| Self::new(purpose, models, window, cx));
        ui::open_dialog(title, 640., view, window, cx);
    }

    fn new(purpose: Purpose, models: Models, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t("library:addTraceModal.searchPlaceholder"))
        });
        let owner = ui::choices(Vec::new(), None, window, cx);
        let subscriptions = [
            cx.observe_in(&models.online, window, |this, _, window, cx| {
                this.sync(window, cx);
            }),
            cx.subscribe(&search, |this, _, event, cx| {
                if matches!(event, InputEvent::Change) {
                    this.search_soon(cx);
                }
            }),
            cx.subscribe(&owner, |this, _, event: &SelectEvent<_>, cx| {
                if matches!(event, SelectEvent::Confirm(_)) {
                    this.run_search(cx);
                }
            }),
        ];
        models.online.update(cx, |online, cx| online.open(cx));
        let mut view = Self {
            models,
            purpose,
            search,
            owner,
            applied: String::new(),
            results: Vec::new(),
            total: 0,
            pending_search: None,
            added: BTreeSet::new(),
            error: None,
            show_cache: false,
            ready: false,
            _subscriptions: subscriptions,
        };
        view.sync(window, cx);
        view
    }

    fn database<'a>(&self, cx: &'a App) -> Option<&'a OnlineDatabase> {
        self.models.online.read(cx).database().map(|db| &**db)
    }

    /// Follows the database becoming available or going away.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ready = self.database(cx).is_some();
        if ready != self.ready {
            self.ready = ready;
            let owners: BTreeSet<String> = self
                .database(cx)
                .into_iter()
                .flat_map(|database| &database.devices)
                .map(|device| device.source.clone())
                .collect();
            let everyone = Choice::new(t("library:addTraceModal.allOwners"), None);
            let owners = owners
                .into_iter()
                .map(|owner| Choice::new(owner.clone(), Some(owner)));
            let items = std::iter::once(everyone).chain(owners).collect();
            ui::set_choices(&self.owner, items, Some(&None), window, cx);
            self.run_search(cx);
            if ready {
                self.search.update(cx, |input, cx| input.focus(window, cx));
            }
        }
        cx.notify();
    }

    fn query(&self, cx: &App) -> String {
        self.search.read(cx).value().trim().to_lowercase()
    }

    fn search_soon(&mut self, cx: &mut Context<Self>) {
        self.pending_search = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SEARCH_DELAY).await;
            let _ = this.update(cx, |this, cx| this.run_search(cx));
        }));
        cx.notify();
    }

    fn run_search(&mut self, cx: &mut Context<Self>) {
        self.pending_search = None;
        self.applied = self.query(cx);
        let owner = self.owner.read(cx).selected_value().cloned().flatten();
        let found = self.database(cx).map(|database| {
            let (results, total, _) = database.find(&self.applied, owner.as_deref());
            (results.into_iter().cloned().collect(), total)
        });
        (self.results, self.total) = found.unwrap_or_default();
        cx.notify();
    }

    /// Closes the dialog on success; otherwise says what went wrong in it.
    fn finish(
        &mut self,
        result: Result<SharedString, SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(message) => {
                self.error = None;
                window.close_dialog(cx);
                Notice::success(message).show(window, cx);
            }
            Err(message) => {
                self.error = Some(message.clone());
                Notice::error(message).show(window, cx);
            }
        }
        cx.notify();
    }

    fn add_online(&mut self, device: &OnlineDevice, window: &mut Window, cx: &mut Context<Self>) {
        let failed = |error: &str| {
            tr(
                "library:addTraceModal.couldNotLoad",
                &[
                    ("name", &device.brand),
                    ("name2", &device.name),
                    ("error", error),
                    ("err", error),
                ],
            )
        };
        let points = match self.database(cx) {
            Some(database) => database.load_points(&device.id),
            None => return,
        };
        let result = points.map_err(|error| failed(&error)).and_then(|points| {
            let name = format!("{} {} ({})", device.brand, device.name, device.source);
            self.models
                .curves
                .update(cx, |curves, cx| {
                    curves.add(CurveKind::Measurement, name, points, cx)
                })
                .map_err(|error| match error {
                    ImportError::Full => Curves::full_message(),
                    ImportError::Unsaved(error) => failed(&error),
                })
        });
        if result.is_ok() {
            self.added.insert(device.id.clone());
        }
        let message = tr(
            "library:addTraceModal.loaded",
            &[("name", &device.brand), ("name2", &device.name)],
        );
        self.finish(result.map(|_| message), window, cx);
    }

    fn import_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let prompt = match self.purpose {
            Purpose::Any => t("library:addTraceModal.importFile"),
            Purpose::Measurement => t("library:tuningPanel.addMeasurement"),
        };
        let any = self.purpose == Purpose::Any;
        let file = super::pick_file(prompt, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Some(path) = file.await else {
                return;
            };
            let name = path.file_stem().map_or_else(
                || "Curve".into(),
                |stem| stem.to_string_lossy().into_owned(),
            );
            let file_name = name.clone();
            let parsed = cx
                .background_spawn(async move {
                    let content = glacier_platform::files::read_import_file(&path)?;
                    let points = validate_import_points(&parse_curve_text(&content)?)?;
                    let target = any && looks_like_target(&file_name, &content, points.len());
                    Ok::<_, String>((points, target))
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                let result = this.add_imported(name, parsed, cx);
                this.finish(result, window, cx);
            });
        })
        .detach();
    }

    fn add_imported(
        &mut self,
        name: String,
        parsed: Result<(Vec<(f32, f32)>, bool), String>,
        cx: &mut Context<Self>,
    ) -> Result<SharedString, SharedString> {
        let failed = |error: String| {
            tr(
                "library:addTraceModal.couldNotImportFile",
                &[("error", &error), ("err", &error)],
            )
        };
        let (points, target) = parsed.map_err(failed)?;
        let count = points.len().to_string();
        let (kind, message) = if target {
            (CurveKind::Target, "library:addTraceModal.loadedTarget")
        } else {
            (
                CurveKind::Measurement,
                "library:addTraceModal.loadedMeasurement",
            )
        };
        self.models
            .curves
            .update(cx, |curves, cx| curves.add(kind, name.clone(), points, cx))
            .map_err(|error| match error {
                ImportError::Full => Curves::full_message(),
                ImportError::Unsaved(error) => failed(error),
            })?;
        Ok(tr(message, &[("name", &name), ("count", &count)]))
    }

    fn ask_to_clear_cache(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let handler = cx.listener(|this, _, window, cx| {
            let cleared = this.models.online.update(cx, |online, cx| online.clear(cx));
            match cleared {
                Ok(()) => {
                    this.show_cache = false;
                    Notice::success(t("library:addTraceModal.databaseCacheCleared"))
                        .show(window, cx);
                }
                Err(error) => {
                    let message = tr(
                        "library:addTraceModal.couldNotClearCache",
                        &[("error", &error), ("err", &error)],
                    );
                    this.finish(Err(message), window, cx);
                }
            }
        });
        Confirm {
            title: t("library:addTraceModal.clearDatabaseCache"),
            message: t("library:addTraceModal.clearCacheMessage"),
            action: t("library:addTraceModal.clearCache"),
            danger: true,
        }
        .ask(window, cx, handler);
    }

    // ── Rendering ─────────────────────────────────────────────────────────

    fn render_status(&self, cx: &App) -> SharedString {
        if self.query(cx) != self.applied {
            t("library:addTraceModal.searching")
        } else if self.applied.is_empty() {
            t("library:addTraceModal.searchByBrandOrModelName")
        } else if self.total == 0 {
            t("library:addTraceModal.noMatchingMeasurements")
        } else if self.total > self.results.len() {
            let (shown, total) = (self.results.len().to_string(), self.total.to_string());
            tr(
                "library:addTraceModal.limitedMatches",
                &[("shown", &shown), ("total", &total)],
            )
        } else {
            let count = self.total.to_string();
            tr("library:addTraceModal.matchesFound", &[("count", &count)])
        }
    }

    fn render_results(&self, cx: &Context<Self>) -> impl IntoElement {
        let list = design::v_scroll("trace-results-scroll")
            .w_full()
            .flex_1()
            .min_h(px(0.));
        let list = if self.applied.is_empty() {
            list.child(hint([
                "library:addTraceModal.searchHeadphoneMeasurements",
                "library:addTraceModal.searchHelp",
            ]))
        } else if self.results.is_empty() {
            list.child(hint([
                "library:addTraceModal.noMeasurementsFound",
                "library:addTraceModal.noMatchesHint",
            ]))
        } else {
            let ranked = self.results.iter().any(|device| device.quality.is_some());
            let rank_help = ranked.then(|| {
                small(t("library:addTraceModal.rankHelp"), design::muted())
                    .w_full()
                    .px(px(10.))
                    .py(px(8.))
                    .border_b_1()
                    .border_color(design::border_subtle())
            });
            let rows = self
                .results
                .iter()
                .enumerate()
                .map(|(index, device)| self.render_result(index, device, cx));
            list.children(rank_help).children(rows)
        };
        v_flex()
            .w_full()
            .h(px(240.))
            .flex_none()
            .overflow_hidden()
            .rounded(px(6.))
            .border_1()
            .border_color(design::border_subtle())
            .bg(design::bg_dark())
            .child(list)
    }

    fn render_result(&self, index: usize, device: &OnlineDevice, cx: &Context<Self>) -> Div {
        let name = format!("{} {}", device.brand, device.name);
        let added = self.added.contains(&device.id);
        let (label, button) = if added {
            (
                "library:addTraceModal.added",
                "library:addTraceModal.addedButton",
            )
        } else {
            (
                "library:addTraceModal.addMeasurement",
                "library:addTraceModal.add",
            )
        };
        let owner = format!(
            "{}: {}",
            t("library:addTraceModal.measurementOwner"),
            device.source
        );
        let meta = h_flex()
            .items_center()
            .flex_wrap()
            .gap(px(12.))
            .child(small(owner, design::muted()))
            .children(device.quality.as_ref().map(|quality| {
                let (label, color) = describe_quality(quality);
                small(label, color).font_medium()
            }))
            .children(
                device
                    .price
                    .map(|price| small(format!("${price}"), design::muted())),
            );
        let device = device.clone();
        h_flex()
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
                            .text_color(design::text())
                            .child(name.clone()),
                    )
                    .child(meta),
            )
            .child(
                Button::new(("trace-add", index))
                    .secondary()
                    .disabled(added)
                    .h(px(36.))
                    .px(px(10.))
                    .rounded(px(6.))
                    .accessibility_label(tr(label, &[("name", &name)]))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.add_online(&device, window, cx);
                    }))
                    .child(t(button)),
            )
    }

    fn render_search(&self, cx: &Context<Self>) -> Div {
        let label = |text| {
            div()
                .text_size(px(TYPE_LABEL))
                .font_medium()
                .text_color(design::text())
                .child(text)
        };
        let owner = t("library:addTraceModal.measurementOwner");
        let field = h_flex()
            .w_full()
            .h(px(36.))
            .px(px(14.))
            .items_center()
            .rounded(px(6.))
            .border_1()
            .border_color(design::input_border())
            .bg(design::field())
            .child(
                Input::new(&self.search)
                    .aria_label(t("library:addTraceModal.headphoneOrBrand"))
                    .disabled(!self.ready)
                    .appearance(false)
                    .bordered(false)
                    .focus_bordered(false)
                    .flex_1()
                    .min_w(px(0.))
                    .h_full()
                    .p(px(0.))
                    .text_size(px(TYPE_BODY))
                    .text_color(design::text()),
            );
        let card = v_flex()
            .w_full()
            .gap(px(8.))
            .p(px(14.))
            .rounded(px(10.))
            .border_1()
            .border_color(design::border_subtle())
            .bg(design::popover())
            .child(label(t("library:addTraceModal.headphoneOrBrand")))
            .child(field);
        match self.models.online.read(cx) {
            Online::Ready(_) => card
                .child(
                    v_flex()
                        .w_full()
                        .mt(px(2.))
                        .gap(px(6.))
                        .child(label(owner.clone()))
                        .child(ui::select(&self.owner, owner, false)),
                )
                .child(small(self.render_status(cx), design::muted()).min_h(px(28.)))
                .child(self.render_results(cx)),
            Online::Cached | Online::Reading { .. } => card.child(small(
                t("library:addTraceModal.loadingIndex"),
                design::muted(),
            )),
            Online::Downloading { progress, .. } => {
                let percent = progress.percent();
                let label = match percent {
                    Some(percent) => tr(
                        "library:addTraceModal.downloadProgress",
                        &[("percent", &format!("{:.0}", percent * 100.0))],
                    ),
                    None => t("library:addTraceModal.downloadingIndex"),
                };
                card.child(small(label.clone(), design::muted())).child(
                    Progress::new("trace-download-bar")
                        .with_size(Size::Size(px(4.)))
                        .value(percent.unwrap_or(0.0) * 100.0)
                        .loading(percent.is_none())
                        .color(design::primary())
                        .accessibility_label(label),
                )
            }
            Online::Missing => {
                let label = t("library:addTraceModal.downloadDatabase");
                card.child(small(
                    t("library:addTraceModal.downloadHelp"),
                    design::muted(),
                ))
                .child(
                    h_flex().child(
                        Button::new("trace-download-database")
                            .secondary()
                            .h(px(36.))
                            .px(px(12.))
                            .rounded(px(6.))
                            .accessibility_label(label.clone())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.models
                                    .online
                                    .update(cx, |online, cx| online.download(cx));
                            }))
                            .child(label),
                    ),
                )
            }
        }
    }

    fn render_file_row(&self, cx: &Context<Self>) -> Div {
        let label = t("library:addTraceModal.importFile");
        let kind = match self.purpose {
            Purpose::Any => t("library:addTraceModal.measurementOrTargetFile"),
            Purpose::Measurement => t("library:tuningPanel.measurement"),
        };
        h_flex()
            .w_full()
            .items_center()
            .gap(px(16.))
            .px(px(14.))
            .py(px(12.))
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
                    .accessibility_label(label.clone())
                    .on_click(cx.listener(|this, _, window, cx| this.import_file(window, cx)))
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(8.))
                            .child(Icon::new(AssetIcon::Upload).with_size(px(16.)))
                            .child(div().text_size(px(TYPE_LABEL)).font_medium().child(label)),
                    ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w(px(0.))
                    .child(small(kind, design::text()))
                    .child(small(t("library:addTraceModal.csvOrTxt"), design::muted())),
            )
    }

    fn render_cache(&self, database: &OnlineDatabase, cx: &Context<Self>) -> Div {
        let title = t("library:addTraceModal.offlineDatabase");
        let count = database.total_count.to_string();
        let toggle = Button::new("trace-cache-toggle")
            .ghost()
            .w_full()
            .h(px(32.))
            .px(px(0.))
            .rounded(px(0.))
            .accessibility_label(title.clone())
            .on_click(cx.listener(|this, _, _, cx| {
                this.show_cache = !this.show_cache;
                cx.notify();
            }))
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap(px(8.))
                    .child(small(title, design::muted()))
                    .child(
                        small(
                            tr("library:addTraceModal.curveCount", &[("count", &count)]),
                            design::muted(),
                        )
                        .flex_1(),
                    )
                    .child(
                        Icon::new(if self.show_cache {
                            AssetIcon::ChevronUp
                        } else {
                            AssetIcon::ChevronDown
                        })
                        .with_size(px(14.))
                        .text_color(design::muted()),
                    ),
            );
        let clear = t("library:addTraceModal.clearCache");
        v_flex()
            .w_full()
            .gap(px(8.))
            .pt(px(8.))
            .border_t_1()
            .border_color(design::border_subtle())
            .child(toggle)
            .when(self.show_cache, |cache| {
                cache
                    .child(small(
                        t("library:addTraceModal.clearCacheHelp"),
                        design::muted(),
                    ))
                    .child(
                        h_flex().child(
                            Button::new("trace-clear-cache")
                                .ghost()
                                .h(px(36.))
                                .px(px(12.))
                                .rounded(px(6.))
                                .accessibility_label(clear.clone())
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.ask_to_clear_cache(window, cx);
                                }))
                                .child(clear),
                        ),
                    )
            })
    }
}

impl Render for AddCurve {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cx = &*cx;
        let description = div()
            .text_size(px(TYPE_LABEL))
            .line_height(relative(1.5))
            .text_color(design::muted())
            .child(t("library:addTraceModal.description"));
        let cache = self
            .database(cx)
            .map(|database| self.render_cache(database, cx));
        design::v_scroll("trace-modal-scroll")
            .max_h(px(560.))
            .child(
                v_flex()
                    .w_full()
                    .gap(px(16.))
                    .px(px(20.))
                    .pb(px(20.))
                    .child(description)
                    .children(self.error.clone().map(ui::error_box))
                    .child(self.render_search(cx))
                    .child(self.render_file_row(cx))
                    .children(cache),
            )
    }
}

/// Two centered lines where results would be.
fn hint(keys: [&str; 2]) -> Div {
    v_flex()
        .w_full()
        .items_center()
        .gap(px(8.))
        .py(px(32.))
        .px(px(16.))
        .children(keys.map(|key| small(t(key), design::muted()).text_center()))
}

/// How a measurement ranks among others of the same headphone.
fn describe_quality(quality: &Quality) -> (String, Hsla) {
    let unusual = quality.agreement > UNUSUAL_AGREEMENT_DB;
    let (prefix, color) = match quality {
        Quality {
            confident: false,
            rank: 1,
            of,
            ..
        } if *of >= MIN_MEASUREMENTS_FOR_PICK => (
            Some("library:addTraceModal.noConsensusPrefix"),
            design::muted(),
        ),
        Quality {
            confident: false, ..
        } => (None, design::muted()),
        Quality { rank: 1, .. } if !unusual => {
            (Some("library:addTraceModal.bestPickPrefix"), design::teal())
        }
        _ if unusual => (
            Some("library:addTraceModal.unusualCurvePrefix"),
            design::orange(),
        ),
        Quality { rank: 2..=3, .. } => {
            (Some("library:addTraceModal.goodPickPrefix"), design::teal())
        }
        _ => (None, design::muted()),
    };
    let (rank, total) = (quality.rank.to_string(), quality.of.to_string());
    let rank = tr(
        "library:addTraceModal.rankOf",
        &[("rank", &rank), ("total", &total)],
    );
    let prefix = prefix.map(t).unwrap_or_default();
    (format!("{prefix}{rank}"), color)
}
