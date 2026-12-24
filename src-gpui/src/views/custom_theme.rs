// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Custom theme editor controls and HSV/RGB/HSL color picker dialog.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::assets::IconName as AssetIcon;
use gpui_kit::base::Selectable as _;
use gpui_kit::component::{
    Icon, Sizable as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{InputEvent, InputState},
    select::SelectEvent,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use glacier_app::settings::AppSettings;

use crate::custom_theme::{self, ColorFormat, ColorRole, CustomTheme, HsvColor, QUICK_PALETTES};
use crate::design;
use crate::i18n::{t, tr};
use crate::models::Models;
use crate::theme;
use crate::ui::{self, Choice, Choices};

fn role_title_key(role: ColorRole) -> &'static str {
    match role {
        ColorRole::Accent => "settings:customTheme.accent",
        ColorRole::Background => "settings:customTheme.background",
        ColorRole::Foreground => "settings:customTheme.foreground",
    }
}

fn role_desc_key(role: ColorRole) -> &'static str {
    match role {
        ColorRole::Accent => "settings:customTheme.accentDescription",
        ColorRole::Background => "settings:customTheme.backgroundDescription",
        ColorRole::Foreground => "settings:customTheme.foregroundDescription",
    }
}

fn hex_color(hex: &str) -> Hsla {
    rgba(custom_theme::hex_to_rgba_u32(hex, 0xff)).into()
}

/// A color to pick. The faint edge keeps it visible on a surface of its color.
fn swatch(id: impl Into<ElementId>, hex: &str, label: SharedString) -> Button {
    Button::new(id)
        .ghost()
        .p(px(0.))
        .rounded(px(6.))
        .bg(hex_color(hex))
        .border_1()
        .border_color(design::foreground().opacity(0.12))
        .accessibility_label(label.clone())
        .tooltip(label)
}

fn saved_or_captured(settings: &AppSettings) -> CustomTheme {
    custom_theme::read_from_settings(settings)
        .unwrap_or_else(|| custom_theme::capture_from_palette(&design::palette()))
}

fn save_theme(models: &Models, next: &CustomTheme, cx: &mut App) {
    models.settings.update(cx, |settings, cx| {
        settings.change(cx, |saved| {
            saved.theme = theme::THEME_PREFERENCE_CUSTOM.to_string();
            custom_theme::write_to_settings(saved, next);
        });
    });
}

fn paint_sv_plane(
    bounds: Bounds<Pixels>,
    hue: f64,
    saturation: f64,
    brightness: f64,
    window: &mut Window,
) {
    let pure_hex = custom_theme::hsv_to_hex(HsvColor {
        hue,
        saturation: 1.0,
        brightness: 1.0,
    });
    let pure_color: Hsla = rgba(custom_theme::hex_to_rgba_u32(&pure_hex, 0xff)).into();
    let radius_box = px(8.);

    window.paint_quad(quad(
        bounds,
        radius_box,
        linear_gradient(
            90.0,
            linear_color_stop(rgb(0xffffff), 0.0),
            linear_color_stop(pure_color, 1.0),
        ),
        px(0.),
        transparent_black(),
        Default::default(),
    ));
    window.paint_quad(quad(
        bounds,
        radius_box,
        linear_gradient(
            180.0,
            linear_color_stop(rgba(0x00000000), 0.0),
            linear_color_stop(rgb(0x000000), 1.0),
        ),
        px(0.),
        transparent_black(),
        Default::default(),
    ));
    let x0 = bounds.origin.x.as_f32();
    let y0 = bounds.origin.y.as_f32();
    let cx = x0 + (saturation.clamp(0.0, 1.0) as f32) * bounds.size.width.as_f32();
    let cy = y0 + ((1.0 - brightness.clamp(0.0, 1.0)) as f32) * bounds.size.height.as_f32();
    let radius = 7.0;
    let selected_hex = custom_theme::hsv_to_hex(HsvColor {
        hue,
        saturation,
        brightness,
    });
    window.paint_quad(quad(
        Bounds::new(
            point(px(cx - radius - 1.5), px(cy - radius - 1.5)),
            size(px((radius + 1.5) * 2.0), px((radius + 1.5) * 2.0)),
        ),
        px(radius + 1.5),
        rgba(0x000000cc),
        px(0.),
        transparent_black(),
        Default::default(),
    ));
    window.paint_quad(quad(
        Bounds::new(
            point(px(cx - radius), px(cy - radius)),
            size(px(radius * 2.0), px(radius * 2.0)),
        ),
        px(radius),
        rgba(custom_theme::hex_to_rgba_u32(&selected_hex, 0xff)),
        px(2.),
        rgb(0xffffff),
        Default::default(),
    ));
}

fn paint_hue_bar(bounds: Bounds<Pixels>, hue: f64, window: &mut Window) {
    let x0 = bounds.origin.x.as_f32();
    let y0 = bounds.origin.y.as_f32();
    let w = bounds.size.width.as_f32();
    let h = bounds.size.height.as_f32();
    let bar_h = 12.0;
    let bar_y = y0 + (h - bar_h) / 2.0;
    let cap = px(bar_h / 2.0);
    let stops: [u32; 7] = [
        0xff0000ff, 0xffff00ff, 0x00ff00ff, 0x00ffffff, 0x0000ffff, 0xff00ffff, 0xff0000ff,
    ];
    let seg_w = w / 6.0;
    for i in 0..6 {
        let sx = x0 + i as f32 * seg_w;
        let overlap = if i < 5 { 0.6 } else { 0.0 };
        let corners = Corners {
            top_left: if i == 0 { cap } else { px(0.) },
            bottom_left: if i == 0 { cap } else { px(0.) },
            top_right: if i == 5 { cap } else { px(0.) },
            bottom_right: if i == 5 { cap } else { px(0.) },
        };
        window.paint_quad(quad(
            Bounds::new(
                point(px(sx), px(bar_y)),
                size(px(seg_w + overlap), px(bar_h)),
            ),
            corners,
            linear_gradient(
                90.0,
                linear_color_stop(rgba(stops[i]), 0.0),
                linear_color_stop(rgba(stops[i + 1]), 1.0),
            ),
            px(0.),
            transparent_black(),
            Default::default(),
        ));
    }
    let radius = 7.5;
    let tx =
        (x0 + ((hue.rem_euclid(360.0) / 360.0) as f32) * w).clamp(x0 + radius, x0 + w - radius);
    let ty = y0 + h / 2.0;
    let thumb_hex = custom_theme::hsv_to_hex(HsvColor {
        hue,
        saturation: 1.0,
        brightness: 1.0,
    });
    window.paint_quad(quad(
        Bounds::new(
            point(px(tx - radius - 1.5), px(ty - radius - 1.5)),
            size(px((radius + 1.5) * 2.0), px((radius + 1.5) * 2.0)),
        ),
        px(radius + 1.5),
        rgba(0x000000cc),
        px(0.),
        transparent_black(),
        Default::default(),
    ));
    window.paint_quad(quad(
        Bounds::new(
            point(px(tx - radius), px(ty - radius)),
            size(px(radius * 2.0), px(radius * 2.0)),
        ),
        px(radius),
        rgba(custom_theme::hex_to_rgba_u32(&thumb_hex, 0xff)),
        px(2.0),
        rgb(0xffffff),
        Default::default(),
    ));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DragKind {
    Plane,
    Hue,
}

/// Modal view opened via `ui::open_dialog` for editing one custom color role.
pub struct ColorPickerDialog {
    models: Models,
    role: ColorRole,
    original_hex: String,
    draft: HsvColor,
    format: ColorFormat,
    input_invalid: bool,
    syncing: bool,
    dragging: Option<DragKind>,
    plane_focus: FocusHandle,
    hue_focus: FocusHandle,
    plane_bounds: Rc<Cell<Bounds<Pixels>>>,
    hue_bounds: Rc<Cell<Bounds<Pixels>>>,
    value_input: Entity<InputState>,
    format_select: Entity<Choices<ColorFormat>>,
    _subscriptions: Vec<Subscription>,
}

impl ColorPickerDialog {
    pub fn open(models: &Models, role: ColorRole, window: &mut Window, cx: &mut App) {
        let saved = custom_theme::read_from_settings(models.settings.read(cx).get());
        let original = custom_theme::role_color(saved.as_ref(), role);
        let models = models.clone();
        let view = cx.new(|cx| Self::new(models, role, original, window, cx));
        ui::open_dialog(t(role_title_key(role)), 360., view, window, cx);
    }

    fn new(
        models: Models,
        role: ColorRole,
        original_hex: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let draft = custom_theme::hex_to_hsv(&original_hex, 0.0);
        let initial_value = custom_theme::format_picker_color(draft, ColorFormat::Hex);
        let value_input = cx.new(|cx| InputState::new(window, cx).default_value(initial_value));
        let format_choices: Vec<Choice<ColorFormat>> = ColorFormat::ALL
            .iter()
            .copied()
            .map(|fmt| Choice::new(fmt.label(), fmt))
            .collect();
        let format_select = ui::choices(format_choices, Some(&ColorFormat::Hex), window, cx);
        let subscriptions = vec![
            cx.subscribe_in(
                &value_input,
                window,
                |this, _, event: &InputEvent, window, cx| {
                    this.on_value_event(event, window, cx);
                },
            ),
            cx.subscribe_in(&format_select, window, |this, _, event, window, cx| {
                if let SelectEvent::Confirm(Some(format)) = event {
                    this.format = *format;
                    this.input_invalid = false;
                    this.sync_value_input(window, cx);
                    cx.notify();
                }
            }),
        ];
        Self {
            models,
            role,
            original_hex,
            draft,
            format: ColorFormat::Hex,
            input_invalid: false,
            syncing: false,
            dragging: None,
            plane_focus: cx.focus_handle().tab_stop(true),
            hue_focus: cx.focus_handle().tab_stop(true),
            plane_bounds: Rc::new(Cell::new(Bounds::default())),
            hue_bounds: Rc::new(Cell::new(Bounds::default())),
            value_input,
            format_select,
            _subscriptions: subscriptions,
        }
    }

    fn sync_value_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let formatted = custom_theme::format_picker_color(self.draft, self.format);
        self.syncing = true;
        self.value_input.update(cx, |input, cx| {
            input.set_value(formatted, window, cx);
        });
        self.syncing = false;
    }

    fn set_draft(&mut self, next: HsvColor, window: &mut Window, cx: &mut Context<Self>) {
        self.draft = next;
        self.input_invalid = false;
        self.sync_value_input(window, cx);
        cx.notify();
    }

    fn on_value_event(&mut self, event: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.syncing {
            return;
        }
        match event {
            InputEvent::Change => {
                let text = self.value_input.read(cx).value();
                if let Some(parsed) =
                    custom_theme::parse_picker_color(&text, self.format, self.draft.hue)
                {
                    self.draft = parsed;
                    self.input_invalid = false;
                } else {
                    self.input_invalid = true;
                }
                cx.notify();
            }
            InputEvent::PressEnter { .. } => self.confirm(window, cx),
            _ => {}
        }
    }

    fn update_drag(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(kind) = self.dragging else {
            return;
        };
        let next = match kind {
            DragKind::Plane => {
                let bounds = self.plane_bounds.get();
                let w = bounds.size.width.as_f32().max(1.0);
                let h = bounds.size.height.as_f32().max(1.0);
                let s =
                    ((position.x.as_f32() - bounds.origin.x.as_f32()) / w).clamp(0.0, 1.0) as f64;
                let v = (1.0 - (position.y.as_f32() - bounds.origin.y.as_f32()) / h).clamp(0.0, 1.0)
                    as f64;
                HsvColor {
                    hue: self.draft.hue,
                    saturation: s,
                    brightness: v,
                }
            }
            DragKind::Hue => {
                let bounds = self.hue_bounds.get();
                let w = bounds.size.width.as_f32().max(1.0);
                let ratio =
                    ((position.x.as_f32() - bounds.origin.x.as_f32()) / w).clamp(0.0, 1.0) as f64;
                HsvColor {
                    hue: ratio * 360.0,
                    saturation: self.draft.saturation,
                    brightness: self.draft.brightness,
                }
            }
        };
        self.set_draft(next, window, cx);
    }

    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.input_invalid {
            return;
        }
        let hex = custom_theme::hsv_to_hex(self.draft);
        let current = saved_or_captured(self.models.settings(cx).get());
        if let Some(updated) = custom_theme::with_role_color(&current, self.role, &hex) {
            save_theme(&self.models, &updated, cx);
        }
        window.close_dialog(cx);
    }

    /// The arrow keys move the focused control. Shift takes larger steps.
    fn on_arrow(
        &mut self,
        kind: DragKind,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let step = if event.keystroke.modifiers.shift {
            0.1
        } else {
            0.01
        };
        let mut next = self.draft;
        match (kind, event.keystroke.key.as_str()) {
            (DragKind::Plane, "left") => next.saturation -= step,
            (DragKind::Plane, "right") => next.saturation += step,
            (DragKind::Plane, "down") => next.brightness -= step,
            (DragKind::Plane, "up") => next.brightness += step,
            (DragKind::Hue, "left" | "down") => next.hue -= step * 360.,
            (DragKind::Hue, "right" | "up") => next.hue += step * 360.,
            _ => return,
        }
        next.saturation = next.saturation.clamp(0., 1.);
        next.brightness = next.brightness.clamp(0., 1.);
        next.hue = next.hue.clamp(0., 359.);
        self.set_draft(next, window, cx);
        cx.stop_propagation();
    }

    /// A drag and arrow key target around a painted control.
    fn drag_target(
        &self,
        id: &'static str,
        kind: DragKind,
        focus: &FocusHandle,
        label: SharedString,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let focus = focus.clone();
        div()
            .id(id)
            .role(Role::Slider)
            .aria_label(label)
            .track_focus(&focus)
            .w_full()
            .p(px(2.))
            .border_2()
            .border_color(transparent_black())
            .rounded(px(design::RADIUS + 4.))
            .focus_visible(|style| style.border_color(design::ring()))
            .on_key_down(cx.listener(move |this, event, window, cx| {
                this.on_arrow(kind, event, window, cx);
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    window.focus(&focus, cx);
                    this.dragging = Some(kind);
                    this.update_drag(event.position, window, cx);
                    cx.stop_propagation();
                }),
            )
    }

    fn pick(&self, id: (&'static str, usize), hex: &str, cx: &Context<Self>) -> Button {
        let selected = custom_theme::hsv_to_hex(self.draft) == hex;
        let hex = hex.to_string();
        swatch(id, &hex, hex.to_ascii_uppercase().into())
            .flex_1()
            .min_w(px(0.))
            .h(px(24.))
            .when(selected, |button| {
                button.child(
                    Icon::new(AssetIcon::Check)
                        .with_size(px(14.))
                        .text_color(hex_color(custom_theme::readable_text(&hex))),
                )
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                let next = custom_theme::hex_to_hsv(&hex, this.draft.hue);
                this.set_draft(next, window, cx);
            }))
    }

    /// The color before and after, joined. Clicking the old one restores it.
    fn render_comparison(&self, cx: &Context<Self>) -> Div {
        let original = self.original_hex.clone();
        let new = custom_theme::hsv_to_hex(self.draft);
        h_flex()
            .flex_none()
            .child(
                swatch(
                    "picker-original",
                    &original,
                    t("settings:customTheme.currentColor"),
                )
                .w(px(32.))
                .h(px(design::CONTROL))
                .rounded_l(px(design::RADIUS))
                .rounded_r(px(0.))
                .border_r_0()
                .on_click(cx.listener(|this, _, window, cx| {
                    let next = custom_theme::hex_to_hsv(&this.original_hex, this.draft.hue);
                    this.set_draft(next, window, cx);
                })),
            )
            .child(
                div()
                    .w(px(32.))
                    .h(px(design::CONTROL))
                    .rounded_r(px(design::RADIUS))
                    .border_1()
                    .border_l_0()
                    .border_color(design::foreground().opacity(0.12))
                    .bg(hex_color(&new)),
            )
    }
}

impl Render for ColorPickerDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let HsvColor {
            hue,
            saturation,
            brightness,
        } = self.draft;
        let plane_bounds = self.plane_bounds.clone();
        let hue_bounds = self.hue_bounds.clone();
        let recent = custom_theme::read_from_settings(self.models.settings(cx).get())
            .map(|saved| custom_theme::recent_colors(&saved.recent))
            .unwrap_or_default();

        let percent = |value: f64| format!("{:.0}", value * 100.);
        let plane = self
            .drag_target(
                "picker-plane",
                DragKind::Plane,
                &self.plane_focus,
                tr(
                    "settings:customTheme.colorPlaneValues",
                    &[
                        ("saturation", &percent(saturation)),
                        ("brightness", &percent(brightness)),
                    ],
                ),
                cx,
            )
            .h(px(188.))
            .child(
                canvas(
                    move |bounds, _, _| plane_bounds.set(bounds),
                    move |bounds, _, window, _| {
                        paint_sv_plane(bounds, hue, saturation, brightness, window);
                    },
                )
                .size_full(),
            );
        let hue_bar = self
            .drag_target(
                "picker-hue",
                DragKind::Hue,
                &self.hue_focus,
                t("settings:customTheme.hue"),
                cx,
            )
            .h(px(28.))
            .child(
                canvas(
                    move |bounds, _, _| hue_bounds.set(bounds),
                    move |bounds, _, window, _| paint_hue_bar(bounds, hue, window),
                )
                .size_full(),
            );
        let value = h_flex()
            .w_full()
            .gap(px(8.))
            .child(self.render_comparison(cx))
            .child(div().w(px(84.)).flex_none().child(ui::select(
                &self.format_select,
                t("settings:customTheme.colorFormat"),
                false,
            )))
            .child(
                ui::text_field(
                    &self.value_input,
                    t("settings:customTheme.colorValue"),
                    self.input_invalid,
                )
                .flex_1()
                .min_w(px(0.))
                .font_features(design::tabular()),
            );
        let presets = v_flex().w_full().gap(px(4.)).children(
            custom_theme::swatches_for_role(self.role)
                .chunks(6)
                .enumerate()
                .map(|(row, colors)| {
                    h_flex()
                        .w_full()
                        .gap(px(4.))
                        .children(colors.iter().enumerate().map(|(column, hex)| {
                            self.pick(("picker-preset", row * 6 + column), hex, cx)
                        }))
                }),
        );
        let recent = (!recent.is_empty()).then(|| {
            // Empty places keep the colors aligned with the presets above.
            let empty = custom_theme::MAX_RECENT_COLORS - recent.len();
            v_flex()
                .w_full()
                .gap(px(8.))
                .child(ui::small(t("settings:customTheme.recent"), design::muted()))
                .child(
                    h_flex()
                        .w_full()
                        .gap(px(4.))
                        .children(
                            recent
                                .iter()
                                .enumerate()
                                .map(|(index, hex)| self.pick(("picker-recent", index), hex, cx)),
                        )
                        .children((0..empty).map(|_| div().flex_1())),
                )
        });
        let footer = h_flex()
            .w_full()
            .justify_end()
            .gap(px(8.))
            .child(
                ui::button("color-picker-cancel", t("shell:actions.cancel"))
                    .ghost()
                    .on_click(|_, window, cx| window.close_dialog(cx)),
            )
            .child(
                ui::disable_if(
                    ui::button("color-picker-confirm", t("shell:actions.confirm")).primary(),
                    self.input_invalid,
                )
                .on_click(cx.listener(|this, _, window, cx| this.confirm(window, cx))),
            );

        v_flex()
            .w_full()
            .gap(px(16.))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                // The button may have been released outside the dialog.
                if event.dragging() {
                    this.update_drag(event.position, window, cx);
                } else {
                    this.dragging = None;
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.dragging = None),
            )
            .child(
                // Room for the focus rings, so the colors line up with the rest.
                v_flex().mx(px(-4.)).gap(px(4.)).child(plane).child(hue_bar),
            )
            .child(
                v_flex()
                    .w_full()
                    .gap(px(6.))
                    .child(value)
                    .when(self.input_invalid, |column| {
                        column.child(ui::small(
                            t("settings:customTheme.invalidColor"),
                            design::destructive_foreground(),
                        ))
                    }),
            )
            .child(presets)
            .children(recent)
            .child(footer)
    }
}

/// The hex field of one color.
struct RoleField {
    role: ColorRole,
    input: Entity<InputState>,
    invalid: bool,
}

/// The colors of the custom theme, in Settings > Appearance. Changes recolor
/// the app at once, so the app itself is the preview.
pub struct CustomThemeEditor {
    models: Models,
    fields: [RoleField; 3],
    syncing: bool,
    _subscriptions: Vec<Subscription>,
}

impl CustomThemeEditor {
    pub fn new(models: Models, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let fields = ColorRole::ALL.map(|role| RoleField {
            role,
            input: cx.new(|cx| InputState::new(window, cx)),
            invalid: false,
        });
        let mut subscriptions =
            vec![
                cx.observe_in(&models.settings, window, |this, _, window, cx| {
                    this.sync_inputs(window, cx);
                    cx.notify();
                }),
            ];
        for (index, field) in fields.iter().enumerate() {
            subscriptions.push(cx.subscribe_in(
                &field.input,
                window,
                move |this, _, event: &InputEvent, _, cx| this.on_hex_event(index, event, cx),
            ));
        }
        let mut editor = Self {
            models,
            fields,
            syncing: false,
            _subscriptions: subscriptions,
        };
        editor.sync_inputs(window, cx);
        editor
    }

    fn sync_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let saved = custom_theme::read_from_settings(self.models.settings(cx).get());
        self.syncing = true;
        for field in &mut self.fields {
            let hex = custom_theme::role_color(saved.as_ref(), field.role).to_ascii_uppercase();
            field.invalid = false;
            field
                .input
                .update(cx, |input, cx| input.set_value(hex, window, cx));
        }
        self.syncing = false;
    }

    fn on_hex_event(&mut self, index: usize, event: &InputEvent, cx: &mut Context<Self>) {
        if self.syncing {
            return;
        }
        let field = &mut self.fields[index];
        match event {
            InputEvent::Change => field.invalid = false,
            InputEvent::Blur | InputEvent::PressEnter { .. } => {
                let text = field.input.read(cx).value();
                let saved = saved_or_captured(self.models.settings(cx).get());
                let shown = custom_theme::role_color(Some(&saved), field.role);
                match custom_theme::normalize_hex(&text) {
                    Some(hex) if hex == shown => field.invalid = false,
                    Some(hex) => {
                        if let Some(next) = custom_theme::with_role_color(&saved, field.role, &hex)
                        {
                            save_theme(&self.models, &next, cx);
                        }
                    }
                    None => field.invalid = true,
                }
            }
            InputEvent::Focus => return,
        }
        cx.notify();
    }

    /// Small pictures of ready-made themes, and the way back to the start.
    fn render_palettes(&self, saved: &CustomTheme, cx: &Context<Self>) -> Div {
        let palettes = QUICK_PALETTES.iter().enumerate().map(|(index, palette)| {
            let selected = palette.accent == saved.accent
                && palette.background == saved.background
                && palette.foreground == saved.foreground;
            swatch(
                ("quick-palette", index),
                palette.background,
                t(palette.label_key),
            )
            .w(px(44.))
            .h(px(28.))
            .selected(selected)
            .bg(hex_color(palette.background))
            .when(selected, |button| button.border_color(design::ring()))
            .child(
                h_flex()
                    .gap(px(4.))
                    .child(
                        div()
                            .size(px(10.))
                            .rounded_full()
                            .bg(hex_color(palette.accent)),
                    )
                    .child(
                        div()
                            .size(px(10.))
                            .rounded_full()
                            .bg(hex_color(palette.foreground)),
                    ),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                let current = saved_or_captured(this.models.settings(cx).get());
                let next = CustomTheme {
                    accent: palette.accent.to_string(),
                    background: palette.background.to_string(),
                    foreground: palette.foreground.to_string(),
                    ..current
                };
                save_theme(&this.models, &next, cx);
            }))
        });
        let start = custom_theme::reset_to_base(saved);
        let unchanged = start.accent == saved.accent
            && start.background == saved.background
            && start.foreground == saved.foreground;
        let reset = ui::disable_if(
            ui::icon_button(
                "custom-theme-reset",
                AssetIcon::Undo2,
                t("settings:customTheme.reset"),
            ),
            unchanged,
        )
        .on_click(cx.listener(move |this, _, _, cx| save_theme(&this.models, &start, cx)));
        h_flex().gap(px(8.)).child(reset).children(palettes)
    }

    fn render_field(&self, index: usize, hex: &str, cx: &Context<Self>) -> Div {
        let field = &self.fields[index];
        let role = field.role;
        let title = t(role_title_key(role));
        let models = self.models.clone();
        h_flex()
            .gap(px(8.))
            .child(
                swatch(
                    ("custom-swatch", index),
                    hex,
                    tr("settings:customTheme.chooseColor", &[("role", &title)]),
                )
                .w(px(32.))
                .h(px(28.))
                .on_click(cx.listener(move |_, _, window, cx| {
                    ColorPickerDialog::open(&models, role, window, cx);
                })),
            )
            .child(
                ui::text_field(&field.input, title, field.invalid)
                    .w(px(96.))
                    .font_features(design::tabular()),
            )
    }
}

impl Render for CustomThemeEditor {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let saved = saved_or_captured(self.models.settings(cx).get());
        let text_adjusted = custom_theme::resolve_custom_theme(Some(&saved)).text_adjusted;
        let rows = self.fields.iter().enumerate().map(|(index, field)| {
            let hex = custom_theme::role_color(Some(&saved), field.role);
            let note = if field.invalid {
                Some(ui::small(
                    t("settings:customTheme.invalidHex"),
                    design::destructive_foreground(),
                ))
            } else if text_adjusted && field.role == ColorRole::Foreground {
                Some(ui::small(
                    t("settings:customTheme.lowContrast"),
                    design::muted(),
                ))
            } else {
                None
            };
            let last = index + 1 == self.fields.len();
            v_flex()
                .w_full()
                .when(!last, |row| row.border_b_1().border_color(design::border()))
                .child(ui::setting_row(
                    t(role_title_key(field.role)),
                    t(role_desc_key(field.role)),
                    self.render_field(index, &hex, cx),
                    true,
                ))
                .children(note.map(|note| note.pb(px(12.))))
        });
        ui::card()
            .px(px(16.))
            .child(
                // The palettes move below their name on a phone.
                h_flex()
                    .w_full()
                    .min_h(px(52.))
                    .py(px(8.))
                    .gap_x(px(16.))
                    .gap_y(px(8.))
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .border_b_1()
                    .border_color(design::border())
                    .child(ui::heading(t("settings:customTheme.quickPalettes")))
                    .child(self.render_palettes(&saved, cx)),
            )
            .children(rows)
    }
}
