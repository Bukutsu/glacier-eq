// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! What the chosen reconstruction filter does to a click and to the treble.

use std::cell::Cell;
use std::rc::Rc;

use glacier_core::device::DacFilterMode;
use glacier_core::eq::dac_filter;
use gpui_kit::assets::IconName as AssetIcon;
use gpui_kit::base::Selectable as _;
use gpui_kit::component::{
    ActiveTheme, Icon, Sizable as _, StyledExt as _,
    button::{Button, ButtonVariants},
    h_flex, v_flex,
};
use gpui_kit::*;

use crate::design::{self, TYPE_LABEL, TYPE_SMALL};
use crate::i18n::{t, tr};

#[derive(Default)]
pub struct FilterResponse {
    mode: Option<DacFilterMode>,
    open: bool,
    /// Frequency roll-off instead of the impulse.
    frequency: bool,
    /// Pointer position as a fraction of the plot width.
    hover: Option<f32>,
}

impl FilterResponse {
    pub fn set_mode(&mut self, mode: Option<DacFilterMode>) {
        self.mode = mode;
    }

    fn render_response(&self, mode: &str, cx: &Context<Self>) -> Div {
        let muted = design::muted();
        let foreground = design::text();
        let meta = dac_filter::filter_mode_meta(mode);
        let title = t("device:dacFilterVisual.filterResponse");
        let open = self.open;
        let summary = Button::new("filter-response-toggle")
            .ghost()
            .w_full()
            .h(px(44.))
            .px(px(16.))
            .rounded(px(0.))
            .accessibility_label(title.clone())
            .on_click(cx.listener(|this, _, _, cx| {
                this.open = !this.open;
                this.hover = None;
                cx.notify();
            }))
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(TYPE_LABEL))
                            .font_medium()
                            .text_color(foreground)
                            .child(title),
                    )
                    .child(
                        Icon::new(if open {
                            AssetIcon::ChevronUp
                        } else {
                            AssetIcon::ChevronDown
                        })
                        .with_size(px(16.))
                        .text_color(muted),
                    ),
            );
        let mut section = v_flex()
            .w_full()
            .flex_col()
            .border_b_1()
            .border_color(design::border_subtle())
            .child(summary);
        if !open {
            return section;
        }
        let show_freq = self.frequency;
        let is_time = !show_freq;
        let mode_name = t(meta.name_key);
        let impulse_label = t("device:dacFilterVisual.impulse");
        let rolloff_label = t("device:dacFilterVisual.rollOff");
        let domain_group_label = t("device:dacFilterVisual.graphDomain");
        let impulse_aria = t("device:dacFilterVisual.impulseTime");
        let rolloff_aria = t("device:dacFilterVisual.rollOffFrequency");
        let impulse_title = t("device:dacFilterVisual.impulseResponseOverTime");
        let rolloff_title = t("device:dacFilterVisual.rollOffAcrossFrequency");
        let time_button = Button::new("filter-domain-time")
            .ghost()
            .selected(is_time)
            .h(px(32.))
            .min_w(px(80.))
            .px(px(12.))
            .rounded(px(4.))
            .accessibility_label(impulse_aria)
            .tooltip(impulse_title)
            .on_click(cx.listener(|this, _, _, cx| {
                this.frequency = false;
                this.hover = None;
                cx.notify();
            }))
            .child(
                div()
                    .text_size(px(TYPE_LABEL))
                    .font_weight(FontWeight(500.))
                    .text_color(if is_time { foreground } else { muted })
                    .child(impulse_label),
            );
        let freq_button = Button::new("filter-domain-freq")
            .ghost()
            .selected(show_freq)
            .h(px(32.))
            .min_w(px(80.))
            .px(px(12.))
            .rounded(px(4.))
            .accessibility_label(rolloff_aria)
            .tooltip(rolloff_title)
            .on_click(cx.listener(|this, _, _, cx| {
                this.frequency = true;
                this.hover = None;
                cx.notify();
            }))
            .child(
                div()
                    .text_size(px(TYPE_LABEL))
                    .font_weight(FontWeight(500.))
                    .text_color(if show_freq { foreground } else { muted })
                    .child(rolloff_label),
            );
        let domain_toggle = h_flex()
            .id("filter-domain-group")
            .role(Role::Group)
            .aria_label(domain_group_label)
            .items_center()
            .gap(px(2.))
            .p(px(3.))
            .rounded(px(6.))
            .border_1()
            .border_color(design::border())
            .bg(design::accent())
            .child(time_button)
            .child(freq_button);

        const HEIGHT: f32 = 136.0;
        const PAD_LEFT: f32 = 40.0;
        const PAD_RIGHT: f32 = 14.0;
        const PAD_TOP: f32 = 14.0;
        const PAD_BOTTOM: f32 = 22.0;
        let plot_h = HEIGHT - PAD_TOP - PAD_BOTTOM;
        let curve = if is_time {
            dac_filter::time_curve(mode, dac_filter::DEFAULT_POINTS)
        } else {
            dac_filter::freq_curve(mode, dac_filter::DEFAULT_POINTS)
        };
        let (y_min, y_max) = if is_time {
            dac_filter::TIME_Y
        } else {
            dac_filter::FREQ_Y
        };
        let (x_min, x_max) = if is_time {
            dac_filter::TIME_RANGE_MS
        } else {
            dac_filter::FREQ_RANGE_KHZ
        };
        let hover_info = self.hover.map(|fraction| {
            let fraction = fraction.clamp(0.0, 1.0);
            let last = curve.len().saturating_sub(1);
            let index = ((fraction * last as f32).round() as usize).min(last);
            let value = curve.get(index).copied().unwrap_or(0.0);
            let position = x_min + fraction * (x_max - x_min);
            if is_time {
                (
                    format!(
                        "{}{:.2} ms",
                        if position > 0.0 { "+" } else { "" },
                        position
                    ),
                    format!("{}{:.2}", if value > 0.0 { "+" } else { "" }, value),
                )
            } else {
                (format!("{:.1} kHz", position), format!("{:.1} dB", value))
            }
        });
        let paint_curve = curve.clone();
        let hover = self.hover;
        let mono_font = cx.theme().mono_font_family.clone();
        let chart_bounds = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let chart_bounds_paint = chart_bounds.clone();
        let chart_bounds_move = chart_bounds.clone();
        let grid_color = design::canvas_grid();
        let line_soft = design::border_subtle();
        let cyan = design::cyan();
        let panel_color = design::bg_dark();
        let chart_canvas = canvas(
            move |bounds, _, _| {
                chart_bounds_paint.set(bounds);
            },
            move |bounds, _, window, cx| {
                let plot_left = bounds.origin.x + px(PAD_LEFT);
                let plot_top = bounds.origin.y + px(PAD_TOP);
                let plot_w = bounds.size.width - px(PAD_LEFT + PAD_RIGHT);
                let plot_height = px(plot_h);
                if plot_w < px(4.0) || plot_height < px(4.0) {
                    return;
                }
                let val_to_y = |value: f32| -> Pixels {
                    plot_top + plot_height * (1.0 - (value - y_min) / (y_max - y_min))
                };
                let x_at = |fraction: f32| -> Pixels { plot_left + plot_w * fraction };
                let tick_x = |value: f32| -> Pixels { x_at((value - x_min) / (x_max - x_min)) };
                let y_ticks: &[f32] = if is_time {
                    &dac_filter::TIME_Y_TICKS
                } else {
                    &dac_filter::FREQ_Y_TICKS
                };
                let x_ticks: &[f32] = if is_time {
                    &dac_filter::TIME_X_TICKS
                } else {
                    &dac_filter::FREQ_X_TICKS
                };
                let label_font = Font {
                    family: mono_font.clone(),
                    weight: FontWeight(500.0),
                    ..Default::default()
                };
                let label_size = px(10.0);
                let label_color = muted;
                let shape = |text: &str, window: &Window| -> ShapedLine {
                    let run = TextRun {
                        len: text.len(),
                        font: label_font.clone(),
                        color: label_color,
                        ..TextRun::default()
                    };
                    window.text_system().shape_line(
                        SharedString::from(text.to_string()),
                        label_size,
                        &[run],
                        None,
                    )
                };
                for tick in y_ticks {
                    let y = val_to_y(*tick);
                    window.paint_quad(quad(
                        Bounds {
                            origin: point(plot_left, y),
                            size: size(plot_w, px(1.0)),
                        },
                        px(0.0),
                        if *tick == 0.0 { line_soft } else { grid_color },
                        px(0.0),
                        transparent_black(),
                        Default::default(),
                    ));
                    let text = if is_time {
                        format!("{}{:.1}", if *tick > 0.0 { "+" } else { "" }, tick)
                    } else {
                        format!("{}dB", *tick as i32)
                    };
                    let shaped = shape(&text, window);
                    let origin = point(plot_left - px(6.0) - shaped.width(), y - px(10.0) / 2.0);
                    let _ = shaped.paint(origin, px(10.0), TextAlign::Left, None, window, cx);
                }
                for tick in x_ticks {
                    let x = tick_x(*tick);
                    window.paint_quad(quad(
                        Bounds {
                            origin: point(x, plot_top),
                            size: size(px(1.0), plot_height),
                        },
                        px(0.0),
                        if is_time && *tick == 0.0 {
                            line_soft
                        } else {
                            grid_color
                        },
                        px(0.0),
                        transparent_black(),
                        Default::default(),
                    ));
                    let text = if is_time {
                        format!("{}{:.1}ms", if *tick > 0.0 { "+" } else { "" }, tick)
                    } else {
                        format!("{}k", *tick as i32)
                    };
                    let shaped = shape(&text, window);
                    let origin = point(
                        x - shaped.width() / 2.0,
                        plot_top + plot_height + px(12.0) - px(10.0),
                    );
                    let _ = shaped.paint(origin, px(10.0), TextAlign::Left, None, window, cx);
                }
                let last = paint_curve.len().saturating_sub(1).max(1) as f32;
                let base_y = val_to_y(if is_time { 0.0 } else { -60.0 });
                if paint_curve.len() >= 2 {
                    // Densify to per-pixel points: stroking the sparse
                    // 181-point curve directly leaves gaps at segment
                    // joints on wide plots.
                    let point_count = (plot_w.as_f32().ceil() as usize).max(2);
                    let dense = dac_filter::densify(&paint_curve, point_count);
                    let dense_last = (dense.len() - 1).max(1) as f32;
                    let mut line = PathBuilder::stroke(px(1.75));
                    let mut area = PathBuilder::fill();
                    area.move_to(point(x_at(0.0), base_y));
                    for (index, value) in dense.iter().enumerate() {
                        let x = x_at(index as f32 / dense_last);
                        let y = val_to_y(*value);
                        if index == 0 {
                            line.move_to(point(x, y));
                            area.line_to(point(x, y));
                        } else {
                            line.line_to(point(x, y));
                            area.line_to(point(x, y));
                        }
                    }
                    area.line_to(point(x_at(1.0), base_y));
                    area.close();
                    if let Ok(path) = area.build() {
                        window.paint_path(path, cyan.opacity(0.1));
                    }
                    if let Ok(path) = line.build() {
                        window.paint_path(path, cyan);
                    }
                    if is_time {
                        let mid_value = paint_curve[paint_curve.len() / 2];
                        let radius = px(3.5);
                        window.paint_quad(quad(
                            Bounds {
                                origin: point(x_at(0.5) - radius, val_to_y(mid_value) - radius),
                                size: size(radius * 2.0, radius * 2.0),
                            },
                            radius,
                            cyan,
                            px(1.5),
                            panel_color,
                            Default::default(),
                        ));
                    }
                }
                if let Some(fraction) = hover {
                    let fraction = fraction.clamp(0.0, 1.0);
                    let index = ((fraction * last).round() as usize)
                        .min(paint_curve.len().saturating_sub(1));
                    let value = paint_curve.get(index).copied().unwrap_or(0.0);
                    let x = x_at(fraction);
                    window.paint_quad(quad(
                        Bounds {
                            origin: point(x, plot_top),
                            size: size(px(1.0), plot_height),
                        },
                        px(0.0),
                        muted.opacity(0.55),
                        px(0.0),
                        transparent_black(),
                        Default::default(),
                    ));
                    let radius = px(3.0);
                    window.paint_quad(quad(
                        Bounds {
                            origin: point(x - radius, val_to_y(value) - radius),
                            size: size(radius * 2.0, radius * 2.0),
                        },
                        radius,
                        cyan,
                        px(0.0),
                        transparent_black(),
                        Default::default(),
                    ));
                }
            },
        )
        .size_full();
        let chart = div()
            .id("dac-filter-chart")
            .relative()
            .w_full()
            .h(px(HEIGHT))
            .overflow_hidden()
            .rounded(px(6.0))
            .border_1()
            .border_color(design::border_subtle())
            .bg(panel_color)
            .child(chart_canvas)
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                let bounds = chart_bounds_move.get();
                let width = bounds.size.width.as_f32() - (PAD_LEFT + PAD_RIGHT);
                if width <= 0.0 {
                    return;
                }
                let x = (event.position.x - bounds.left()).as_f32();
                let fraction = ((x - PAD_LEFT) / width).clamp(0.0, 1.0);
                if this.hover != Some(fraction) {
                    this.hover = Some(fraction);
                    cx.notify();
                }
            }))
            .on_hover(cx.listener(|this, hovered: &bool, _window, cx| {
                if !*hovered && this.hover.is_some() {
                    this.hover = None;
                    cx.notify();
                }
            }));
        let hover_overlay = hover_info.map(|(x_text, y_text)| {
            div()
                .absolute()
                .top(px(6.0))
                .right(px(8.0))
                .flex()
                .items_center()
                .gap(px(6.0))
                .rounded(px(2.0))
                .border_1()
                .border_color(design::border_subtle())
                .bg(panel_color)
                .px(px(6.0))
                .py(px(2.0))
                .font_family(cx.theme().mono_font_family.clone())
                .text_size(px(10.0))
                .text_color(muted)
                .child(x_text)
                .child(
                    div()
                        .font_semibold()
                        .text_color(design::cyan())
                        .child(y_text),
                )
        });
        let mut chart_with_hover = div().w_full().relative().child(chart);
        if let Some(overlay) = hover_overlay {
            chart_with_hover = chart_with_hover.child(overlay);
        }
        let sound = t(meta.sound_key);
        let badge = t(meta.badge_key);
        let description = t(meta.description_key);
        let chart_aria = tr(
            if is_time {
                "device:dacFilterVisual.impulseLabel"
            } else {
                "device:dacFilterVisual.rollOffLabel"
            },
            &[("name", mode_name.as_ref())],
        );
        let panel = v_flex()
            .id("filter-visual-panel")
            .role(Role::Group)
            .aria_label(tr("device:dacFilterVisual.filterMode", &[("mode", mode)]))
            .w_full()
            .flex_col()
            .gap(px(10.0))
            .mx(px(16.0))
            .my(px(12.0))
            .p(px(10.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(design::border_subtle())
            .bg(panel_color)
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_size(px(TYPE_SMALL))
                            .font_semibold()
                            .text_color(foreground)
                            .child(mode_name),
                    )
                    .child(domain_toggle),
            )
            .child(
                div().w_full().relative().child(
                    div()
                        .id("filter-chart-aria")
                        .role(Role::Image)
                        .aria_label(chart_aria)
                        .w_full()
                        .child(chart_with_hover),
                ),
            )
            .child(
                v_flex()
                    .w_full()
                    .gap(px(3.0))
                    .child(
                        h_flex()
                            .items_baseline()
                            .flex_wrap()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_size(px(TYPE_SMALL))
                                    .font_bold()
                                    .text_color(foreground)
                                    .child(sound),
                            )
                            .child(
                                div()
                                    .font_family(cx.theme().mono_font_family.clone())
                                    .text_size(px(10.0))
                                    .font_semibold()
                                    .text_color(design::cyan())
                                    .child(format!("· {badge}")),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(TYPE_SMALL))
                            .line_height(relative(1.35))
                            .text_color(muted)
                            .child(description),
                    ),
            );
        section = section.child(panel);
        section
    }
}

impl Render for FilterResponse {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match self.mode {
            Some(mode) => self.render_response(mode.name(), cx),
            None => div(),
        }
    }
}
