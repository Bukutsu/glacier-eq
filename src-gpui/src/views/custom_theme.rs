// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Custom theme editor controls and HSV/RGB/HSL color picker dialog.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::assets::IconName as AssetIcon;
use gpui_kit::base::{Disableable as _, Selectable as _};
use gpui_kit::component::{
    ActiveTheme, Icon, Sizable as _, StyledExt as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Input, InputEvent, InputState},
    select::SelectEvent,
    v_flex,
};
use gpui_kit::*;

use crate::custom_theme::{self, ColorFormat, ColorRole, CustomTheme, HsvColor, QUICK_PALETTES};
use crate::design::{self, TYPE_CAPTION, TYPE_LABEL, TYPE_SMALL};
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

fn swatch_outline(hex: &str, selected: bool) -> Hsla {
    if selected {
        design::ring()
    } else if custom_theme::is_dark_swatch(hex) {
        design::foreground().opacity(0.32)
    } else {
        design::border()
    }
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
    window.paint_quad(quad(
        bounds,
        radius_box,
        transparent_black(),
        px(1.),
        design::foreground().opacity(0.28),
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
    plane_bounds: Rc<Cell<Bounds<Pixels>>>,
    hue_bounds: Rc<Cell<Bounds<Pixels>>>,
    value_input: Entity<InputState>,
    format_select: Entity<Choices<ColorFormat>>,
    _subscriptions: Vec<Subscription>,
}

impl ColorPickerDialog {
    pub fn open(models: &Models, role: ColorRole, window: &mut Window, cx: &mut App) {
        let saved = custom_theme::read_from_settings(models.settings.read(cx).get());
        let (accent, background, foreground) = custom_theme::effective_colors(saved.as_ref());
        let original = match role {
            ColorRole::Accent => accent,
            ColorRole::Background => background,
            ColorRole::Foreground => foreground,
        };
        let models = models.clone();
        let view = cx.new(|cx| Self::new(models, role, original, window, cx));
        ui::open_dialog(t(role_title_key(role)), 440., view, window, cx);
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
        let role = self.role;
        self.models.settings.update(cx, |settings, cx| {
            let current = custom_theme::read_from_settings(settings.get())
                .unwrap_or_else(|| custom_theme::capture_from_palette(&design::palette()));
            if let Some(updated) = custom_theme::with_role_color(&current, role, &hex) {
                settings.change(cx, |saved| {
                    saved.theme = theme::THEME_PREFERENCE_CUSTOM.to_string();
                    custom_theme::write_to_settings(saved, &updated);
                });
            }
        });
        window.close_dialog(cx);
    }
}

impl Render for ColorPickerDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let preview_hex = custom_theme::hsv_to_hex(self.draft);
        let original_hex = self.original_hex.clone();
        let hue = self.draft.hue;
        let sat = self.draft.saturation;
        let bri = self.draft.brightness;
        let plane_bounds = self.plane_bounds.clone();
        let hue_bounds = self.hue_bounds.clone();

        let recent = custom_theme::read_from_settings(self.models.settings(cx).get())
            .map(|c| custom_theme::recent_colors(&c.recent))
            .unwrap_or_default();

        let swatches = custom_theme::swatches_for_role(self.role);
        let mut swatch_grid = v_flex().w_full().gap(px(6.));
        for (row_idx, row_slice) in swatches.chunks(6).enumerate() {
            let mut row = h_flex().w_full().gap(px(6.));
            for (col_idx, swatch) in row_slice.iter().enumerate() {
                let idx = row_idx * 6 + col_idx;
                let swatch_hex = (*swatch).to_string();
                let selected = swatch_hex == preview_hex;
                let outline = swatch_outline(&swatch_hex, selected);
                let check_color = rgba(custom_theme::hex_to_rgba_u32(
                    custom_theme::readable_text(&swatch_hex),
                    0xff,
                ));
                let label = swatch_hex.to_ascii_uppercase();
                row = row.child(
                    Button::new(("picker-swatch", idx))
                        .ghost()
                        .flex_1()
                        .h(px(30.))
                        .p(px(0.))
                        .rounded(px(6.))
                        .bg(rgba(custom_theme::hex_to_rgba_u32(&swatch_hex, 0xff)))
                        .border_1()
                        .border_color(outline)
                        .accessibility_label(label.clone())
                        .tooltip(label)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            let next = custom_theme::hex_to_hsv(&swatch_hex, this.draft.hue);
                            this.set_draft(next, window, cx);
                        }))
                        .child(if selected {
                            Icon::new(AssetIcon::Check)
                                .with_size(px(14.))
                                .text_color(check_color)
                                .into_any_element()
                        } else {
                            div().into_any_element()
                        }),
                );
            }
            swatch_grid = swatch_grid.child(row);
        }

        let sv_plane = div()
            .id("picker-sv-plane")
            .w_full()
            .h(px(180.))
            .rounded(px(8.))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    this.dragging = Some(DragKind::Plane);
                    this.update_drag(event.position, window, cx);
                    cx.stop_propagation();
                }),
            )
            .child(
                canvas(
                    move |bounds, _, _| plane_bounds.set(bounds),
                    move |bounds, _, window, _| paint_sv_plane(bounds, hue, sat, bri, window),
                )
                .w_full()
                .h_full(),
            );

        let hue_bar = div()
            .id("picker-hue-bar")
            .w_full()
            .h(px(22.))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    this.dragging = Some(DragKind::Hue);
                    this.update_drag(event.position, window, cx);
                    cx.stop_propagation();
                }),
            )
            .child(
                canvas(
                    move |bounds, _, _| hue_bounds.set(bounds),
                    move |bounds, _, window, _| paint_hue_bar(bounds, hue, window),
                )
                .w_full()
                .h_full(),
            );

        let comparison = v_flex()
            .gap(px(4.))
            .flex_none()
            .child(
                h_flex()
                    .w(px(148.))
                    .h(px(36.))
                    .rounded(px(18.))
                    .border_1()
                    .border_color(design::border())
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .rounded_l(px(17.))
                            .border_r_1()
                            .border_color(design::foreground().opacity(0.18))
                            .bg(rgba(custom_theme::hex_to_rgba_u32(&original_hex, 0xff))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .rounded_r(px(17.))
                            .bg(rgba(custom_theme::hex_to_rgba_u32(&preview_hex, 0xff))),
                    ),
            )
            .child(
                h_flex()
                    .w(px(148.))
                    .child(
                        div()
                            .flex_1()
                            .text_center()
                            .text_size(px(TYPE_CAPTION))
                            .text_color(design::muted())
                            .child(t("settings:customTheme.currentColor")),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_center()
                            .text_size(px(TYPE_CAPTION))
                            .text_color(design::muted())
                            .child(t("settings:customTheme.newColor")),
                    ),
            );

        let value_row = h_flex()
            .flex_1()
            .min_w(px(0.))
            .h(px(36.))
            .items_center()
            .rounded(px(18.))
            .border_1()
            .border_color(if self.input_invalid {
                design::destructive_foreground()
            } else {
                design::input_border()
            })
            .bg(design::field())
            .pl(px(4.))
            .pr(px(8.))
            .gap(px(6.))
            .child(
                div().w(px(74.)).h(px(28.)).flex_none().child(
                    ui::select(
                        &self.format_select,
                        t("settings:customTheme.colorFormat"),
                        false,
                    )
                    .appearance(false)
                    .w_full()
                    .h_full()
                    .px(px(8.))
                    .rounded(px(14.))
                    .text_size(px(TYPE_SMALL)),
                ),
            )
            .child(div().w(px(1.)).h(px(20.)).flex_none().bg(design::border()))
            .child(
                Input::new(&self.value_input)
                    .aria_label(t("settings:customTheme.colorValue"))
                    .appearance(false)
                    .bordered(false)
                    .focus_bordered(false)
                    .flex_1()
                    .min_w(px(0.))
                    .h_full()
                    .px(px(8.))
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_size(px(TYPE_LABEL))
                    .text_color(design::text()),
            );

        let mut root = v_flex()
            .w_full()
            .gap(px(14.))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                if this.dragging.is_some() {
                    this.update_drag(event.position, window, cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| {
                    this.dragging = None;
                }),
            )
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let step = if event.keystroke.modifiers.shift {
                    0.1
                } else {
                    0.01
                };
                let mut next = this.draft;
                match event.keystroke.key.as_str() {
                    "left" => next.saturation = (next.saturation - step).clamp(0.0, 1.0),
                    "right" => next.saturation = (next.saturation + step).clamp(0.0, 1.0),
                    "down" => next.brightness = (next.brightness - step).clamp(0.0, 1.0),
                    "up" => next.brightness = (next.brightness + step).clamp(0.0, 1.0),
                    _ => return,
                }
                this.set_draft(next, window, cx);
                cx.stop_propagation();
            }))
            .child(
                v_flex()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(px(TYPE_SMALL))
                            .text_color(design::muted())
                            .child(t("settings:customTheme.quickColors")),
                    )
                    .child(swatch_grid),
            )
            .child(sv_plane)
            .child(hue_bar)
            .child(
                h_flex()
                    .w_full()
                    .items_start()
                    .gap(px(12.))
                    .child(comparison)
                    .child(value_row),
            );

        if self.input_invalid {
            root = root.child(
                div()
                    .text_size(px(TYPE_SMALL))
                    .text_color(design::destructive_foreground())
                    .child(t("settings:customTheme.invalidColor")),
            );
        }

        if !recent.is_empty() {
            let mut recent_row = h_flex().w_full().gap(px(6.));
            for (idx, swatch_hex) in recent.into_iter().enumerate() {
                let selected = swatch_hex == preview_hex;
                let outline = swatch_outline(&swatch_hex, selected);
                let label = swatch_hex.to_ascii_uppercase();
                recent_row = recent_row.child(
                    Button::new(("picker-recent", idx))
                        .ghost()
                        .flex_1()
                        .h(px(28.))
                        .p(px(0.))
                        .rounded(px(6.))
                        .bg(rgba(custom_theme::hex_to_rgba_u32(&swatch_hex, 0xff)))
                        .border_1()
                        .border_color(outline)
                        .accessibility_label(label.clone())
                        .tooltip(label)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            let next = custom_theme::hex_to_hsv(&swatch_hex, this.draft.hue);
                            this.set_draft(next, window, cx);
                        })),
                );
            }
            root = root.child(
                v_flex()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(px(TYPE_SMALL))
                            .text_color(design::muted())
                            .child(t("settings:customTheme.recent")),
                    )
                    .child(recent_row),
            );
        }

        root.child(
            h_flex()
                .w_full()
                .justify_end()
                .gap(px(8.))
                .pt(px(4.))
                .child(
                    Button::new("color-picker-cancel")
                        .secondary()
                        .h(px(36.))
                        .px(px(14.))
                        .rounded(px(6.))
                        .accessibility_label(t("shell:actions.cancel"))
                        .on_click(|_, window, cx| window.close_dialog(cx))
                        .child(t("shell:actions.cancel")),
                )
                .child(
                    Button::new("color-picker-confirm")
                        .primary()
                        .disabled(self.input_invalid)
                        .h(px(36.))
                        .px(px(14.))
                        .rounded(px(6.))
                        .accessibility_label(t("shell:actions.confirm"))
                        .on_click(cx.listener(|this, _, window, cx| this.confirm(window, cx)))
                        .child(t("shell:actions.confirm")),
                ),
        )
    }
}

/// Renders the custom theme editor section embedded inside Settings > Appearance.
pub struct CustomThemeEditor {
    models: Models,
    accent_input: Entity<InputState>,
    background_input: Entity<InputState>,
    foreground_input: Entity<InputState>,
    accent_invalid: bool,
    background_invalid: bool,
    foreground_invalid: bool,
    syncing: bool,
    _subscriptions: Vec<Subscription>,
}

impl CustomThemeEditor {
    pub fn new(models: Models, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let saved = custom_theme::read_from_settings(models.settings.read(cx).get());
        let (accent, background, foreground) = custom_theme::effective_colors(saved.as_ref());
        let accent_input =
            cx.new(|cx| InputState::new(window, cx).default_value(accent.to_ascii_uppercase()));
        let background_input =
            cx.new(|cx| InputState::new(window, cx).default_value(background.to_ascii_uppercase()));
        let foreground_input =
            cx.new(|cx| InputState::new(window, cx).default_value(foreground.to_ascii_uppercase()));

        let mut subscriptions =
            vec![
                cx.observe_in(&models.settings, window, |this, _, window, cx| {
                    this.sync_inputs(window, cx);
                    cx.notify();
                }),
            ];
        for (role, input) in [
            (ColorRole::Accent, accent_input.clone()),
            (ColorRole::Background, background_input.clone()),
            (ColorRole::Foreground, foreground_input.clone()),
        ] {
            subscriptions.push(cx.subscribe_in(
                &input,
                window,
                move |this, _, event: &InputEvent, window, cx| {
                    this.on_hex_event(role, event, window, cx);
                },
            ));
        }
        Self {
            models,
            accent_input,
            background_input,
            foreground_input,
            accent_invalid: false,
            background_invalid: false,
            foreground_invalid: false,
            syncing: false,
            _subscriptions: subscriptions,
        }
    }

    fn role_input(&self, role: ColorRole) -> &Entity<InputState> {
        match role {
            ColorRole::Accent => &self.accent_input,
            ColorRole::Background => &self.background_input,
            ColorRole::Foreground => &self.foreground_input,
        }
    }

    fn role_invalid(&self, role: ColorRole) -> bool {
        match role {
            ColorRole::Accent => self.accent_invalid,
            ColorRole::Background => self.background_invalid,
            ColorRole::Foreground => self.foreground_invalid,
        }
    }

    fn set_role_invalid(&mut self, role: ColorRole, invalid: bool) {
        match role {
            ColorRole::Accent => self.accent_invalid = invalid,
            ColorRole::Background => self.background_invalid = invalid,
            ColorRole::Foreground => self.foreground_invalid = invalid,
        }
    }

    fn sync_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let saved = custom_theme::read_from_settings(self.models.settings(cx).get());
        let (accent, background, foreground) = custom_theme::effective_colors(saved.as_ref());
        self.syncing = true;
        self.accent_invalid = false;
        self.background_invalid = false;
        self.foreground_invalid = false;
        self.accent_input.update(cx, |input, cx| {
            input.set_value(accent.to_ascii_uppercase(), window, cx);
        });
        self.background_input.update(cx, |input, cx| {
            input.set_value(background.to_ascii_uppercase(), window, cx);
        });
        self.foreground_input.update(cx, |input, cx| {
            input.set_value(foreground.to_ascii_uppercase(), window, cx);
        });
        self.syncing = false;
    }

    fn apply_theme(&mut self, next: CustomTheme, cx: &mut Context<Self>) {
        self.models.settings.update(cx, |settings, cx| {
            settings.change(cx, |saved| {
                saved.theme = theme::THEME_PREFERENCE_CUSTOM.to_string();
                custom_theme::write_to_settings(saved, &next);
            });
        });
    }

    fn on_hex_event(
        &mut self,
        role: ColorRole,
        event: &InputEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.syncing {
            return;
        }
        match event {
            InputEvent::Change => {
                self.set_role_invalid(role, false);
                cx.notify();
            }
            InputEvent::Blur | InputEvent::PressEnter { .. } => {
                let text = self.role_input(role).read(cx).value();
                let current = custom_theme::read_from_settings(self.models.settings(cx).get())
                    .unwrap_or_else(|| custom_theme::capture_from_palette(&design::palette()));
                if let Some(updated) = custom_theme::with_role_color(&current, role, &text) {
                    self.set_role_invalid(role, false);
                    self.apply_theme(updated, cx);
                } else {
                    self.set_role_invalid(role, true);
                    cx.notify();
                }
            }
            InputEvent::Focus => {}
        }
    }
}

impl Render for CustomThemeEditor {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let saved = custom_theme::read_from_settings(self.models.settings(cx).get());
        let (accent, background, foreground) = custom_theme::effective_colors(saved.as_ref());
        let resolved = custom_theme::resolve_custom_theme(saved.as_ref());
        let preview_bg = rgba(custom_theme::hex_to_rgba_u32(&resolved.background, 0xff));
        let preview_fg = rgba(custom_theme::hex_to_rgba_u32(&resolved.foreground, 0xff));
        let preview_primary = rgba(custom_theme::hex_to_rgba_u32(&resolved.primary, 0xff));
        let preview_on_accent = rgba(custom_theme::hex_to_rgba_u32(&resolved.on_accent, 0xff));
        let preview_border = rgba(custom_theme::hex_to_rgba_u32(&resolved.input_border, 0xff));

        let reset_row = h_flex().w_full().justify_end().child(
            Button::new("custom-theme-reset")
                .ghost()
                .h(px(32.))
                .px(px(10.))
                .rounded(px(6.))
                .accessibility_label(t("settings:customTheme.reset"))
                .on_click(cx.listener(|this, _, _, cx| {
                    let current = custom_theme::read_from_settings(this.models.settings(cx).get())
                        .unwrap_or_else(|| custom_theme::capture_from_palette(&design::palette()));
                    let reset = custom_theme::reset_to_base(&current);
                    this.apply_theme(reset, cx);
                }))
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            Icon::new(AssetIcon::RotateCw)
                                .with_size(px(14.))
                                .text_color(design::muted()),
                        )
                        .child(
                            div()
                                .text_size(px(TYPE_LABEL))
                                .text_color(design::text())
                                .child(t("settings:customTheme.reset")),
                        ),
                ),
        );

        let preview = h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap(px(16.))
            .p(px(16.))
            .rounded(px(10.))
            .bg(preview_bg)
            .border_1()
            .border_color(preview_border)
            .child(
                v_flex()
                    .gap(px(4.))
                    .min_w(px(0.))
                    .child(
                        div()
                            .text_size(px(TYPE_LABEL))
                            .font_semibold()
                            .text_color(preview_fg)
                            .child(t("settings:customTheme.previewTitle")),
                    )
                    .child(
                        div()
                            .text_size(px(TYPE_SMALL))
                            .text_color(preview_fg.opacity(0.82))
                            .child(t("settings:customTheme.previewDescription")),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .px(px(14.))
                    .py(px(8.))
                    .rounded(px(6.))
                    .bg(preview_primary)
                    .text_size(px(TYPE_LABEL))
                    .font_semibold()
                    .text_color(preview_on_accent)
                    .child(t("settings:customTheme.previewAction")),
            );

        let mut palette_buttons = h_flex().w_full().flex_wrap().gap(px(8.));
        for (idx, palette) in QUICK_PALETTES.iter().copied().enumerate() {
            let selected = palette.accent == accent
                && palette.background == background
                && palette.foreground == foreground;
            let p_bg = rgba(custom_theme::hex_to_rgba_u32(palette.background, 0xff));
            let p_fg = rgba(custom_theme::hex_to_rgba_u32(palette.foreground, 0xff));
            let p_acc = rgba(custom_theme::hex_to_rgba_u32(palette.accent, 0xff));
            let label = t(palette.label_key);
            palette_buttons = palette_buttons.child(
                Button::new(("quick-palette", idx))
                    .ghost()
                    .selected(selected)
                    .flex_1()
                    .min_w(px(120.))
                    .h(px(40.))
                    .px(px(10.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(if selected {
                        design::ring()
                    } else {
                        design::border()
                    })
                    .bg(if selected {
                        design::accent()
                    } else {
                        design::field()
                    })
                    .accessibility_label(label.clone())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let current =
                            custom_theme::read_from_settings(this.models.settings(cx).get())
                                .unwrap_or_else(|| {
                                    custom_theme::capture_from_palette(&design::palette())
                                });
                        let next = CustomTheme {
                            accent: palette.accent.to_string(),
                            background: palette.background.to_string(),
                            foreground: palette.foreground.to_string(),
                            base: current.base,
                            recent: current.recent,
                        };
                        this.apply_theme(next, cx);
                    }))
                    .child(
                        h_flex()
                            .items_center()
                            .justify_center()
                            .gap(px(8.))
                            .child(
                                v_flex()
                                    .w(px(24.))
                                    .h(px(20.))
                                    .p(px(3.))
                                    .gap(px(2.))
                                    .rounded(px(4.))
                                    .bg(p_bg)
                                    .border_1()
                                    .border_color(swatch_outline(palette.background, false))
                                    .child(div().h(px(2.)).w_full().rounded(px(1.)).bg(p_fg))
                                    .child(
                                        div()
                                            .h(px(2.))
                                            .w(px(12.))
                                            .rounded(px(1.))
                                            .bg(p_fg.opacity(0.65)),
                                    )
                                    .child(div().h(px(3.)).w(px(14.)).rounded(px(1.)).bg(p_acc)),
                            )
                            .child(
                                div()
                                    .text_size(px(TYPE_SMALL))
                                    .font_medium()
                                    .text_color(design::text())
                                    .child(label),
                            ),
                    ),
            );
        }

        let mut container = v_flex()
            .w_full()
            .gap(px(12.))
            .py(px(16.))
            .border_t_1()
            .border_color(design::border_medium())
            .child(reset_row)
            .child(preview)
            .child(
                v_flex()
                    .w_full()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(TYPE_LABEL))
                            .font_medium()
                            .text_color(design::text())
                            .child(t("settings:customTheme.quickPalettes")),
                    )
                    .child(palette_buttons),
            );

        for (idx, role) in ColorRole::ALL.iter().copied().enumerate() {
            let role_hex = match role {
                ColorRole::Accent => &accent,
                ColorRole::Background => &background,
                ColorRole::Foreground => &foreground,
            };
            let title = t(role_title_key(role));
            let desc = t(role_desc_key(role));
            let choose_label = tr(
                "settings:customTheme.chooseColor",
                &[("role", title.as_ref())],
            );
            let invalid = self.role_invalid(role);
            let input_entity = self.role_input(role);
            let models = self.models.clone();

            let control = h_flex()
                .items_center()
                .h(px(36.))
                .rounded(px(18.))
                .border_1()
                .border_color(if invalid {
                    design::destructive_foreground()
                } else {
                    design::input_border()
                })
                .bg(design::field())
                .child(
                    Button::new(("custom-swatch", idx))
                        .ghost()
                        .w(px(46.))
                        .h(px(34.))
                        .flex_none()
                        .p(px(0.))
                        .rounded_l(px(17.))
                        .rounded_r(px(0.))
                        .bg(rgba(custom_theme::hex_to_rgba_u32(role_hex, 0xff)))
                        .border_r_1()
                        .border_color(if custom_theme::is_dark_swatch(role_hex) {
                            design::foreground().opacity(0.32)
                        } else {
                            design::border()
                        })
                        .accessibility_label(choose_label)
                        .on_click(move |_, window, cx| {
                            ColorPickerDialog::open(&models, role, window, cx);
                        }),
                )
                .child(
                    Input::new(input_entity)
                        .aria_label(title.clone())
                        .appearance(false)
                        .bordered(false)
                        .focus_bordered(false)
                        .w(px(96.))
                        .h_full()
                        .px(px(10.))
                        .font_family(cx.theme().mono_font_family.clone())
                        .text_size(px(TYPE_LABEL))
                        .text_color(design::text()),
                );

            let mut row = v_flex().w_full().gap(px(4.)).child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .min_h(px(56.))
                    .gap(px(16.))
                    .items_center()
                    .justify_between()
                    .child(
                        v_flex()
                            .flex_grow(1.)
                            .flex_shrink(1.)
                            .flex_basis(px(220.))
                            .min_w(px(0.))
                            .gap(px(4.))
                            .child(
                                div()
                                    .text_size(px(TYPE_LABEL))
                                    .font_weight(FontWeight(500.))
                                    .text_color(design::text())
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_size(px(TYPE_SMALL))
                                    .text_color(design::muted())
                                    .child(desc),
                            ),
                    )
                    .child(control),
            );
            if invalid {
                row = row.child(
                    div()
                        .w_full()
                        .flex()
                        .justify_end()
                        .text_size(px(TYPE_SMALL))
                        .text_color(design::destructive_foreground())
                        .child(t("settings:customTheme.invalidHex")),
                );
            }
            container = container.child(row);
        }

        if resolved.text_adjusted {
            container = container.child(
                div()
                    .id("custom-theme-contrast")
                    .role(Role::Status)
                    .text_size(px(TYPE_SMALL))
                    .text_color(design::muted())
                    .child(t("settings:customTheme.lowContrast")),
            );
        }
        container
    }
}
