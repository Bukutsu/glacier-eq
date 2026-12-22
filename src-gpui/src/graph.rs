// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! GPU-painted EQ response graph and pointer hit testing.
//!
//! Mirrors `EqGraph.tsx`'s canvas drawing: pastel plot palette, flat 0.15
//! curve fill, band curves at 0.22/0.6 alpha, 24 px numbered HTML-style handles
//! with a 3 px active halo, mono axis labels in the gutters, and no glyph
//! crossing the plot.

use glacier_core::PEQData;
use gpui_kit::*;

use crate::design;
pub use glacier_core::eq::graph::Point as CurvePoint;
use glacier_core::eq::graph::{db_to_norm, format_axis_db, freq_to_norm};

const GRID_FREQS: [f32; 10] = [
    20.0, 50.0, 100.0, 200.0, 500.0, 1_000.0, 2_000.0, 5_000.0, 10_000.0, 20_000.0,
];
const GRAPH_DBS: [f32; 7] = [-18.0, -12.0, -6.0, 0.0, 6.0, 12.0, 18.0];
const AXIS_DBS: [i32; 5] = [12, 6, 0, -6, -12];
const AXIS_FREQS: [f32; 10] = [
    20.0, 50.0, 100.0, 200.0, 500.0, 1_000.0, 2_000.0, 5_000.0, 10_000.0, 20_000.0,
];
const DOT_HIT_RADIUS: f32 = 18.0;

/// Gutters around the plot: 34 px on the left for dB labels, 20 px below for
/// frequency labels (--axis-y / --axis-x in editor.css).
pub const AXIS_LEFT: f32 = 34.0;
pub const AXIS_BOTTOM: f32 = 20.0;

#[derive(Clone, Copy)]
pub struct GraphColors {
    pub canvas: Hsla,
    pub grid: Hsla,
    pub grid_strong: Hsla,
    pub curve: Hsla,
    pub fill: Hsla,
    pub dot_border: Hsla,
    pub on_accent: Hsla,
    pub axis_text: Hsla,
    pub palette: [Hsla; 10],
}

impl GraphColors {
    pub fn from_app(_cx: &App) -> Self {
        Self {
            canvas: design::card(),
            grid: design::canvas_grid(),
            grid_strong: design::canvas_grid_strong(),
            curve: design::plot_curve(),
            fill: design::plot_curve().opacity(0.15),
            dot_border: design::card(),
            on_accent: design::on_accent(),
            axis_text: design::muted(),
            palette: design::plot_colors(),
        }
    }
}

#[derive(Clone)]
pub struct GraphTrace {
    pub points: Vec<CurvePoint>,
    pub color: Hsla,
    pub width: f32,
    pub dashed: bool,
}

pub struct GraphScene<'a> {
    pub peq: &'a PEQData,
    pub curve: &'a [CurvePoint],
    pub band_curves: &'a [Option<Vec<CurvePoint>>],
    pub traces: &'a [GraphTrace],
    pub active_band: usize,
    pub show_handles: bool,
    pub colors: GraphColors,
    pub mono_font: SharedString,
}

pub fn plot_bounds(bounds: Bounds<Pixels>) -> Bounds<Pixels> {
    Bounds {
        origin: point(bounds.left() + px(AXIS_LEFT), bounds.top()),
        size: size(
            (bounds.size.width - px(AXIS_LEFT)).max(px(0.0)),
            (bounds.size.height - px(AXIS_BOTTOM)).max(px(0.0)),
        ),
    }
}

pub fn graph_point(plot: Bounds<Pixels>, freq: f32, db: f32) -> Point<Pixels> {
    let x = plot.left() + plot.size.width * freq_to_norm(freq);
    let y = plot.top() + plot.size.height * db_to_norm(db);
    point(x, y)
}

/// Handle centre clamped 14 px inside the plot, like `clamp(14px, percent,
/// calc(100% - 14px))` on the HTML handles.
pub fn handle_center(plot: Bounds<Pixels>, filter: &glacier_core::Filter) -> Point<Pixels> {
    let center = graph_point(plot, filter.freq as f32, filter.gain as f32);
    let pad = px(14.0);
    point(
        center.x.clamp(plot.left() + pad, plot.right() - pad),
        center.y.clamp(plot.top() + pad, plot.bottom() - pad),
    )
}

/// Find the enabled band handle under a window-space position, if any.
pub fn hit_test_band(
    position: Point<Pixels>,
    plot: Bounds<Pixels>,
    peq: &PEQData,
) -> Option<usize> {
    if plot.size.width <= px(0.0) || plot.size.height <= px(0.0) {
        return None;
    }
    let mut best: Option<(usize, f32)> = None;
    for (index, filter) in peq.filters.iter().enumerate() {
        if !filter.enabled {
            continue;
        }
        let center = handle_center(plot, filter);
        let dx = (center.x - position.x).as_f32();
        let dy = (center.y - position.y).as_f32();
        let distance = (dx * dx + dy * dy).sqrt();
        if distance <= DOT_HIT_RADIUS && best.is_none_or(|(_, nearest)| distance < nearest) {
            best = Some((index, distance));
        }
    }
    best.map(|(index, _)| index)
}

pub fn band_color(colors: &GraphColors, index: usize) -> Hsla {
    colors.palette[index % colors.palette.len()]
}

pub fn paint_graph(
    bounds: Bounds<Pixels>,
    scene: GraphScene<'_>,
    window: &mut Window,
    cx: &mut App,
) {
    let plot = plot_bounds(bounds);
    if plot.size.width < px(2.0) || plot.size.height < px(2.0) {
        return;
    }

    // Canvas background (same as the card panel).
    window.paint_quad(quad(
        plot,
        px(0.0),
        scene.colors.canvas,
        px(0.0),
        transparent_black(),
        Default::default(),
    ));

    // Grid: log frequency lines, linear dB lines, strong at 1 kHz and 0 dB.
    for freq in GRID_FREQS {
        let x = plot.left() + plot.size.width * freq_to_norm(freq);
        paint_line(
            point(x, plot.top()),
            size(px(1.0), plot.size.height),
            if freq == 1_000.0 {
                scene.colors.grid_strong
            } else {
                scene.colors.grid
            },
            window,
        );
    }
    for db in GRAPH_DBS {
        let y = plot.top() + plot.size.height * db_to_norm(db);
        paint_line(
            point(plot.left(), y),
            size(plot.size.width, px(1.0)),
            if db == 0.0 {
                scene.colors.grid_strong
            } else {
                scene.colors.grid
            },
            window,
        );
    }
    // Border rectangle around the plot (strokeRect in EqGraph).
    paint_border(plot, scene.colors.grid_strong, window);

    // Measurement and target traces sit behind the live EQ response.
    for trace in scene.traces {
        if trace.points.len() < 2 {
            continue;
        }
        if trace.dashed {
            stroke_dashed_curve(&trace.points, plot, px(trace.width), trace.color, window);
        } else {
            stroke_curve(&trace.points, plot, px(trace.width), trace.color, window);
        }
    }

    // Individual band curves, drawn under the combined response.
    for (index, curve) in scene.band_curves.iter().enumerate() {
        let Some(curve) = curve else {
            continue;
        };
        let active = index == scene.active_band;
        let color = band_color(&scene.colors, index).opacity(if active { 0.6 } else { 0.22 });
        stroke_curve(
            curve,
            plot,
            if active { px(1.5) } else { px(1.0) },
            color,
            window,
        );
    }

    // Combined response: fill to the 0 dB line, then a 3 px curve.
    if scene.curve.len() >= 2 {
        let zero_y = plot.top() + plot.size.height * db_to_norm(0.0);
        let mut area = PathBuilder::fill();
        area.move_to(point(plot.left(), zero_y));
        for &(freq, db) in scene.curve {
            area.line_to(graph_point(plot, freq, db));
        }
        area.line_to(point(plot.right(), zero_y));
        area.close();
        if let Ok(path) = area.build() {
            window.paint_path(path, scene.colors.fill);
        }
    }
    stroke_curve(scene.curve, plot, px(3.0), scene.colors.curve, window);

    // Handles: inactive first, active last so a neighbour never covers it.
    if scene.show_handles {
        let mut enabled: Vec<usize> = scene
            .peq
            .filters
            .iter()
            .enumerate()
            .filter_map(|(index, filter)| filter.enabled.then_some(index))
            .collect();
        enabled.sort_by_key(|&index| index == scene.active_band);

        let mono = Font {
            family: scene.mono_font.clone(),
            ..Default::default()
        };
        for &index in &enabled {
            let filter = &scene.peq.filters[index];
            let active = index == scene.active_band;
            let center = handle_center(plot, filter);
            let color = band_color(&scene.colors, index);
            // Active handle carries a 3 px spread box-shadow in the band colour.
            if active {
                let halo_radius = px(15.0);
                let halo = Bounds {
                    origin: point(center.x - halo_radius, center.y - halo_radius),
                    size: size(halo_radius * 2.0, halo_radius * 2.0),
                };
                window.paint_quad(quad(
                    halo,
                    halo_radius,
                    color.opacity(0.55),
                    px(0.0),
                    transparent_black(),
                    Default::default(),
                ));
            }
            // 24 px circle with a 2 px panel-coloured border.
            let radius = px(12.0);
            let dot = Bounds {
                origin: point(center.x - radius, center.y - radius),
                size: size(radius * 2.0, radius * 2.0),
            };
            window.paint_quad(quad(
                dot,
                radius,
                color,
                px(2.0),
                scene.colors.dot_border,
                Default::default(),
            ));

            let label = (index + 1).to_string();
            let number_font = Font {
                weight: FontWeight(700.0),
                ..mono.clone()
            };
            let font_size = px(10.0);
            let shaped = shape_label(
                &label,
                &number_font,
                font_size,
                scene.colors.on_accent,
                window,
            );
            let origin = point(center.x - shaped.width() / 2.0, center.y - font_size / 2.0);
            let _ = shaped.paint(origin, font_size, TextAlign::Left, None, window, cx);
        }
    }

    // Axis labels live in the gutters in mono 11 px medium.
    let mut axis_font = Font {
        family: scene.mono_font.clone(),
        ..Default::default()
    };
    axis_font.weight = FontWeight(500.0);
    let axis_size = px(11.0);
    let axis_line = px(11.0);
    let axis_color = scene.colors.axis_text;

    let paint_right =
        |text: &str, right_edge: Pixels, top: Pixels, window: &mut Window, cx: &mut App| {
            let shaped = shape_label(text, &axis_font, axis_size, axis_color, window);
            let origin = point(right_edge - shaped.width(), top);
            let _ = shaped.paint(origin, axis_line, TextAlign::Left, None, window, cx);
        };

    paint_right("dB", plot.left() - px(8.0), plot.top(), window, cx);
    for db in AXIS_DBS {
        let text = format_axis_db(db);
        let y = plot.top() + plot.size.height * db_to_norm(db as f32);
        paint_right(
            &text,
            plot.left() - px(8.0),
            y - axis_line / 2.0,
            window,
            cx,
        );
    }
    paint_right(
        "Hz",
        plot.left() - px(8.0),
        plot.bottom() + px(7.0),
        window,
        cx,
    );

    for (index, freq) in AXIS_FREQS.into_iter().enumerate() {
        let text = if freq >= 1_000.0 {
            format!("{}k", (freq / 1_000.0) as u32)
        } else {
            format!("{}", freq as u32)
        };
        let shaped = shape_label(&text, &axis_font, axis_size, axis_color, window);
        let x = if index == 0 {
            plot.left()
        } else if index == AXIS_FREQS.len() - 1 {
            plot.right() - shaped.width()
        } else {
            plot.left() + plot.size.width * freq_to_norm(freq) - shaped.width() / 2.0
        };
        let origin = point(x, plot.bottom() + px(7.0));
        let _ = shaped.paint(origin, axis_line, TextAlign::Left, None, window, cx);
    }
}

fn shape_label(
    text: &str,
    font: &Font,
    font_size: Pixels,
    color: Hsla,
    window: &Window,
) -> ShapedLine {
    let run = TextRun {
        len: text.len(),
        font: font.clone(),
        color,
        ..TextRun::default()
    };
    window.text_system().shape_line(
        SharedString::from(text.to_string()),
        font_size,
        &[run],
        None,
    )
}

fn paint_line(origin: Point<Pixels>, line_size: Size<Pixels>, color: Hsla, window: &mut Window) {
    window.paint_quad(quad(
        Bounds {
            origin,
            size: line_size,
        },
        px(0.0),
        color,
        px(0.0),
        transparent_black(),
        Default::default(),
    ));
}

fn paint_border(plot: Bounds<Pixels>, color: Hsla, window: &mut Window) {
    paint_line(
        point(plot.left(), plot.top()),
        size(plot.size.width, px(1.0)),
        color,
        window,
    );
    paint_line(
        point(plot.left(), plot.bottom() - px(1.0)),
        size(plot.size.width, px(1.0)),
        color,
        window,
    );
    paint_line(
        point(plot.left(), plot.top()),
        size(px(1.0), plot.size.height),
        color,
        window,
    );
    paint_line(
        point(plot.right() - px(1.0), plot.top()),
        size(px(1.0), plot.size.height),
        color,
        window,
    );
}

fn stroke_dashed_curve(
    points: &[CurvePoint],
    bounds: Bounds<Pixels>,
    width: Pixels,
    color: Hsla,
    window: &mut Window,
) {
    const DASH: f32 = 5.0;
    const GAP: f32 = 4.0;
    let screen: Vec<(f32, f32)> = points
        .iter()
        .map(|&(freq, db)| {
            let position = graph_point(bounds, freq, db);
            (position.x.as_f32(), position.y.as_f32())
        })
        .collect();
    if screen.len() < 2 {
        return;
    }
    let mut segments: Vec<Vec<(f32, f32)>> = Vec::new();
    let mut current: Vec<(f32, f32)> = Vec::new();
    let mut drawing = true;
    let mut remaining = DASH;
    let mut previous = screen[0];
    current.push(previous);
    for &next in &screen[1..] {
        let dx = next.0 - previous.0;
        let dy = next.1 - previous.1;
        let length = (dx * dx + dy * dy).sqrt();
        if length <= 0.001 {
            previous = next;
            continue;
        }
        let mut travelled = 0.0;
        while travelled < length {
            let step = remaining.min(length - travelled);
            travelled += step;
            let t = travelled / length;
            let x = previous.0 + dx * t;
            let y = previous.1 + dy * t;
            if drawing {
                current.push((x, y));
            }
            remaining -= step;
            if remaining <= 0.001 {
                if drawing && current.len() >= 2 {
                    segments.push(std::mem::take(&mut current));
                } else {
                    current.clear();
                }
                drawing = !drawing;
                remaining = if drawing { DASH } else { GAP };
                if drawing {
                    current.push((x, y));
                }
            }
        }
        previous = next;
    }
    if current.len() >= 2 {
        segments.push(current);
    }
    for segment in segments {
        let mut builder = PathBuilder::stroke(width);
        builder.move_to(point(px(segment[0].0), px(segment[0].1)));
        for &(x, y) in &segment[1..] {
            builder.line_to(point(px(x), px(y)));
        }
        if let Ok(path) = builder.build() {
            window.paint_path(path, color);
        }
    }
}

fn stroke_curve(
    points: &[CurvePoint],
    bounds: Bounds<Pixels>,
    width: Pixels,
    color: Hsla,
    window: &mut Window,
) {
    if points.len() < 2 {
        return;
    }
    let mut builder = PathBuilder::stroke(width);
    for (index, &(freq, db)) in points.iter().enumerate() {
        let position = graph_point(bounds, freq, db);
        if index == 0 {
            builder.move_to(position);
        } else {
            builder.line_to(position);
        }
    }
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}
