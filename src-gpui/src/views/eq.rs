// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! The EQ tab: response graph, preamp and band editor.

use std::cell::Cell;
use std::rc::Rc;

use glacier_app::editor::{Field, round2};
use glacier_core::eq::graph::{
    FREQ_SLIDER_STEPS, Q_SLIDER_STEPS, constrain_freq, db_to_norm, filter_type_key,
    filter_type_options, format_freq_short, freq_to_norm, freq_to_slider, keyboard_step_frequency,
    norm_to_db, norm_to_freq, q_to_slider_range, slider_to_freq, slider_to_q_range,
};
use glacier_core::{Filter, FilterType};
use glacier_platform::clock::{Duration, Instant};
use gpui_kit::assets::IconName as AssetIcon;
use gpui_kit::base::Selectable as _;
use gpui_kit::component::{
    StyledExt as _,
    button::{Button, ButtonVariants},
    h_flex,
    input::{Input, InputEvent, InputState, MoveDown, MoveUp},
    scroll::ScrollableElement as _,
    select::SelectEvent,
    slider::{Slider, SliderEvent, SliderState},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::curves_panel::{self, CurvesPanel};
use crate::design::{self, TYPE_CAPTION, TYPE_LABEL, TYPE_SMALL};
use crate::graph::{self, GraphColors, GraphScene};
use crate::i18n::{t, tr};
use crate::models::Models;
use crate::ui::{self, Choice, Choices, Notice, NoticeKind};

const DRAG_THRESHOLD_PX: f32 = 4.0;
/// Wheel ticks closer together than this are one gesture, so one undo step.
const WHEEL_GESTURE: Duration = Duration::from_millis(250);
const PREVIEW_TIME: Duration = Duration::from_millis(1_500);

/// Dragging a band in the graph. Shift switches between moving and changing Q,
/// each measured from where that mode began.
struct Drag {
    pressed_at: Point<Pixels>,
    from: Point<Pixels>,
    base: Filter,
    shift: bool,
    moving: bool,
}

struct FieldWidgets {
    input: Entity<InputState>,
    slider: Entity<SliderState>,
    /// The slider's limits, in the field's own unit.
    range: (f64, f64),
    _events: [Subscription; 2],
}

pub struct EqView {
    models: Models,
    frequency: FieldWidgets,
    gain: FieldWidgets,
    q: FieldWidgets,
    preamp: FieldWidgets,
    filter_type: Entity<Choices<FilterType>>,
    curves_panel: Entity<CurvesPanel>,
    /// The number being typed. It is not rewritten until typing ends.
    typing: Option<Field>,
    sliding: Option<Field>,
    drag: Option<Drag>,
    last_wheel: Option<(usize, Instant)>,
    hover: Option<(usize, Point<Pixels>)>,
    pub(super) graph_bounds: Rc<Cell<Bounds<Pixels>>>,
    graph_focus: FocusHandle,
    compare_focus: FocusHandle,
    scroll: ScrollHandle,
    width: Pixels,
    /// On small windows the graph scrolls away, so edits show it briefly.
    preview: Option<Task<()>>,
    seen_revision: u64,
    _subscriptions: Vec<Subscription>,
}

impl EqView {
    pub fn new(models: Models, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let filter_type = ui::choices(Vec::new(), None, window, cx);
        let subscriptions = vec![
            cx.observe_in(&models.editor, window, |this, _, window, cx| {
                this.sync(window, cx);
                this.show_preview(cx);
                cx.notify();
            }),
            cx.observe(&models.dac, |_, _, cx| cx.notify()),
            cx.observe(&models.curves, |_, _, cx| cx.notify()),
            cx.observe_in(&models.settings, window, |this, _, window, cx| {
                this.sync(window, cx);
                cx.notify();
            }),
            cx.subscribe(&filter_type, |this, _, event: &SelectEvent<_>, cx| {
                if let SelectEvent::Confirm(Some(kind)) = event {
                    let kind = *kind;
                    this.models.editor.update(cx, |editor, cx| {
                        editor.edit(cx, |doc| doc.set_filter_type(kind))
                    });
                }
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                // Losing the window mid-hold must not leave the DAC bypassed.
                if !window.is_window_active() {
                    this.models.dac.update(cx, |dac, cx| dac.end_compare(cx));
                }
            }),
        ];
        let mut view = Self {
            frequency: Self::widgets(Field::Frequency, &models, window, cx),
            gain: Self::widgets(Field::Gain, &models, window, cx),
            q: Self::widgets(Field::Q, &models, window, cx),
            preamp: Self::widgets(Field::Preamp, &models, window, cx),
            filter_type,
            curves_panel: cx.new(|cx| CurvesPanel::new(models.clone(), window, cx)),
            typing: None,
            sliding: None,
            drag: None,
            last_wheel: None,
            hover: None,
            graph_bounds: Rc::default(),
            graph_focus: cx.focus_handle().tab_stop(true),
            compare_focus: cx.focus_handle().tab_stop(true),
            scroll: ScrollHandle::new(),
            width: window.viewport_size().width,
            preview: None,
            seen_revision: models.doc(cx).revision(),
            models,
            _subscriptions: subscriptions,
        };
        view.sync(window, cx);
        view
    }

    fn widgets(
        field: Field,
        models: &Models,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> FieldWidgets {
        let range = models.doc(cx).target().range(field);
        let input = cx.new(|cx| InputState::new(window, cx));
        let slider = cx.new(|_| {
            let (min, max, step) = match field {
                Field::Frequency => (0.0, FREQ_SLIDER_STEPS, 1.0),
                Field::Q => (0.0, Q_SLIDER_STEPS, 1.0),
                Field::Gain => (range.0 as f32, range.1 as f32, 0.1),
                Field::Preamp => (range.0 as f32, range.1 as f32, 0.05),
            };
            SliderState::new().min(min).max(max).step(step)
        });
        let events = [
            cx.subscribe_in(&input, window, move |this, _, event, window, cx| {
                this.on_input(field, event, window, cx);
            }),
            cx.subscribe_in(&slider, window, move |this, _, event, _, cx| {
                this.on_slider(field, event, cx);
            }),
        ];
        FieldWidgets {
            input,
            slider,
            range,
            _events: events,
        }
    }

    fn field(&self, field: Field) -> &FieldWidgets {
        match field {
            Field::Frequency => &self.frequency,
            Field::Gain => &self.gain,
            Field::Q => &self.q,
            Field::Preamp => &self.preamp,
        }
    }

    fn field_mut(&mut self, field: Field) -> &mut FieldWidgets {
        match field {
            Field::Frequency => &mut self.frequency,
            Field::Gain => &mut self.gain,
            Field::Q => &mut self.q,
            Field::Preamp => &mut self.preamp,
        }
    }

    /// Shows the document in the inputs, except where the user is typing.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for field in Field::ALL {
            let doc = self.models.doc(cx);
            // Slider limits are fixed at creation; another DAC needs new ones.
            if doc.target().range(field) != self.field(field).range {
                *self.field_mut(field) = Self::widgets(field, &self.models.clone(), window, cx);
            }
            let doc = self.models.doc(cx);
            let value = doc.value(field) + 0.0;
            let (min, max) = self.field(field).range;
            let (text, position) = match field {
                Field::Frequency => (value.to_string(), freq_to_slider(value as u16)),
                Field::Q => (format!("{value:.2}"), q_to_slider_range(value, min, max)),
                Field::Gain | Field::Preamp => (format!("{value:.2}"), value as f32),
            };
            let widgets = self.field(field);
            if self.typing != Some(field) && widgets.input.read(cx).value() != text {
                widgets
                    .input
                    .update(cx, |input, cx| input.set_value(text, window, cx));
            }
            if self.sliding != Some(field) {
                widgets
                    .slider
                    .update(cx, |slider, cx| slider.set_value(position, window, cx));
            }
        }
        let doc = self.models.doc(cx);
        let kinds = doc.target().caps.supported_filter_types;
        let items = kinds
            .iter()
            .map(|kind| Choice::new(t(filter_type_key(*kind)), *kind))
            .collect();
        let selected = doc.active_filter().filter_type;
        ui::set_choices(&self.filter_type, items, Some(&selected), window, cx);
    }

    #[cfg(test)]
    pub(crate) fn scroll_curves_popup(&self, bottom: bool, cx: &mut App) {
        self.curves_panel.update(cx, |panel, _| {
            if bottom {
                panel.scroll_popup_to_bottom();
            } else {
                panel.scroll_popup_to_top();
            }
        });
    }

    fn is_compact(&self) -> bool {
        super::is_compact(self.width)
    }

    fn snaps(&self, cx: &App) -> bool {
        self.models.settings(cx).get().snap_to_iso_frequencies
    }

    // ── Numbers and sliders ───────────────────────────────────────────────

    fn on_input(
        &mut self,
        field: Field,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Focus => {}
            InputEvent::Change => {
                let text = self.field(field).input.read(cx).value();
                let (min, max) = self.field(field).range;
                let Some(value) = parse_number(&text).filter(|v| (min..=max).contains(v)) else {
                    return;
                };
                let first = self.typing.replace(field) != Some(field);
                self.models.editor.update(cx, |editor, cx| {
                    if first {
                        editor.checkpoint();
                    }
                    let differs = (editor.document().value(field) - value).abs() > 1e-9;
                    // Typing a preamp takes over from the automatic one.
                    if field == Field::Preamp && differs && editor.document().auto_preamp {
                        editor.set_auto_preamp(false, cx);
                    }
                    editor.edit(cx, |doc| doc.set(field, value));
                });
            }
            InputEvent::Blur | InputEvent::PressEnter { .. } => {
                if field == Field::Preamp && self.typing == Some(Field::Preamp) {
                    let text = self.field(field).input.read(cx).value();
                    let (min, max) = self.field(field).range;
                    let integer_preamp = self.models.doc(cx).target().caps.integer_preamp;
                    if integer_preamp
                        && let Some(parsed) = parse_number(&text)
                        && (min..=max).contains(&parsed)
                        && (parsed - parsed.round()).abs() > 1e-6
                    {
                        let rounded = parsed.round().clamp(min, max);
                        let rounded_text =
                            format!("{:.0}", if rounded == 0.0 { 0.0 } else { rounded });
                        Notice::new(
                            NoticeKind::Info,
                            tr(
                                "editor:preamp.roundedToWholeDb",
                                &[("value", &rounded_text)],
                            ),
                        )
                        .show(window, cx);
                    }
                }
                self.typing = None;
                self.sync(window, cx);
                cx.notify();
            }
        }
    }

    fn on_slider(&mut self, field: Field, event: &SliderEvent, cx: &mut Context<Self>) {
        let SliderEvent::Change(position) = event else {
            self.sliding = None;
            return;
        };
        let position = position.start();
        let (min, max) = self.field(field).range;
        let value = match field {
            Field::Frequency => {
                let freq = f64::from(slider_to_freq(position));
                f64::from(constrain_freq(freq, self.snaps(cx)))
            }
            Field::Q => slider_to_q_range(position, min, max),
            Field::Gain => round2((f64::from(position) * 10.0).round() / 10.0),
            Field::Preamp => round2((f64::from(position) / 0.05).round() * 0.05),
        };
        let first = self.sliding.replace(field) != Some(field);
        self.models.editor.update(cx, |editor, cx| {
            if first {
                editor.checkpoint();
            }
            editor.edit(cx, |doc| doc.set(field, value));
        });
    }

    /// Moves a value one step, even while it is being typed.
    fn step_field(&mut self, field: Field, direction: i8, cx: &mut Context<Self>) {
        self.typing = None;
        let value = self
            .models
            .doc(cx)
            .stepped(field, direction, self.snaps(cx));
        self.set_once(field, value, cx);
    }

    /// Sets one value as its own undo step.
    fn set_once(&mut self, field: Field, value: f64, cx: &mut Context<Self>) {
        self.models.editor.update(cx, |editor, cx| {
            editor.checkpoint();
            editor.edit(cx, |doc| doc.set(field, value));
        });
    }

    fn select_band(&mut self, index: usize, cx: &mut Context<Self>) {
        self.typing = None;
        self.models.editor.update(cx, |editor, cx| {
            editor.edit(cx, |doc| doc.select_band(index));
        });
    }

    fn add_band(&mut self, cx: &mut Context<Self>) {
        self.typing = None;
        self.models
            .editor
            .update(cx, |editor, cx| editor.edit(cx, |doc| doc.add_band()));
    }

    fn remove_active_band(&mut self, cx: &mut Context<Self>) {
        self.typing = None;
        self.models.editor.update(cx, |editor, cx| {
            editor.edit(cx, |doc| doc.remove_active_band());
        });
    }

    // ── Graph ─────────────────────────────────────────────────────────────

    fn band_at(&self, position: Point<Pixels>, cx: &App) -> Option<usize> {
        graph::hit_test_band(position, self.graph_bounds.get(), self.models.doc(cx).peq())
    }

    fn on_graph_press(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.graph_focus, cx);
        if self.models.editor.read(cx).is_locked() {
            return;
        }
        let Some(index) = self.band_at(event.position, cx) else {
            return;
        };
        self.select_band(index, cx);
        self.drag = Some(Drag {
            pressed_at: event.position,
            from: event.position,
            base: self.models.doc(cx).active_filter().clone(),
            shift: event.modifiers.shift,
            moving: false,
        });
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if self.drag.is_some() && event.pressed_button != Some(MouseButton::Left) {
            self.drag = None;
        }
        if self.drag.is_some() {
            return self.on_drag(event, cx);
        }
        let hover = self
            .graph_bounds
            .get()
            .contains(&event.position)
            .then(|| self.band_at(event.position, cx))
            .flatten()
            .map(|index| (index, event.position));
        if hover != self.hover {
            self.hover = hover;
            cx.notify();
        }
    }

    fn on_drag(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(drag) = &mut self.drag else {
            return;
        };
        if !drag.moving {
            let offset = event.position - drag.pressed_at;
            if offset.x.as_f32().hypot(offset.y.as_f32()) < DRAG_THRESHOLD_PX {
                return;
            }
            drag.moving = true;
            // The inspector shows the values while they change.
            self.hover = None;
            self.models
                .editor
                .update(cx, |editor, _| editor.checkpoint());
        }
        if event.modifiers.shift != drag.shift {
            drag.shift = event.modifiers.shift;
            drag.from = event.position;
            drag.base = self.models.doc(cx).active_filter().clone();
            return;
        }
        let bounds = self.graph_bounds.get();
        let (width, height) = (bounds.size.width.as_f32(), bounds.size.height.as_f32());
        if width <= 0.0 || height <= 0.0 {
            return;
        }
        let offset = event.position - drag.from;
        let (dx, dy) = (offset.x.as_f32(), offset.y.as_f32());
        let base = drag.base.clone();
        let shift = drag.shift;
        let snap = self.snaps(cx);
        self.models.editor.update(cx, |editor, cx| {
            editor.edit(cx, |doc| {
                if shift {
                    let q = base.q * 2_f64.powf(f64::from(-dy) / 100.0);
                    return doc.set(Field::Q, round2(q));
                }
                let x = width * freq_to_norm(f32::from(base.freq)) + dx;
                let freq = constrain_freq(f64::from(norm_to_freq(x / width)), snap);
                let y = height * db_to_norm(base.gain as f32) + dy;
                let gain = round2(f64::from(norm_to_db(y / height)));
                let moved = doc.set(Field::Frequency, f64::from(freq));
                doc.set(Field::Gain, gain) || moved
            });
        });
    }

    fn on_graph_scroll(
        &mut self,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.models.editor.read(cx).is_locked() {
            return;
        }
        let Some(index) = self.band_at(event.position, cx) else {
            return;
        };
        let (dx, dy) = match &event.delta {
            ScrollDelta::Pixels(delta) => (delta.x.as_f32(), delta.y.as_f32()),
            ScrollDelta::Lines(delta) => (delta.x, delta.y),
        };
        let delta = if dy != 0.0 { dy } else { dx };
        if delta == 0.0 {
            return;
        }
        window.prevent_default();
        cx.stop_propagation();
        self.select_band(index, cx);
        let now = Instant::now();
        let same_gesture = self.last_wheel.is_some_and(|(last_index, last_time)| {
            last_index == index && now.duration_since(last_time) < WHEEL_GESTURE
        });
        self.last_wheel = Some((index, now));
        let direction = f64::from(delta.signum());
        let shift = event.modifiers.shift;
        self.models.editor.update(cx, |editor, cx| {
            if !same_gesture {
                editor.checkpoint();
            }
            editor.edit(cx, |doc| {
                if shift {
                    let q = doc.value(Field::Q) * 2_f64.powf(direction / 12.0);
                    doc.set(Field::Q, round2(q))
                } else {
                    let gain = doc.value(Field::Gain) + direction * 0.1;
                    doc.set(Field::Gain, round2(gain))
                }
            });
        });
    }

    fn on_graph_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (field, value, enabled) = {
            let doc = self.models.doc(cx);
            let coarse = if event.keystroke.modifiers.shift {
                1.0
            } else {
                0.1
            };
            let freq = |direction| {
                let next =
                    keyboard_step_frequency(doc.active_filter().freq, direction, self.snaps(cx));
                (Field::Frequency, f64::from(next))
            };
            let gain = |change| (Field::Gain, round2(doc.value(Field::Gain) + change));
            let (field, value) = match event.keystroke.key.as_str() {
                "left" => freq(-1),
                "right" => freq(1),
                "up" => gain(coarse),
                "down" => gain(-coarse),
                _ => return,
            };
            (field, value, doc.active_filter().enabled)
        };
        window.prevent_default();
        cx.stop_propagation();
        if !enabled {
            return;
        }
        // Holding the key down is one gesture.
        if event.is_held {
            self.models.editor.update(cx, |editor, cx| {
                editor.edit(cx, |doc| doc.set(field, value));
            });
        } else {
            self.set_once(field, value, cx);
        }
    }

    fn show_preview(&mut self, cx: &mut Context<Self>) {
        let revision = self.models.doc(cx).revision();
        if std::mem::replace(&mut self.seen_revision, revision) == revision {
            return;
        }
        let settings = self.models.settings(cx);
        let wanted = settings.show_graph && settings.get().floating_graph_preview;
        if !wanted || !self.is_compact() {
            return;
        }
        self.preview = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PREVIEW_TIME).await;
            let _ = this.update(cx, |this, cx| {
                this.preview = None;
                cx.notify();
            });
        }));
    }

    fn graph_canvas(&self, handles: bool, cx: &Context<Self>) -> impl IntoElement {
        let editor = self.models.editor.read(cx);
        let curve = editor.curve().to_vec();
        let band_curves = editor.band_curves().to_vec();
        let peq = editor.document().peq().clone();
        let active_band = if handles {
            editor.document().active_band()
        } else {
            usize::MAX
        };
        let traces = curves_panel::graph_traces(&self.models, cx);
        let colors = GraphColors::from_app(cx);
        let graph_bounds = self.graph_bounds.clone();
        let view = cx.entity().downgrade();
        canvas(
            move |bounds, _, _| {
                if handles {
                    graph_bounds.set(graph::plot_bounds(bounds));
                }
            },
            move |bounds, _, window, cx| {
                let scene = GraphScene {
                    peq: &peq,
                    curve: &curve,
                    band_curves: &band_curves,
                    traces: &traces,
                    active_band,
                    show_handles: handles,
                    colors,
                };
                graph::paint_graph(bounds, scene, window, cx);
                if !handles {
                    return;
                }
                // A drag continues outside the graph, so listen to the window.
                let moved = view.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble {
                        let _ = moved.update(cx, |this, cx| this.on_mouse_move(event, cx));
                    }
                });
                let released = view.clone();
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
                        let _ = released.update(cx, |this, _| this.drag = None);
                    }
                });
            },
        )
        .size_full()
    }

    fn render_floating_preview(&self, cx: &Context<Self>) -> impl IntoElement {
        div()
            .id("floating-graph-preview-wrapper")
            .absolute()
            .top(px(4.))
            .right(px(16.))
            .w(px(260.))
            .h(px(160.))
            .rounded(px(design::CARD_RADIUS))
            .bg(design::popover())
            .p(px(8.))
            .shadow_lg()
            .overflow_hidden()
            .child(
                Button::new("floating-graph-preview")
                    .ghost()
                    .size_full()
                    .p(px(0.))
                    .rounded(px(design::RADIUS))
                    .accessibility_label(t("shell:graph.scroll"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.preview = None;
                        this.scroll.set_offset(point(px(0.), px(0.)));
                        cx.notify();
                    }))
                    .child(self.graph_canvas(false, cx)),
            )
    }

    fn render_graph_area(&self, cx: &Context<Self>) -> impl IntoElement {
        div()
            .id("eq-graph")
            .test_support()
            .role(Role::Group)
            .aria_label(t("editor:graph.description"))
            .track_focus(&self.graph_focus)
            .flex_1()
            .min_h(px(0.))
            .min_w(px(0.))
            .relative()
            .overflow_hidden()
            .child(self.graph_canvas(true, cx))
            .children(self.render_hover(cx))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_graph_press))
            .on_key_down(cx.listener(Self::on_graph_key))
            .on_scroll(cx.listener(Self::on_graph_scroll))
    }

    /// The values of the band under the pointer.
    fn render_hover(&self, cx: &Context<Self>) -> Option<Div> {
        let (index, position) = self.hover?;
        let filter = self.models.doc(cx).peq().filters.get(index)?;
        let bounds = self.graph_bounds.get();
        let value = format!(
            "{} Hz, {:+.1} dB, Q {:.2}",
            filter.freq, filter.gain, filter.q
        );
        let text = tr(
            "editor:graph.bandTooltip",
            &[("number", &(index + 1).to_string()), ("value", &value)],
        );
        let rel_x = position.x - bounds.origin.x + px(12.);
        let rel_y = position.y - bounds.origin.y + px(12.);
        let x = rel_x.min((bounds.size.width - px(288.)).max(px(0.)));
        let y = rel_y.min((bounds.size.height - px(72.)).max(px(0.)));
        Some(
            div()
                .absolute()
                .left(x)
                .top(y)
                .max_w(px(280.))
                .px(px(8.))
                .py(px(4.))
                .rounded(px(design::RADIUS))
                .bg(design::popover())
                .shadow_md()
                .child(
                    div()
                        .text_size(px(TYPE_CAPTION))
                        .line_height(relative(1.4))
                        .text_color(design::text())
                        .child(text),
                ),
        )
    }

    fn render_graph_card(&self, cx: &Context<Self>) -> Div {
        let foreground = design::text();

        let compare_button = self.models.dac(cx).can_compare(cx).then(|| {
            let held = self.models.dac(cx).is_bypassed();
            let release = |this: &mut Self, cx: &mut Context<Self>| {
                this.models.dac.update(cx, |dac, cx| dac.end_compare(cx));
            };
            div()
                .id("compare-hold-wrapper")
                .track_focus(&self.compare_focus)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.models.dac.update(cx, |dac, cx| dac.start_compare(cx));
                    }),
                )
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| release(this, cx)),
                )
                .on_mouse_up_out(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| release(this, cx)),
                )
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                    if is_press_key(&event.keystroke) && !event.is_held {
                        this.models.dac.update(cx, |dac, cx| dac.start_compare(cx));
                    }
                }))
                .on_key_up(cx.listener(move |this, event: &KeyUpEvent, _, cx| {
                    if is_press_key(&event.keystroke) {
                        release(this, cx);
                    }
                }))
                .child(
                    Button::new("compare-hold")
                        .ghost()
                        .h(px(design::CONTROL))
                        .px(px(10.))
                        .rounded(px(design::RADIUS))
                        .selected(held)
                        .accessibility_label(t("device:compareHold.hold"))
                        .child(
                            div()
                                .text_size(px(TYPE_LABEL))
                                .font_medium()
                                .text_color(foreground)
                                .child(if held {
                                    t("device:compareHold.off")
                                } else {
                                    t("device:compareHold.label")
                                }),
                        ),
                )
        });
        let toolbar = h_flex()
            .relative()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .children(compare_button)
            .child(self.curves_panel.clone());

        let mut card = v_flex()
            .flex_1()
            .min_h(px(280.))
            .min_w(px(0.))
            .w_full()
            .relative()
            .gap(px(8.))
            .child(
                h_flex()
                    .w_full()
                    .min_h(px(design::CONTROL))
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(curves_panel::legend(&self.models, "graph-legend", cx))
                    .child(toolbar),
            );
        if self.models.editor.read(cx).curve_failed() {
            card = card.child(
                div()
                    .text_size(px(TYPE_SMALL))
                    .text_color(design::error())
                    .child(t("editor:graph.invalidShelfSlope")),
            );
        }
        card.child(self.render_graph_area(cx))
    }

    /// The gain before all bands. DACs without one show nothing.
    fn render_preamp(&self, cx: &Context<Self>) -> Option<Div> {
        let (min, max) = self.preamp.range;
        if min == max {
            return None;
        }
        let auto = self.models.doc(cx).auto_preamp;
        let toggle = ui::button("preamp-auto", t("editor:preamp.auto"))
            .ghost()
            .selected(auto)
            .toggled(auto)
            .h(px(28.))
            .px(px(8.))
            .accessibility_label(t("editor:preamp.autoPreamp"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.typing = None;
                this.models.editor.update(cx, |editor, cx| {
                    let auto = editor.document().auto_preamp;
                    editor.set_auto_preamp(!auto, cx);
                });
            }));
        let gain = t("editor:preamp.gain");
        Some(
            h_flex()
                .w_full()
                .items_center()
                .gap(px(4.))
                .child(
                    self.parameter(
                        Field::Preamp,
                        t("editor:preamp.title"),
                        gain.clone(),
                        gain,
                        auto,
                        cx,
                    )
                    .flex_1()
                    .min_w(px(0.)),
                )
                .child(toggle),
        )
    }

    fn enabled_bands<'a>(&self, cx: &'a App) -> impl Iterator<Item = (usize, &'a Filter)> {
        let filters = self.models.doc(cx).peq().filters.iter().enumerate();
        filters.filter(|(_, filter)| filter.enabled)
    }

    fn render_bands_header(&self, cx: &Context<Self>) -> Div {
        let total = self.models.doc(cx).peq().filters.len();
        let count = self.enabled_bands(cx).count();
        let add = (count > 0 && count < total).then(|| {
            let label = t("editor:bands.addFilter");
            ui::icon_button("add-band-chip", AssetIcon::Plus, label)
                .on_click(cx.listener(|this, _, _, cx| this.add_band(cx)))
        });
        h_flex()
            .w_full()
            .h(px(design::CONTROL))
            .flex_none()
            .items_center()
            .gap(px(8.))
            .child(ui::heading(t("editor:bands.title")))
            .child(
                ui::small(format!("{count}/{total}"), design::muted())
                    .font_features(design::tabular()),
            )
            .child(div().flex_1())
            .children(add)
    }

    /// A button that selects a band, around what the layout shows of it.
    fn band_button(&self, index: usize, filter: &Filter, cx: &Context<Self>) -> Button {
        let active = index == self.models.doc(cx).active_band();
        let label = tr(
            "editor:bands.bandFrequency",
            &[
                ("number", &(index + 1).to_string()),
                ("frequency", &filter.freq.to_string()),
            ],
        );
        Button::new(("band-chip", index))
            .ghost()
            .selected(active)
            .toggled(active)
            .rounded(px(design::RADIUS))
            .accessibility_label(label)
            .on_click(cx.listener(move |this, _, _, cx| this.select_band(index, cx)))
    }

    /// All bands with their values, one per line.
    fn render_band_list(&self, cx: &Context<Self>) -> impl IntoElement {
        let colors = GraphColors::from_app(cx);
        let rows = self.enabled_bands(cx).map(|(index, filter)| {
            let active = index == self.models.doc(cx).active_band();
            let color = if active {
                design::text()
            } else {
                design::muted()
            };
            let value = |width: f32, text: String| {
                div()
                    .w(px(width))
                    .flex_none()
                    .text_align(TextAlign::Right)
                    .child(text)
            };
            self.band_button(index, filter, cx)
                .w_full()
                .h(px(30.))
                .px(px(8.))
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .text_size(px(TYPE_SMALL))
                        .font_features(design::tabular())
                        .text_color(color)
                        .child(
                            div()
                                .w(px(24.))
                                .flex_none()
                                .font_semibold()
                                .text_color(graph::band_color(&colors, index))
                                .child((index + 1).to_string()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(t(filter_type_key(filter.filter_type))),
                        )
                        .child(value(60., format!("{} Hz", filter.freq)))
                        .child(value(
                            66.,
                            format!("{:+.1} dB", filter.gain + 0.0).replace('-', "\u{2212}"),
                        ))
                        .child(value(54., format!("Q {:.2}", filter.q))),
                )
        });
        design::v_scroll("band-list")
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .gap(px(2.))
            .children(rows)
    }

    /// All bands side by side, for windows without room for a list.
    fn render_band_chips(&self, cx: &Context<Self>) -> impl IntoElement {
        let colors = GraphColors::from_app(cx);
        let chips = self.enabled_bands(cx).map(|(index, filter)| {
            let active = index == self.models.doc(cx).active_band();
            self.band_button(index, filter, cx)
                .h(px(44.))
                .min_w(px(52.))
                .px(px(8.))
                .child(
                    v_flex()
                        .items_center()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(TYPE_LABEL))
                                .font_semibold()
                                .line_height(relative(1.1))
                                .text_color(graph::band_color(&colors, index))
                                .child((index + 1).to_string()),
                        )
                        .child(
                            div()
                                .text_size(px(TYPE_CAPTION))
                                .line_height(relative(1.2))
                                .text_color(if active {
                                    design::text()
                                } else {
                                    design::muted()
                                })
                                .child(format_freq_short(filter.freq)),
                        ),
                )
        });
        div()
            .id("band-picker-scroll")
            .test_support()
            .w_full()
            .min_w(px(0.))
            .h(px(52.))
            .flex_none()
            .overflow_x_scrollbar()
            .child(h_flex().h_full().gap(px(4.)).children(chips))
    }

    fn render_no_bands(&self, cx: &Context<Self>) -> Div {
        let count = self.models.doc(cx).peq().filters.len().to_string();
        let types = filter_type_options()
            .into_iter()
            .map(|kind| tr(filter_type_key(kind), &[]))
            .collect::<Vec<_>>()
            .join(", ");
        let limit = tr(
            "editor:bands.limit",
            &[("count", &count), ("types", &types)],
        );
        ui::empty_state(AssetIcon::SlidersHorizontal, t("editor:bands.empty"))
            .py(px(24.))
            .child(
                ui::labeled_button("add-band", AssetIcon::Plus, t("editor:bands.addBand"))
                    .secondary()
                    .tooltip(limit)
                    .on_click(cx.listener(|this, _, _, cx| this.add_band(cx))),
            )
    }

    /// The controls of the selected band.
    fn render_band_editor(&self, cx: &Context<Self>) -> Option<Div> {
        let doc = self.models.doc(cx);
        let index = doc.active_band();
        doc.peq().filters.get(index).filter(|band| band.enabled)?;
        let number = (index + 1).to_string();
        let named = |key| tr(key, &[("number", &number)]);
        let remove = named("editor:bands.removeBand");
        let color = graph::band_color(&GraphColors::from_app(cx), index);
        let header = h_flex()
            .w_full()
            .h(px(design::CONTROL))
            .items_center()
            .gap(px(8.))
            .child(div().size(px(8.)).rounded_full().bg(color))
            .child(ui::heading(named("editor:bands.band")).flex_1())
            .child(
                ui::icon_button("remove-band", AssetIcon::Trash, remove)
                    .on_click(cx.listener(|this, _, _, cx| this.remove_active_band(cx))),
            );
        let kind = h_flex()
            .w_full()
            .h(px(design::CONTROL))
            .items_center()
            .gap(px(12.))
            .child(parameter_label(t("editor:bands.filter")))
            .child(div().flex_1().min_w(px(0.)).child(
                ui::select(&self.filter_type, named("editor:bands.typeLabel"), false).h(px(28.)),
            ));
        Some(
            v_flex()
                .w_full()
                .flex_none()
                .gap(px(4.))
                .child(header)
                .child(kind)
                .child(self.parameter(
                    Field::Frequency,
                    t("editor:bands.frequency"),
                    named("editor:bands.frequencyValue"),
                    named("editor:bands.frequencyLabel"),
                    false,
                    cx,
                ))
                .child(self.parameter(
                    Field::Gain,
                    t("editor:bands.gain"),
                    named("editor:bands.gainValue"),
                    named("editor:bands.gainLabel"),
                    false,
                    cx,
                ))
                .child(self.parameter(
                    Field::Q,
                    "Q".into(),
                    named("editor:bands.qValue"),
                    named("editor:bands.q"),
                    false,
                    cx,
                )),
        )
    }

    /// One line per value: its name, a slider, and the number itself. The up
    /// and down keys step the number.
    fn parameter(
        &self,
        field: Field,
        label: SharedString,
        value_label: SharedString,
        slider_label: SharedString,
        disabled: bool,
        cx: &Context<Self>,
    ) -> Div {
        let FieldWidgets {
            input,
            slider,
            range: (min, max),
            ..
        } = self.field(field);
        let unit = match field {
            Field::Frequency => Some("Hz"),
            Field::Gain | Field::Preamp => Some("dB"),
            Field::Q => None,
        };
        let zero = matches!(field, Field::Gain | Field::Preamp)
            .then(|| ((0.0 - min) / (max - min)) as f32);
        let number = Input::new(input)
            .aria_label(value_label)
            .disabled(disabled)
            .appearance(false)
            .bordered(false)
            .focus_bordered(false)
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .p(px(0.))
            .text_size(px(TYPE_SMALL))
            .text_color(if disabled {
                design::muted()
            } else {
                design::text()
            })
            .text_align(TextAlign::Right);
        let value = h_flex()
            .w(px(80.))
            .h(px(28.))
            .flex_none()
            .items_center()
            .gap(px(4.))
            .px(px(8.))
            .rounded(px(design::RADIUS))
            .bg(design::field())
            .font_features(design::tabular())
            .capture_action(cx.listener(move |this, _: &MoveUp, _, cx| {
                cx.stop_propagation();
                this.step_field(field, 1, cx);
            }))
            .capture_action(cx.listener(move |this, _: &MoveDown, _, cx| {
                cx.stop_propagation();
                this.step_field(field, -1, cx);
            }))
            .child(number)
            .children(unit.map(|unit| ui::small(unit, design::muted())));
        h_flex()
            .w_full()
            .h(px(design::CONTROL))
            .items_center()
            .gap(px(12.))
            .child(parameter_label(label))
            .child(
                self.slider_with_zero(slider, slider_label, zero, disabled)
                    .flex_1()
                    .min_w(px(0.)),
            )
            .child(value)
    }

    /// A slider, with a mark where its value is zero.
    fn slider_with_zero(
        &self,
        slider: &Entity<SliderState>,
        label: SharedString,
        zero: Option<f32>,
        disabled: bool,
    ) -> Div {
        let mark = zero.map(|fraction| {
            div()
                .absolute()
                .left(relative(fraction))
                .top(px(7.))
                .w(px(2.))
                .h(px(10.))
                .rounded(px(1.))
                .bg(design::muted())
                .opacity(0.55)
        });
        div()
            .relative()
            .h(px(24.))
            .child(
                Slider::new(slider)
                    .accessibility_label(label)
                    .disabled(disabled),
            )
            .children(mark)
    }

    fn render_inspector(&self, stacked: bool, cx: &Context<Self>) -> impl IntoElement {
        let section = || v_flex().w_full().flex_none().px(px(16.));
        let divider = || div().w_full().h(px(1.)).flex_none().bg(design::border());
        let empty = self.enabled_bands(cx).next().is_none();
        let bands = v_flex()
            .w_full()
            .px(px(16.))
            .pt(px(10.))
            .pb(px(8.))
            .gap(px(4.))
            .when(!stacked, |bands| bands.flex_1().min_h(px(0.)))
            .child(self.render_bands_header(cx));
        let bands = match (empty, stacked) {
            (true, _) => bands.child(self.render_no_bands(cx)),
            (false, true) => bands.child(self.render_band_chips(cx)),
            (false, false) => bands.child(self.render_band_list(cx)),
        };
        super::inspector("eq-inspector", stacked)
            .child(bands)
            .children(self.render_band_editor(cx).map(|editor| {
                div()
                    .child(divider())
                    .child(section().py(px(8.)).child(editor))
            }))
            .children(self.render_preamp(cx).map(|preamp| {
                div()
                    .child(divider())
                    .child(section().py(px(10.)).child(preamp))
            }))
    }
}

fn parameter_label(text: SharedString) -> Div {
    ui::small(text, design::muted())
        .w(px(68.))
        .flex_none()
        .whitespace_nowrap()
        .text_ellipsis()
}

fn is_press_key(keystroke: &Keystroke) -> bool {
    matches!(keystroke.key.as_str(), "space" | "enter")
}

impl Render for EqView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.width = window.viewport_size().width;
        let graph = self
            .models
            .settings(cx)
            .show_graph
            .then(|| self.render_graph_card(cx));
        if !super::is_stacked(self.width) {
            return h_flex()
                .size_full()
                .min_h(px(0.))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w(px(0.))
                        .h_full()
                        .pl(px(20.))
                        .pr(px(20.))
                        .pb(px(12.))
                        .children(graph),
                )
                .child(self.render_inspector(false, cx))
                .into_any_element();
        }
        // Plain overflow plus a scrollbar overlay: the graph canvas sizes by
        // percentage and needs a definite parent height.
        let pane = v_flex()
            .id("left-pane")
            .flex_1()
            .min_h(px(0.))
            .min_w(px(0.))
            .gap(px(12.))
            .px(px(16.))
            .pb(px(16.))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .children(graph)
            .child(self.render_inspector(true, cx))
            .vertical_scrollbar(&self.scroll);
        // Only once the graph itself has scrolled away.
        let preview =
            self.preview.is_some() && self.is_compact() && self.scroll.offset().y < px(-120.);
        v_flex()
            .relative()
            .size_full()
            .min_h(px(0.))
            .child(pane)
            .when(preview, |view| view.child(self.render_floating_preview(cx)))
            .into_any_element()
    }
}

/// Accepts a decimal comma as well as a point.
fn parse_number(text: &str) -> Option<f64> {
    let value: f64 = text.trim().replace(',', ".").parse().ok()?;
    value.is_finite().then_some(value)
}

#[cfg(test)]
mod tests {
    use super::parse_number;

    #[test]
    fn numbers_may_use_a_decimal_comma() {
        assert_eq!(parse_number(" -3,5 "), Some(-3.5));
        assert_eq!(parse_number("1000"), Some(1000.0));
        for invalid in ["", "-", "1,000.5", "abc", "inf", "NaN"] {
            assert_eq!(parse_number(invalid), None, "{invalid:?}");
        }
    }
}
