// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! The EQ tab: response graph, preamp and band editor.

use std::cell::Cell;
use std::rc::Rc;

use glacier_app::editor::{Field, round2};
use glacier_core::eq::graph::{
    FREQ_SLIDER_STEPS, MAX_FREQ, MIN_FREQ, Q_SLIDER_STEPS, constrain_freq, db_to_norm,
    filter_type_key, filter_type_options, format_freq_short, freq_to_norm, freq_to_slider,
    keyboard_step_frequency, norm_to_db, norm_to_freq, q_to_slider_range, slider_to_freq,
    slider_to_q_range,
};
use glacier_core::{Filter, FilterType};
use glacier_platform::clock::{Duration, Instant};
use gpui_kit::assets::IconName as AssetIcon;
use gpui_kit::base::{Disableable as _, Selectable as _};
use gpui_kit::component::{
    ActiveTheme, Icon, Sizable as _, StyledExt as _,
    button::{Button, ButtonVariants},
    h_flex,
    input::{Input, InputEvent, InputState},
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
use crate::ui::{self, Choice, Choices, Notice};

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
    collapsed_bands: bool,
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
            collapsed_bands: false,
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
                    let integer_preamp = self
                        .models
                        .doc(cx)
                        .target()
                        .caps
                        .integer_preamp;
                    if integer_preamp
                        && let Some(parsed) = parse_number(&text)
                        && (min..=max).contains(&parsed)
                        && (parsed - parsed.round()).abs() > 1e-6
                    {
                        let rounded = parsed.round().clamp(min, max);
                        let rounded_text = format!("{:.0}", if rounded == 0.0 { 0.0 } else { rounded });
                        Notice::new(
                            crate::ui::NoticeKind::Info,
                            tr("editor:preamp.roundedToWholeDb", &[("value", &rounded_text)]),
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

    fn step_field(&mut self, field: Field, direction: i8, cx: &mut Context<Self>) {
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
        let mono_font = cx.theme().mono_font_family.clone();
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
                    mono_font: mono_font.clone(),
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
            .bottom(px(-12.))
            .right(px(-8.))
            .w(px(260.))
            .h(px(160.))
            .rounded(px(10.))
            .border_1()
            .border_color(design::border_medium())
            .bg(design::card())
            .p(px(8.))
            .shadow_lg()
            .overflow_hidden()
            .child(
                Button::new("floating-graph-preview")
                    .ghost()
                    .size_full()
                    .p(px(0.))
                    .rounded(px(6.))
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
                .rounded(px(6.))
                .border_1()
                .border_color(design::border())
                .bg(design::popover())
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
                        .h(px(36.))
                        .px(px(8.))
                        .rounded(px(6.))
                        .selected(held)
                        .accessibility_label(t("device:compareHold.hold"))
                        .child(
                            div()
                                .text_size(px(TYPE_SMALL))
                                .font_semibold()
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
            .rounded(px(10.))
            .border_1()
            .border_color(design::border())
            .bg(design::card())
            .p(px(16.))
            .pt(px(12.))
            .gap(px(12.))
            .child(
                h_flex()
                    .w_full()
                    .min_h(px(36.))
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

    fn render_preamp_card(&self, cx: &Context<Self>) -> Div {
        let foreground = design::text();
        let (min, max) = self.preamp.range;
        if min == max {
            // DACs without a preamp range show no preamp control (TS parity).
            return div();
        }
        // Normalize negative zero so the readout never shows "-0".
        let gain = self.models.doc(cx).value(Field::Preamp) + 0.0;
        let auto = self.models.doc(cx).auto_preamp;
        let gain_label = t("editor:preamp.gain").to_string();
        v_flex()
            .w_full()
            .flex_shrink_0()
            .rounded(px(10.))
            .border_1()
            .border_color(design::border())
            .bg(design::card())
            .py(px(8.))
            .px(px(8.))
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap(px(16.))
                    .px(px(8.))
                    .child(
                        div()
                            .text_size(px(TYPE_LABEL))
                            .font_semibold()
                            .text_color(foreground)
                            .flex_none()
                            .child(t("editor:preamp.title")),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(4.))
                            .flex_none()
                            .child(self.number_stepper(
                                Field::Preamp,
                                gain_label.clone(),
                                gain,
                                min,
                                max,
                                Some(auto),
                                cx,
                            ))
                            .child(
                                div()
                                    .font_family(cx.theme().mono_font_family.clone())
                                    .text_size(px(TYPE_CAPTION))
                                    .text_color(design::muted())
                                    .child("dB"),
                            ),
                    )
                    .child(
                        self.slider_with_zero(
                            &self.preamp.slider,
                            gain_label,
                            true,
                            ((0.0 - min) / (max - min)) as f32,
                            auto,
                            cx,
                        )
                        .flex_1(),
                    ),
            )
    }

    fn render_bands_card(&self, cx: &Context<Self>) -> Div {
        let colors = GraphColors::from_app(cx);
        let muted = design::muted();
        let foreground = design::text();
        let visible: Vec<usize> = self
            .models
            .doc(cx)
            .peq()
            .filters
            .iter()
            .enumerate()
            .filter_map(|(index, filter)| filter.enabled.then_some(index))
            .collect();
        let total = self.models.doc(cx).peq().filters.len();
        let visible_count = visible.len();
        let empty = visible_count == 0;
        let bands_full = visible_count >= total;
        let full_width_header = self.collapsed_bands || empty;

        let mut chip_row = h_flex().min_w(px(0.)).h_full().items_center().gap(px(4.));
        if !self.collapsed_bands && !empty {
            for index in visible {
                let filter = &self.models.doc(cx).peq().filters[index];
                let active = index == self.models.doc(cx).active_band();
                let band_color = graph::band_color(&colors, index);
                let number = (index + 1).to_string();
                let frequency = filter.freq.to_string();
                let band_label = tr(
                    "editor:bands.bandFrequency",
                    &[("number", &number), ("frequency", &frequency)],
                );
                chip_row = chip_row.child(
                    Button::new(("band-chip", index))
                        .ghost()
                        .selected(active)
                        .toggled(active)
                        .h(px(44.))
                        .min_w(px(52.))
                        .px(px(8.))
                        .py(px(8.))
                        .rounded(px(6.))
                        .accessibility_label(band_label)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.select_band(index, cx);
                        }))
                        .child(
                            v_flex()
                                .items_center()
                                .gap(px(1.))
                                .child(
                                    div()
                                        .text_size(px(TYPE_LABEL))
                                        .font_bold()
                                        .line_height(relative(1.0))
                                        .text_color(band_color)
                                        .child(number),
                                )
                                .child(
                                    div()
                                        .text_size(px(TYPE_CAPTION))
                                        .text_color(if active { foreground } else { muted })
                                        .child(format_freq_short(filter.freq)),
                                ),
                        ),
                );
            }
            if !bands_full {
                let add_label = t("editor:bands.addFilter");
                chip_row = chip_row.child(
                    Button::new("add-band-chip")
                        .ghost()
                        .h(px(44.))
                        .min_w(px(52.))
                        .px(px(8.))
                        .py(px(8.))
                        .rounded(px(6.))
                        .accessibility_label(add_label.clone())
                        .tooltip(add_label)
                        .on_click(cx.listener(|this, _, _, cx| this.add_band(cx)))
                        .child(
                            h_flex()
                                .items_center()
                                .gap(px(4.))
                                .child(
                                    Icon::new(AssetIcon::Plus)
                                        .with_size(px(18.))
                                        .text_color(foreground),
                                )
                                .child(
                                    div()
                                        .text_size(px(TYPE_LABEL))
                                        .text_color(foreground)
                                        .child(t("editor:bands.add")),
                                ),
                        ),
                );
            }
        }

        let header_height = if full_width_header { px(48.) } else { px(60.) };
        let mut header_content = h_flex().items_center().gap(px(12.));
        if full_width_header {
            header_content = header_content.w_full().justify_between();
        }
        let header_content = header_content
            .child(
                h_flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        Icon::new(AssetIcon::SlidersHorizontal)
                            .with_size(px(18.))
                            .text_color(foreground),
                    )
                    .child(
                        div()
                            .text_size(px(TYPE_LABEL))
                            .font_semibold()
                            .text_color(foreground)
                            .child(t("editor:bands.title")),
                    ),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(px(TYPE_SMALL))
                            .text_color(muted)
                            .child(format!("{visible_count}/{total}")),
                    )
                    .child(
                        Icon::new(if self.collapsed_bands {
                            AssetIcon::ChevronDown
                        } else {
                            AssetIcon::ChevronUp
                        })
                        .with_size(px(16.))
                        .text_color(muted),
                    ),
            );
        let mut header_button = Button::new("bands-toggle")
            .ghost()
            .h(header_height)
            .flex_shrink_0()
            .px(px(16.))
            .rounded(px(0.))
            .accessibility_label(t("editor:bands.title"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.collapsed_bands = !this.collapsed_bands;
                cx.notify();
            }))
            .child(header_content);
        if full_width_header {
            header_button = header_button.w_full();
        }

        let mut card = v_flex()
            .w_full()
            .flex_shrink_0()
            .rounded(px(10.))
            .border_1()
            .border_color(design::border())
            .bg(design::card())
            .overflow_hidden();

        if self.collapsed_bands {
            card = card.child(
                h_flex()
                    .w_full()
                    .h(px(48.))
                    .items_center()
                    .child(header_button),
            );
        } else if empty {
            card = card
                .child(
                    h_flex()
                        .w_full()
                        .h(px(48.))
                        .items_center()
                        .child(header_button),
                )
                .child(div().w_full().h(px(1.)).bg(design::border()))
                .child(self.render_bands_empty(cx));
        } else {
            card = card
                .child(
                    h_flex()
                        .w_full()
                        .h(px(60.))
                        .items_center()
                        .child(header_button)
                        .child(
                            div()
                                .id("band-picker-scroll")
                                .test_support()
                                .flex_1()
                                .min_w(px(0.))
                                .h_full()
                                .overflow_x_scrollbar()
                                .child(chip_row.pr(px(16.))),
                        ),
                )
                .child(div().w_full().h(px(1.)).bg(design::border()));
            if let Some(active) = self
                .models
                .doc(cx)
                .peq()
                .filters
                .get(self.models.doc(cx).active_band())
                .filter(|f| f.enabled)
            {
                card = card.child(self.render_band_editor(active, cx));
            }
        }
        card
    }

    fn render_bands_empty(&self, cx: &Context<Self>) -> Div {
        let muted = design::muted();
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
        v_flex()
            .w_full()
            .items_center()
            .gap(px(12.))
            .pt(px(24.))
            .pb(px(24.))
            .px(px(16.))
            .child(
                div()
                    .w_full()
                    .text_center()
                    .text_size(px(TYPE_SMALL))
                    .line_height(relative(1.4))
                    .text_color(muted)
                    .child(t("editor:bands.empty")),
            )
            .child(
                div()
                    .w_full()
                    .text_center()
                    .text_size(px(TYPE_SMALL))
                    .line_height(relative(1.4))
                    .text_color(muted)
                    .child(limit),
            )
            .child(
                Button::new("add-band")
                    .primary()
                    .h(px(36.))
                    .px(px(12.))
                    .rounded(px(6.))
                    .accessibility_label(t("editor:bands.addBand"))
                    .on_click(cx.listener(|this, _, _, cx| this.add_band(cx)))
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(8.))
                            .child(Icon::new(AssetIcon::Plus).with_size(px(18.)))
                            .child(
                                div()
                                    .text_size(px(TYPE_LABEL))
                                    .font_medium()
                                    .child(t("editor:bands.addBand")),
                            ),
                    ),
            )
    }

    fn render_band_editor(&self, active: &Filter, cx: &Context<Self>) -> Div {
        let muted = design::muted();
        let foreground = design::text();
        let number = (self.models.doc(cx).active_band() + 1).to_string();
        let band_title = tr("editor:bands.band", &[("number", &number)]);
        let remove_label = tr("editor:bands.removeBand", &[("number", &number)]);
        let type_label = tr("editor:bands.typeLabel", &[("number", &number)]);
        let type_name = t(filter_type_key(active.filter_type));

        let delete_button = Button::new("remove-band")
            .ghost()
            .h(px(32.))
            .w(px(32.))
            .p(px(0.))
            .rounded(px(6.))
            .accessibility_label(remove_label.clone())
            .tooltip(remove_label)
            .on_click(cx.listener(|this, _, _, cx| this.remove_active_band(cx)))
            .child(
                Icon::new(AssetIcon::Trash)
                    .with_size(px(16.))
                    .text_color(muted),
            );

        v_flex()
            .w_full()
            .pt(px(12.))
            .px(px(16.))
            .pb(px(16.))
            .gap(px(12.))
            .bg(design::card())
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        h_flex()
                            .items_baseline()
                            .gap(px(8.))
                            .child(
                                div()
                                    .text_size(px(TYPE_LABEL))
                                    .font_semibold()
                                    .text_color(foreground)
                                    .child(band_title),
                            )
                            .child(
                                div()
                                    .text_size(px(TYPE_SMALL))
                                    .text_color(muted)
                                    .child(type_name),
                            ),
                    )
                    .child(delete_button),
            )
            .child(
                h_flex()
                    .w_full()
                    .items_start()
                    .gap(px(24.))
                    .child(
                        v_flex()
                            .flex_basis(px(0.))
                            .flex_grow(0.6)
                            .flex_shrink(1.)
                            .min_w(px(140.))
                            .gap(px(6.))
                            .child(
                                div()
                                    .text_size(px(TYPE_SMALL))
                                    .font_medium()
                                    .line_height(relative(1.4))
                                    .text_color(muted)
                                    .child(t("editor:bands.filter")),
                            )
                            .child(ui::select(&self.filter_type, type_label, false)),
                    )
                    .child(self.band_parameter_field(
                        t("editor:bands.frequency").to_string(),
                        Some("Hz"),
                        Field::Frequency,
                        active.freq as f64,
                        MIN_FREQ as f64,
                        MAX_FREQ as f64,
                        &self.frequency.slider,
                        tr("editor:bands.frequencyLabel", &[("number", &number)]).to_string(),
                        false,
                        cx,
                    ))
                    .child({
                        let (min, max) = self.gain.range;
                        self.band_parameter_field(
                            t("editor:bands.gain").to_string(),
                            Some("dB"),
                            Field::Gain,
                            active.gain,
                            min,
                            max,
                            &self.gain.slider,
                            tr("editor:bands.gainLabel", &[("number", &number)]).to_string(),
                            true,
                            cx,
                        )
                    })
                    .child({
                        let (min, max) = self.q.range;
                        self.band_parameter_field(
                            "Q".to_string(),
                            None,
                            Field::Q,
                            active.q,
                            min,
                            max,
                            &self.q.slider,
                            tr("editor:bands.q", &[("number", &number)]).to_string(),
                            false,
                            cx,
                        )
                    }),
            )
    }

    #[allow(clippy::too_many_arguments)]
    fn band_parameter_field(
        &self,
        label: String,
        unit: Option<&'static str>,
        field: Field,
        value: f64,
        min: f64,
        max: f64,
        slider: &Entity<SliderState>,
        slider_label: String,
        zero_mark: bool,
        cx: &Context<Self>,
    ) -> Div {
        let muted = design::muted();
        let number = (self.models.doc(cx).active_band() + 1).to_string();
        let value_label = match field {
            Field::Frequency => tr("editor:bands.frequencyValue", &[("number", &number)]),
            Field::Gain => tr("editor:bands.gainValue", &[("number", &number)]),
            Field::Q => tr("editor:bands.qValue", &[("number", &number)]),
            Field::Preamp => t("editor:preamp.gain"),
        }
        .to_string();
        let mut label_row = h_flex().items_baseline().gap(px(4.)).child(
            div()
                .text_size(px(TYPE_SMALL))
                .font_medium()
                .line_height(relative(1.4))
                .text_color(muted)
                .child(label),
        );
        if let Some(unit) = unit {
            label_row = label_row.child(
                div()
                    .text_size(px(TYPE_SMALL))
                    .font_medium()
                    .line_height(relative(1.4))
                    .text_color(muted)
                    .child(unit),
            );
        }
        v_flex()
            .flex_1()
            .min_w(px(0.))
            .gap(px(6.))
            .child(label_row)
            .child(
                v_flex()
                    .w_full()
                    .gap(px(8.))
                    .child(self.number_stepper(field, value_label, value, min, max, None, cx))
                    .child(self.slider_with_zero(
                        slider,
                        slider_label,
                        zero_mark,
                        if zero_mark && (max - min).abs() > 1e-9 {
                            ((0.0 - min) / (max - min)) as f32
                        } else {
                            0.5
                        },
                        false,
                        cx,
                    )),
            )
    }

    #[allow(clippy::too_many_arguments)]
    fn number_stepper(
        &self,
        field: Field,
        aria_label: String,
        value: f64,
        min: f64,
        max: f64,
        preamp_auto: Option<bool>,
        cx: &Context<Self>,
    ) -> Div {
        // Let the preamp stepper size to fit localized Auto labels (e.g. "Automático")
        // while keeping the numeric value input at a fixed readable width.
        let is_preamp = field == Field::Preamp;
        let auto = preamp_auto == Some(true);
        let muted = design::muted();
        let foreground = design::text();
        let input = &self.field(field).input;
        let step_minus_disabled = value <= min + 1e-9 || auto;
        let step_plus_disabled = value >= max - 1e-9 || auto;
        let minus_opacity = if step_minus_disabled { 0.35 } else { 1.0 };
        let plus_opacity = if step_plus_disabled { 0.35 } else { 1.0 };

        let mut stepper = h_flex()
            .h(px(36.))
            .min_w(px(0.))
            .flex_shrink_0()
            .items_center()
            .p(px(2.))
            .rounded(px(6.))
            .border_1()
            .border_color(design::input_border())
            .bg(design::field())
            .overflow_hidden();
        if is_preamp {
            stepper = stepper.flex_none();
        } else {
            stepper = stepper.flex_1();
        }

        let mut stepper = stepper
            .child(
                Button::new(("step-minus", field as usize))
                    .ghost()
                    .disabled(step_minus_disabled)
                    .h(px(30.))
                    .w(px(30.))
                    .min_w(px(30.))
                    .flex_none()
                    .p(px(0.))
                    .rounded(px(0.))
                    .accessibility_label(tr("shell:number.decrease", &[("label", &aria_label)]))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.step_field(field, -1, cx);
                    }))
                    .child(
                        Icon::new(AssetIcon::Minus)
                            .with_size(px(16.))
                            .text_color(muted)
                            .opacity(minus_opacity),
                    ),
            )
            .child({
                let input_el = Input::new(input)
                    .aria_label(aria_label.clone())
                    .appearance(false)
                    .bordered(false)
                    .focus_bordered(false)
                    .h_full()
                    .px(px(4.))
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_size(px(TYPE_LABEL))
                    .text_color(if auto { muted } else { foreground })
                    .text_align(TextAlign::Center);
                if is_preamp {
                    input_el.w(px(62.)).flex_none()
                } else {
                    input_el.flex_1().min_w(px(0.))
                }
            })
            .child(
                Button::new(("step-plus", field as usize))
                    .ghost()
                    .disabled(step_plus_disabled)
                    .h(px(30.))
                    .w(px(30.))
                    .min_w(px(30.))
                    .flex_none()
                    .p(px(0.))
                    .rounded(px(0.))
                    .accessibility_label(tr("shell:number.increase", &[("label", &aria_label)]))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.step_field(field, 1, cx);
                    }))
                    .child(
                        Icon::new(AssetIcon::Plus)
                            .with_size(px(16.))
                            .text_color(muted)
                            .opacity(plus_opacity),
                    ),
            );
        if let Some(auto_on) = preamp_auto {
            stepper = stepper.child(
                Button::new("preamp-auto")
                    .ghost()
                    .selected(auto_on)
                    .toggled(auto_on)
                    .h(px(30.))
                    .min_w(px(44.))
                    .flex_none()
                    .px(px(10.))
                    .rounded(px(0.))
                    .border_l_1()
                    .border_color(design::border())
                    .accessibility_label(t("editor:preamp.autoPreamp"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.typing = None;
                        this.models.editor.update(cx, |editor, cx| {
                            let auto = editor.document().auto_preamp;
                            editor.set_auto_preamp(!auto, cx);
                        });
                    }))
                    .child(
                        div()
                            .whitespace_nowrap()
                            .text_size(px(TYPE_CAPTION))
                            .font_medium()
                            .child(t("editor:preamp.auto")),
                    ),
            );
        }
        stepper
    }

    fn slider_with_zero(
        &self,
        slider: &Entity<SliderState>,
        label: String,
        zero_mark: bool,
        zero_fraction: f32,
        disabled: bool,
        _cx: &Context<Self>,
    ) -> Div {
        let wrapper = div().relative().w_full().h(px(24.)).child(
            Slider::new(slider)
                .accessibility_label(label)
                .disabled(disabled),
        );
        if zero_mark {
            wrapper.child(
                div()
                    .absolute()
                    .left(relative(zero_fraction))
                    .top(px(7.))
                    .w(px(2.))
                    .h(px(10.))
                    .rounded(px(1.))
                    .bg(design::muted())
                    .opacity(0.55),
            )
        } else {
            wrapper
        }
    }
}

fn is_press_key(keystroke: &Keystroke) -> bool {
    matches!(keystroke.key.as_str(), "space" | "enter")
}

impl Render for EqView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.width = window.viewport_size().width;
        // Plain overflow plus a scrollbar overlay: the graph canvas sizes by
        // percentage and needs a definite parent height.
        let mut pane = v_flex()
            .id("left-pane")
            .flex_1()
            .min_h(px(0.))
            .min_w(px(0.))
            .gap(px(16.))
            .overflow_y_scroll()
            .track_scroll(&self.scroll);
        if self.models.settings(cx).show_graph {
            pane = pane.child(self.render_graph_card(cx));
        }
        pane = pane
            .child(self.render_preamp_card(cx))
            .child(self.render_bands_card(cx))
            .vertical_scrollbar(&self.scroll);
        let preview = self.preview.is_some() && self.is_compact();
        v_flex()
            .relative()
            .size_full()
            .min_h(px(0.))
            .child(pane)
            .when(preview, |view| view.child(self.render_floating_preview(cx)))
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
