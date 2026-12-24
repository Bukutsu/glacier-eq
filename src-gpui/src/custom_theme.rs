// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Custom theme palette derivation, WCAG contrast adjustment, and color-picker math.
//!
//! Stores the palette under the existing `custom_theme` key in `settings.json`
//! (matching the 0.20.0 schema and Android's `custom_theme_json`) so both
//! platforms share identical presets, swatches, contrast rules, and HSV/RGB/HSL math.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::palette::{self, Palette};
use crate::settings::AppSettings;

pub const CUSTOM_THEME_KEY: &str = "custom_theme";
pub const CUSTOM_THEME_GPUI_NAME: &str = "Glacier Custom";
pub const DEFAULT_ACCENT: &str = "#5370b5";
pub const DEFAULT_BACKGROUND: &str = "#20212b";
pub const DEFAULT_FOREGROUND: &str = "#c4c8da";
pub const MAX_RECENT_COLORS: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorRole {
    Accent,
    Background,
    Foreground,
}

impl ColorRole {
    pub const ALL: [Self; 3] = [Self::Accent, Self::Background, Self::Foreground];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorFormat {
    Hex,
    Rgb,
    Hsl,
}

impl ColorFormat {
    pub const ALL: [Self; 3] = [Self::Hex, Self::Rgb, Self::Hsl];

    pub fn label(self) -> &'static str {
        match self {
            Self::Hex => "HEX",
            Self::Rgb => "RGB",
            Self::Hsl => "HSL",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeBaseColors {
    pub accent: String,
    pub background: String,
    pub foreground: String,
    pub panel: String,
    pub field: String,
    pub muted: String,
    pub surface: String,
    pub soft: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomTheme {
    pub accent: String,
    pub background: String,
    pub foreground: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<ThemeBaseColors>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recent: Vec<String>,
}

impl Default for CustomTheme {
    fn default() -> Self {
        Self {
            accent: DEFAULT_ACCENT.to_string(),
            background: DEFAULT_BACKGROUND.to_string(),
            foreground: DEFAULT_FOREGROUND.to_string(),
            base: None,
            recent: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct QuickPalette {
    pub label_key: &'static str,
    pub background: &'static str,
    pub accent: &'static str,
    pub foreground: &'static str,
}

pub const QUICK_PALETTES: [QuickPalette; 4] = [
    QuickPalette {
        label_key: "settings:customTheme.palettes.mauve",
        background: "#211c26",
        accent: "#b9799d",
        foreground: "#eee2eb",
    },
    QuickPalette {
        label_key: "settings:customTheme.palettes.violet",
        background: "#20192d",
        accent: "#a88bc9",
        foreground: "#eee7f6",
    },
    QuickPalette {
        label_key: "settings:customTheme.palettes.midnight",
        background: "#172233",
        accent: "#c4a96b",
        foreground: "#e3eaf5",
    },
    QuickPalette {
        label_key: "settings:customTheme.palettes.plum",
        background: "#241a29",
        accent: "#c3779a",
        foreground: "#f0e3ee",
    },
];

pub const ACCENT_SWATCHES: [&str; 18] = [
    "#a8bdd4", "#9fc3c1", "#b2c2a4", "#d7c3a1", "#d6a9ba", "#c6b4d9", "#7797be", "#73a7a6",
    "#83a88e", "#c4a96b", "#c181a4", "#a88bc9", "#435d80", "#3e696b", "#536b50", "#866746",
    "#88536c", "#705884",
];

pub const BACKGROUND_SWATCHES: [&str; 18] = [
    "#e7edf5", "#e1eeee", "#e7eddf", "#f0e8d9", "#f1e4e8", "#ebe4f3", "#8396af", "#779c9e",
    "#87967d", "#ab977a", "#a88292", "#9280aa", "#172233", "#192a29", "#202a23", "#292523",
    "#241a29", "#20192d",
];

pub const FOREGROUND_SWATCHES: [&str; 18] = [
    "#e3eaf5", "#deefee", "#e6eee9", "#f0e7d8", "#eee2eb", "#eee7f6", "#899fbf", "#76a9a8",
    "#8fa581", "#b39b70", "#b58298", "#a087c0", "#27384f", "#23454a", "#354732", "#493a2e",
    "#4d3241", "#403449",
];

pub fn swatches_for_role(role: ColorRole) -> &'static [&'static str; 18] {
    match role {
        ColorRole::Accent => &ACCENT_SWATCHES,
        ColorRole::Background => &BACKGROUND_SWATCHES,
        ColorRole::Foreground => &FOREGROUND_SWATCHES,
    }
}

pub fn read_from_settings(settings: &AppSettings) -> Option<CustomTheme> {
    let value = settings.extra.get(CUSTOM_THEME_KEY)?;
    serde_json::from_value::<CustomTheme>(value.clone()).ok()
}

pub fn write_to_settings(settings: &mut AppSettings, theme: &CustomTheme) {
    if let Ok(value) = serde_json::to_value(theme) {
        settings.extra.insert(CUSTOM_THEME_KEY.to_string(), value);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HsvColor {
    pub hue: f64,
    pub saturation: f64,
    pub brightness: f64,
}

pub fn normalize_hex(value: &str) -> Option<String> {
    let trimmed = value.trim().strip_prefix('#').unwrap_or(value.trim());
    let lower = trimmed.to_ascii_lowercase();
    if lower.len() == 6 && lower.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(format!("#{lower}"))
    } else if lower.len() == 3 && lower.bytes().all(|b| b.is_ascii_hexdigit()) {
        let mut expanded = String::with_capacity(7);
        expanded.push('#');
        for ch in lower.chars() {
            expanded.push(ch);
            expanded.push(ch);
        }
        Some(expanded)
    } else {
        None
    }
}

pub fn parse_rgb(hex: &str) -> Option<[u8; 3]> {
    let norm = normalize_hex(hex)?;
    let r = u8::from_str_radix(&norm[1..3], 16).ok()?;
    let g = u8::from_str_radix(&norm[3..5], 16).ok()?;
    let b = u8::from_str_radix(&norm[5..7], 16).ok()?;
    Some([r, g, b])
}

pub fn rgb_to_hex(rgb: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

pub fn hex_to_rgba_u32(hex: &str, alpha: u8) -> u32 {
    let [r, g, b] = parse_rgb(hex).unwrap_or([0, 0, 0]);
    ((r as u32) << 24) | ((g as u32) << 16) | ((b as u32) << 8) | (alpha as u32)
}

pub fn rgba_u32_to_hex(color: u32) -> String {
    let r = ((color >> 24) & 0xff) as u8;
    let g = ((color >> 16) & 0xff) as u8;
    let b = ((color >> 8) & 0xff) as u8;
    rgb_to_hex([r, g, b])
}

pub fn mix_hex(a: &str, b: &str, weight: f64) -> String {
    let ca = parse_rgb(a).unwrap_or([0, 0, 0]);
    let cb = parse_rgb(b).unwrap_or([0, 0, 0]);
    let t = weight.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| -> u8 {
        (f64::from(x) * (1.0 - t) + f64::from(y) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    rgb_to_hex([mix(ca[0], cb[0]), mix(ca[1], cb[1]), mix(ca[2], cb[2])])
}

pub fn luminance(hex: &str) -> f64 {
    let [r, g, b] = parse_rgb(hex).unwrap_or([0, 0, 0]);
    let linear = |c: u8| -> f64 {
        let v = f64::from(c) / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    linear(r) * 0.2126 + linear(g) * 0.7152 + linear(b) * 0.0722
}

pub fn contrast_ratio_lums(first: f64, second: f64) -> f64 {
    let hi = first.max(second);
    let lo = first.min(second);
    (hi + 0.05) / (lo + 0.05)
}

pub fn contrast(a: &str, b: &str) -> f64 {
    contrast_ratio_lums(luminance(a), luminance(b))
}

pub fn readable_text(background: &str) -> &'static str {
    if contrast(background, "#ffffff") >= contrast(background, "#000000") {
        "#ffffff"
    } else {
        "#000000"
    }
}

pub fn readable_shade(color: &str, surfaces: &[&str], min_ratio: f64) -> String {
    let lums: Vec<f64> = surfaces.iter().map(|s| luminance(s)).collect();
    let min_contrast = |hex: &str| -> f64 {
        let value = luminance(hex);
        lums.iter()
            .map(|surface| contrast_ratio_lums(value, *surface))
            .fold(f64::INFINITY, f64::min)
    };
    if min_contrast(color) >= min_ratio {
        return color.to_string();
    }
    let white = min_contrast("#ffffff");
    let black = min_contrast("#000000");
    let target = if white >= black { "#ffffff" } else { "#000000" };
    if white.max(black) < min_ratio {
        return target.to_string();
    }
    let mut low = 0.0;
    let mut high = 1.0;
    for _ in 0..10 {
        let mid = (low + high) / 2.0;
        if min_contrast(&mix_hex(color, target, mid)) >= min_ratio {
            high = mid;
        } else {
            low = mid;
        }
    }
    mix_hex(color, target, high)
}

pub fn recent_colors(colors: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for raw in colors {
        if let Some(norm) = normalize_hex(raw)
            && !out.contains(&norm)
        {
            out.push(norm);
            if out.len() >= MAX_RECENT_COLORS {
                break;
            }
        }
    }
    out
}

pub fn capture_from_palette(p: &Palette) -> CustomTheme {
    let soft = rgba_u32_to_hex(p.accent);
    let surface = mix_hex(&soft, &rgba_u32_to_hex(p.foreground), 0.10);
    let base = ThemeBaseColors {
        accent: rgba_u32_to_hex(p.primary),
        background: rgba_u32_to_hex(p.background),
        foreground: rgba_u32_to_hex(p.foreground),
        panel: rgba_u32_to_hex(p.card),
        field: rgba_u32_to_hex(p.field_background),
        muted: rgba_u32_to_hex(p.muted_foreground),
        surface,
        soft,
    };
    CustomTheme {
        accent: base.accent.clone(),
        background: base.background.clone(),
        foreground: base.foreground.clone(),
        base: Some(base),
        recent: Vec::new(),
    }
}

pub fn effective_colors(saved: Option<&CustomTheme>) -> (String, String, String) {
    let accent = saved
        .and_then(|c| normalize_hex(&c.accent))
        .unwrap_or_else(|| DEFAULT_ACCENT.to_string());
    let background = saved
        .and_then(|c| normalize_hex(&c.background))
        .unwrap_or_else(|| DEFAULT_BACKGROUND.to_string());
    let foreground = saved
        .and_then(|c| normalize_hex(&c.foreground))
        .unwrap_or_else(|| DEFAULT_FOREGROUND.to_string());
    (accent, background, foreground)
}

pub fn reset_to_base(saved: &CustomTheme) -> CustomTheme {
    let (accent, background, foreground) = match &saved.base {
        Some(base) => (
            normalize_hex(&base.accent).unwrap_or_else(|| DEFAULT_ACCENT.to_string()),
            normalize_hex(&base.background).unwrap_or_else(|| DEFAULT_BACKGROUND.to_string()),
            normalize_hex(&base.foreground).unwrap_or_else(|| DEFAULT_FOREGROUND.to_string()),
        ),
        None => (
            DEFAULT_ACCENT.to_string(),
            DEFAULT_BACKGROUND.to_string(),
            DEFAULT_FOREGROUND.to_string(),
        ),
    };
    CustomTheme {
        accent,
        background,
        foreground,
        base: saved.base.clone(),
        recent: saved.recent.clone(),
    }
}

pub fn with_role_color(saved: &CustomTheme, role: ColorRole, raw_hex: &str) -> Option<CustomTheme> {
    let hex = normalize_hex(raw_hex)?;
    let (mut accent, mut background, mut foreground) = effective_colors(Some(saved));
    match role {
        ColorRole::Accent => accent = hex.clone(),
        ColorRole::Background => background = hex.clone(),
        ColorRole::Foreground => foreground = hex.clone(),
    }
    let mut next_recent = Vec::with_capacity(saved.recent.len() + 1);
    next_recent.push(hex);
    next_recent.extend(saved.recent.iter().cloned());
    Some(CustomTheme {
        accent,
        background,
        foreground,
        base: saved.base.clone(),
        recent: recent_colors(&next_recent),
    })
}

pub fn is_dark_swatch(hex: &str) -> bool {
    luminance(hex) < 0.08
}

fn from_rgb_unit(rgb: [f64; 3], previous_hue: f64) -> HsvColor {
    let [r, g, b] = rgb;
    let high = r.max(g).max(b);
    let low = r.min(g).min(b);
    let diff = high - low;
    let hue = if diff > 0.0 {
        let sector = if (high - r).abs() < f64::EPSILON {
            (g - b) / diff
        } else if (high - g).abs() < f64::EPSILON {
            (b - r) / diff + 2.0
        } else {
            (r - g) / diff + 4.0
        };
        (sector * 60.0 + 360.0) % 360.0
    } else {
        previous_hue.rem_euclid(360.0)
    };
    let saturation = if high > 0.0 { diff / high } else { 0.0 };
    HsvColor {
        hue,
        saturation: saturation.clamp(0.0, 1.0),
        brightness: high.clamp(0.0, 1.0),
    }
}

pub fn hsv_to_rgb_unit(color: HsvColor) -> [f64; 3] {
    let h = color.hue.rem_euclid(360.0);
    let s = color.saturation.clamp(0.0, 1.0);
    let v = color.brightness.clamp(0.0, 1.0);
    let chroma = v * s;
    let sector = h / 60.0;
    let second = chroma * (1.0 - (sector.rem_euclid(2.0) - 1.0).abs());
    let (r1, g1, b1) = match sector.floor() as i32 {
        0 => (chroma, second, 0.0),
        1 => (second, chroma, 0.0),
        2 => (0.0, chroma, second),
        3 => (0.0, second, chroma),
        4 => (second, 0.0, chroma),
        _ => (chroma, 0.0, second),
    };
    let m = v - chroma;
    [
        (r1 + m).clamp(0.0, 1.0),
        (g1 + m).clamp(0.0, 1.0),
        (b1 + m).clamp(0.0, 1.0),
    ]
}

pub fn hex_to_hsv(hex: &str, previous_hue: f64) -> HsvColor {
    let [r, g, b] = parse_rgb(hex).unwrap_or([0, 0, 0]);
    from_rgb_unit(
        [
            f64::from(r) / 255.0,
            f64::from(g) / 255.0,
            f64::from(b) / 255.0,
        ],
        previous_hue,
    )
}

pub fn hsv_to_hex(color: HsvColor) -> String {
    let [r, g, b] = hsv_to_rgb_unit(color);
    rgb_to_hex([
        (r * 255.0).round().clamp(0.0, 255.0) as u8,
        (g * 255.0).round().clamp(0.0, 255.0) as u8,
        (b * 255.0).round().clamp(0.0, 255.0) as u8,
    ])
}

fn trim_number(value: f64) -> String {
    let rounded = (value * 100.0).round() / 100.0;
    let text = format!("{rounded:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

pub fn format_picker_color(color: HsvColor, format: ColorFormat) -> String {
    match format {
        ColorFormat::Hex => hsv_to_hex(color).to_ascii_uppercase(),
        ColorFormat::Rgb => {
            let [r, g, b] = hsv_to_rgb_unit(color);
            format!(
                "{}, {}, {}",
                (r * 255.0).round() as u8,
                (g * 255.0).round() as u8,
                (b * 255.0).round() as u8
            )
        }
        ColorFormat::Hsl => {
            let v = color.brightness.clamp(0.0, 1.0);
            let s = color.saturation.clamp(0.0, 1.0);
            let l = v * (1.0 - s / 2.0);
            let hsl_s = if l == 0.0 || l == 1.0 {
                0.0
            } else {
                (v - l) / l.min(1.0 - l)
            };
            format!(
                "{}°, {}%, {}%",
                trim_number(color.hue.rem_euclid(360.0)),
                trim_number(hsl_s * 100.0),
                trim_number(l * 100.0)
            )
        }
    }
}

pub fn parse_picker_color(raw: &str, format: ColorFormat, previous_hue: f64) -> Option<HsvColor> {
    if format == ColorFormat::Hex {
        let hex = normalize_hex(raw)?;
        return Some(hex_to_hsv(&hex, previous_hue));
    }
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    let inner = if let Some(rest) = lower
        .strip_prefix("rgb(")
        .or_else(|| lower.strip_prefix("hsl("))
        && let Some(content) = rest.strip_suffix(')')
    {
        content.trim()
    } else {
        trimmed
    };
    let parts: Vec<&str> = if inner.contains(',') {
        inner.split(',').map(str::trim).collect()
    } else {
        inner.split_whitespace().collect()
    };
    if parts.len() != 3 {
        return None;
    }
    let mut numbers = [0.0f64; 3];
    for (idx, part) in parts.iter().enumerate() {
        let cleaned = match (format, idx) {
            (ColorFormat::Hsl, 0) => part.strip_suffix('°').unwrap_or(part),
            (ColorFormat::Hsl, _) => part.strip_suffix('%').unwrap_or(part),
            _ => part,
        };
        if cleaned.is_empty()
            || !cleaned.bytes().all(|b| b.is_ascii_digit() || b == b'.')
            || cleaned.chars().filter(|c| *c == '.').count() > 1
            || cleaned == "."
        {
            return None;
        }
        let parsed: f64 = cleaned.parse().ok()?;
        if !parsed.is_finite() {
            return None;
        }
        numbers[idx] = parsed;
    }
    match format {
        ColorFormat::Rgb => {
            if numbers.iter().any(|n| *n > 255.0) {
                return None;
            }
            Some(from_rgb_unit(
                [numbers[0] / 255.0, numbers[1] / 255.0, numbers[2] / 255.0],
                previous_hue,
            ))
        }
        ColorFormat::Hsl => {
            let [hue, sat, light] = numbers;
            if hue > 360.0 || sat > 100.0 || light > 100.0 {
                return None;
            }
            let l = light / 100.0;
            let v = l + (sat / 100.0) * l.min(1.0 - l);
            let s = if v > 0.0 { 2.0 * (v - l) / v } else { 0.0 };
            Some(HsvColor {
                hue: hue.rem_euclid(360.0),
                saturation: s.clamp(0.0, 1.0),
                brightness: v.clamp(0.0, 1.0),
            })
        }
        ColorFormat::Hex => unreachable!(),
    }
}

pub struct ResolvedCustomTheme {
    pub is_dark: bool,
    pub text_adjusted: bool,
    pub palette: Palette,
    pub background: String,
    pub panel: String,
    pub field: String,
    pub surface: String,
    pub soft: String,
    pub muted: String,
    pub input_border: String,
    pub foreground: String,
    pub primary: String,
    pub on_accent: String,
    pub ring: String,
}

impl ResolvedCustomTheme {
    pub fn theme_json(&self) -> String {
        let mode = if self.is_dark { "dark" } else { "light" };
        let hex_ff = |s: &str| format!("{s}ff");
        let hex_a = |s: &str, a: &str| format!("{s}{a}");
        let primary_hover = mix_hex(
            &self.primary,
            if self.is_dark { "#000000" } else { "#ffffff" },
            0.08,
        );
        let sidebar = mix_hex(
            &self.background,
            if self.is_dark { "#000000" } else { "#ffffff" },
            0.08,
        );
        let popover = mix_hex(
            &self.panel,
            if self.is_dark { "#ffffff" } else { "#000000" },
            0.04,
        );
        let border = mix_hex(&self.background, &self.foreground, 0.14);
        let overlay = if self.is_dark {
            "#101014cc"
        } else {
            "#00000066"
        };
        let danger = if self.is_dark { "#ff6467" } else { "#c10007" };
        let warning = if self.is_dark { "#ffb900" } else { "#993e00" };
        let p = &self.palette;
        let mut colors = Map::new();
        let mut put = |k: &str, v: String| {
            colors.insert(k.to_string(), Value::String(v));
        };
        put("accent.background", hex_ff(&self.soft));
        put("accent.foreground", hex_ff(&self.foreground));
        put("accordion.background", hex_ff(&self.field));
        put("background", hex_ff(&self.background));
        put("border", hex_ff(&border));
        put("group_box.background", hex_ff(&self.panel));
        put("group_box.foreground", hex_ff(&self.foreground));
        put("caret", hex_ff(&self.foreground));
        put("chart.1", rgba_u32_to_hex(p.plot_colors[6]) + "ff");
        put("chart.2", rgba_u32_to_hex(p.plot_colors[0]) + "ff");
        put("chart.3", rgba_u32_to_hex(p.plot_colors[3]) + "ff");
        put("chart.4", rgba_u32_to_hex(p.plot_colors[1]) + "ff");
        put("chart.5", rgba_u32_to_hex(p.plot_colors[7]) + "ff");
        put("chart.bullish", rgba_u32_to_hex(p.plot_colors[3]) + "ff");
        put("chart.bearish", rgba_u32_to_hex(p.plot_colors[0]) + "ff");
        put(
            "chart.grid",
            hex_ff(&mix_hex(&self.background, &self.foreground, 0.12)),
        );
        put("danger.background", hex_ff(danger));
        put("danger.foreground", hex_ff(&self.field));
        put("description_list.label.background", hex_ff(&self.panel));
        put("description_list.label.foreground", hex_ff(&self.muted));
        put("drag.border", hex_ff(&self.ring));
        put("drop_target.background", hex_a(&self.primary, "33"));
        put("foreground", hex_ff(&self.foreground));
        put("info.background", hex_ff(&self.ring));
        put("info.foreground", hex_ff(&self.field));
        put("input.border", hex_ff(&self.input_border));
        put("link", hex_ff(&self.foreground));
        put("link.active", hex_ff(readable_text(&self.background)));
        put("link.hover", hex_ff(&self.foreground));
        put("list.background", hex_ff(&self.panel));
        put("list.active.background", hex_ff(&self.soft));
        put("list.active.border", hex_ff(&self.primary));
        put("list.even.background", hex_ff(&self.panel));
        put("list.head.background", hex_ff(&popover));
        put("list.highlight.foreground", hex_ff(&self.ring));
        put("list.hover.background", hex_ff(&self.soft));
        put("muted.background", hex_ff(&self.soft));
        put("muted.foreground", hex_ff(&self.muted));
        put("popover.background", hex_ff(&popover));
        put("popover.foreground", hex_ff(&self.foreground));
        put("primary.background", hex_ff(&self.primary));
        put("primary.active.background", hex_ff(&primary_hover));
        put("primary.foreground", hex_ff(&self.on_accent));
        put("primary.hover.background", hex_ff(&primary_hover));
        put("progress.bar.background", hex_ff(&self.primary));
        put("ring", hex_ff(&self.ring));
        put("scrollbar.background", hex_a(&self.panel, "00"));
        put("scrollbar.thumb.background", hex_ff(&self.surface));
        put("scrollbar.thumb.hover.background", hex_ff(&self.soft));
        put("secondary.background", hex_ff(&self.soft));
        put("secondary.active.background", hex_ff(&self.surface));
        put("secondary.foreground", hex_ff(&self.foreground));
        put("secondary.hover.background", hex_ff(&self.surface));
        put("selection.background", hex_a(&self.primary, "4c"));
        put("sidebar.background", hex_ff(&sidebar));
        put("sidebar.accent.background", hex_ff(&self.soft));
        put("sidebar.accent.foreground", hex_ff(&self.foreground));
        put("sidebar.border", hex_ff(&border));
        put("sidebar.foreground", hex_ff(&self.foreground));
        put("sidebar.primary.background", hex_ff(&self.primary));
        put("sidebar.primary.foreground", hex_ff(&self.on_accent));
        put("skeleton.background", hex_ff(&self.soft));
        put("slider.background", hex_a(&self.muted, "4c"));
        put("slider.thumb.background", hex_ff(&self.ring));
        put(
            "success.background",
            rgba_u32_to_hex(p.plot_colors[3]) + "ff",
        );
        put("success.foreground", hex_ff(&self.field));
        put(
            "switch.background",
            hex_ff(&mix_hex(&self.field, &self.foreground, 0.25)),
        );
        put("switch.thumb.background", hex_a(&self.foreground, "cc"));
        put("tab.background", hex_ff(&self.panel));
        put("tab.active.background", hex_ff(&self.soft));
        put("tab.active.foreground", hex_ff(&self.foreground));
        put("tab_bar.background", hex_ff(&self.panel));
        put("tab_bar.segmented.background", hex_ff(&popover));
        put("tab.foreground", hex_ff(&self.muted));
        put("table.background", hex_ff(&self.panel));
        put("table.head.foreground", hex_ff(&self.muted));
        put("table.row.border", hex_ff(&border));
        put("title_bar.background", hex_ff(&self.panel));
        put("title_bar.border", hex_ff(&border));
        put("status_bar.background", hex_ff(&self.panel));
        put("status_bar.border", hex_ff(&border));
        put("warning.background", hex_ff(warning));
        put("warning.foreground", hex_ff(&self.field));
        put("overlay", overlay.to_string());
        put("window.border", hex_ff(&border));
        put("base.red", rgba_u32_to_hex(p.destructive) + "ff");
        put("base.red.light", rgba_u32_to_hex(p.plot_colors[0]) + "ff");
        put("base.green", rgba_u32_to_hex(p.green) + "ff");
        put("base.green.light", rgba_u32_to_hex(p.plot_colors[3]) + "ff");
        put("base.blue", rgba_u32_to_hex(p.blue) + "ff");
        put("base.blue.light", rgba_u32_to_hex(p.plot_colors[6]) + "ff");
        put("base.yellow", rgba_u32_to_hex(p.yellow) + "ff");
        put(
            "base.yellow.light",
            rgba_u32_to_hex(p.plot_colors[2]) + "ff",
        );
        put("base.magenta", rgba_u32_to_hex(p.plot_colors[7]) + "ff");
        put(
            "base.magenta.light",
            rgba_u32_to_hex(p.plot_colors[7]) + "ff",
        );
        put("base.cyan", rgba_u32_to_hex(p.cyan) + "ff");
        put("base.cyan.light", rgba_u32_to_hex(p.plot_colors[5]) + "ff");
        put("table.even.background", hex_ff(&self.panel));
        put("table.hover.background", hex_ff(&self.soft));
        put("table.active.background", hex_ff(&self.soft));
        let doc = json!({
            "name": "Glacier EQ Custom",
            "author": "Glacier EQ",
            "themes": [{
                "is_default": false,
                "name": CUSTOM_THEME_GPUI_NAME,
                "mode": mode,
                "colors": Value::Object(colors),
            }]
        });
        doc.to_string()
    }
}

pub fn resolve_custom_theme(saved: Option<&CustomTheme>) -> ResolvedCustomTheme {
    let (accent, background, raw_foreground) = effective_colors(saved);
    let neutral = readable_text(&background);
    let is_dark = neutral == "#ffffff";
    let base = saved
        .and_then(|s| s.base.as_ref())
        .filter(|b| normalize_hex(&b.background).as_deref() == Some(background.as_str()));

    let tint = |weight: f64| -> String {
        let tinted = mix_hex(&background, neutral, weight);
        if contrast(neutral, &tinted) >= 4.5 {
            tinted
        } else {
            mix_hex(&background, readable_text(neutral), weight)
        }
    };

    let panel = base
        .and_then(|b| normalize_hex(&b.panel))
        .unwrap_or_else(|| tint(0.04));
    let field = base
        .and_then(|b| normalize_hex(&b.field))
        .unwrap_or_else(|| tint(0.075));
    let surface = base
        .and_then(|b| normalize_hex(&b.surface))
        .unwrap_or_else(|| tint(0.16));
    let soft = base
        .and_then(|b| normalize_hex(&b.soft))
        .unwrap_or_else(|| tint(0.10));

    let surfaces = [
        background.as_str(),
        panel.as_str(),
        field.as_str(),
        soft.as_str(),
        surface.as_str(),
    ];
    let foreground = readable_shade(&raw_foreground, &surfaces, 4.5);
    let text_adjusted = foreground != raw_foreground;

    let muted_seed = base
        .filter(|b| normalize_hex(&b.foreground).as_deref() == Some(foreground.as_str()))
        .and_then(|b| normalize_hex(&b.muted))
        .unwrap_or_else(|| mix_hex(&foreground, &background, 0.19));
    let muted = readable_shade(
        &muted_seed,
        &[
            background.as_str(),
            panel.as_str(),
            field.as_str(),
            soft.as_str(),
        ],
        4.5,
    );
    let input_border = readable_shade(
        &mix_hex(&field, &foreground, 0.38),
        &[background.as_str(), panel.as_str(), field.as_str()],
        3.0,
    );
    let primary = readable_shade(&accent, &[background.as_str(), panel.as_str()], 3.0);
    let on_accent = readable_text(&primary).to_string();
    let ring = readable_shade(
        &accent,
        &[background.as_str(), panel.as_str(), field.as_str()],
        3.0,
    );

    let border = mix_hex(&background, &foreground, 0.14);
    let popover = mix_hex(&panel, if is_dark { "#ffffff" } else { "#000000" }, 0.04);
    let sidebar = mix_hex(
        &background,
        if is_dark { "#000000" } else { "#ffffff" },
        0.08,
    );
    let grid = mix_hex(&background, &foreground, 0.10);
    let grid_strong = mix_hex(&background, &foreground, 0.22);
    let template_id = if is_dark {
        palette::DEFAULT_ID
    } else {
        "tokyo-night-day"
    };
    let mut palette = palette::palette(template_id).expect("embedded template palette");
    palette.background = hex_to_rgba_u32(&background, 0xff);
    palette.foreground = hex_to_rgba_u32(&foreground, 0xff);
    palette.card = hex_to_rgba_u32(&panel, 0xff);
    palette.popover = hex_to_rgba_u32(&popover, 0xff);
    palette.popover_foreground = hex_to_rgba_u32(&foreground, 0xff);
    palette.muted_foreground = hex_to_rgba_u32(&muted, 0xff);
    palette.line_soft = hex_to_rgba_u32(&border, 0xff);
    palette.line_subtle = hex_to_rgba_u32(&border, 0xff);
    palette.line_medium = hex_to_rgba_u32(&border, 0xff);
    palette.input = hex_to_rgba_u32(&input_border, 0xff);
    palette.field_background = hex_to_rgba_u32(&field, 0xff);
    palette.bg_dark = hex_to_rgba_u32(&field, 0xff);
    palette.accent = hex_to_rgba_u32(&soft, 0xff);
    palette.accent_foreground = hex_to_rgba_u32(&foreground, 0xff);
    palette.primary = hex_to_rgba_u32(&primary, 0xff);
    palette.primary_foreground = hex_to_rgba_u32(&on_accent, 0xff);
    palette.ring = hex_to_rgba_u32(&ring, 0xff);
    palette.sidebar = hex_to_rgba_u32(&sidebar, 0xff);
    palette.on_accent = hex_to_rgba_u32(&on_accent, 0xff);
    palette.canvas_grid = hex_to_rgba_u32(&grid, 0xff);
    palette.canvas_grid_strong = hex_to_rgba_u32(&grid_strong, 0xff);

    ResolvedCustomTheme {
        is_dark,
        text_adjusted,
        palette,
        background,
        panel,
        field,
        surface,
        soft,
        muted,
        input_border,
        foreground,
        primary,
        on_accent,
        ring,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_short_and_full_hex() {
        assert_eq!(normalize_hex("#ABC"), Some("#aabbcc".to_string()));
        assert_eq!(normalize_hex("5370B5"), Some("#5370b5".to_string()));
        assert_eq!(normalize_hex("  #241A29 "), Some("#241a29".to_string()));
        assert_eq!(normalize_hex("#12345"), None);
        assert_eq!(normalize_hex("zzzzzz"), None);
    }

    #[test]
    fn hsv_hex_roundtrip_and_formats() {
        let hsv = hex_to_hsv("#c3779a", 0.0);
        assert_eq!(hsv_to_hex(hsv), "#c3779a");
        assert_eq!(format_picker_color(hsv, ColorFormat::Hex), "#C3779A");
        assert_eq!(format_picker_color(hsv, ColorFormat::Rgb), "195, 119, 154");
        let parsed_rgb = parse_picker_color("rgb(195, 119, 154)", ColorFormat::Rgb, 0.0).unwrap();
        assert_eq!(hsv_to_hex(parsed_rgb), "#c3779a");
        let hsl_text = format_picker_color(hsv, ColorFormat::Hsl);
        let parsed_hsl = parse_picker_color(&hsl_text, ColorFormat::Hsl, 0.0).unwrap();
        assert_eq!(hsv_to_hex(parsed_hsl), "#c3779a");
        assert!(parse_picker_color("300, 0, 0", ColorFormat::Rgb, 0.0).is_none());
        assert!(parse_picker_color("361, 50, 50", ColorFormat::Hsl, 0.0).is_none());
    }

    #[test]
    fn contrast_adjusts_unreadable_foreground() {
        let low = CustomTheme {
            accent: "#241a29".to_string(),
            background: "#241a29".to_string(),
            foreground: "#2b2230".to_string(),
            base: None,
            recent: Vec::new(),
        };
        let resolved = resolve_custom_theme(Some(&low));
        assert!(resolved.is_dark);
        assert!(resolved.text_adjusted);
        assert!(contrast(&resolved.foreground, &resolved.background) >= 4.5);
        assert!(contrast(&resolved.primary, &resolved.background) >= 3.0);
    }

    #[test]
    fn recent_colors_deduplicates_and_caps() {
        let mut theme = CustomTheme::default();
        for color in [
            "#111111", "#222222", "#333333", "#444444", "#555555", "#666666", "#777777", "#222222",
        ] {
            theme = with_role_color(&theme, ColorRole::Accent, color).unwrap();
        }
        assert_eq!(theme.recent.len(), MAX_RECENT_COLORS);
        assert_eq!(theme.recent[0], "#222222");
        assert_eq!(theme.recent[1], "#777777");
        assert!(!theme.recent.contains(&"#111111".to_string()));
    }

    #[test]
    fn theme_json_is_valid() {
        let resolved = resolve_custom_theme(Some(&CustomTheme {
            accent: "#c3779a".to_string(),
            background: "#241a29".to_string(),
            foreground: "#f0e3ee".to_string(),
            base: None,
            recent: Vec::new(),
        }));
        let parsed: serde_json::Value = serde_json::from_str(&resolved.theme_json()).unwrap();
        assert_eq!(parsed["themes"][0]["name"], CUSTOM_THEME_GPUI_NAME);
        assert_eq!(parsed["themes"][0]["mode"], "dark");
    }
}
