#!/usr/bin/env python3
# Copyright (c) 2026 Bukutsu
# SPDX-License-Identifier: GPL-3.0-only
#
# Generate the GPUI Kit theme set and the native palette table from the
# TypeScript app's CSS custom properties (src/styles/{tokens,base,colors}.css).
# Run from the repository root:
#   python3 src-gpui/scripts/gen_themes.py

from __future__ import annotations

import json
import pathlib
import re

ROOT = pathlib.Path(__file__).resolve().parents[2]
STYLE_FILES = [
    "tokens", "base", "colors", "ui", "alerts", "toasts", "profiles",
    "configuration", "dialogs", "titlebar",
]

THEMES = [
    ("tokyo-night", "Glacier Tokyo Night", True),
    ("tokyo-night-storm", "Glacier Tokyo Night Storm", True),
    ("tokyo-night-day", "Glacier Tokyo Night Day", False),
    ("nord", "Glacier Nord", True),
    ("dracula", "Glacier Dracula", True),
    ("gruvbox", "Glacier Gruvbox", True),
    ("catppuccin-mocha", "Glacier Catppuccin Mocha", True),
    ("catppuccin-latte", "Glacier Catppuccin Latte", False),
]

NAMED_RGB = {
    "transparent": (0.0, 0.0, 0.0, 0.0),
    "white": (1.0, 1.0, 1.0, 1.0),
    "black": (0.0, 0.0, 0.0, 1.0),
    "red": (1.0, 0.0, 0.0, 1.0),
}


def strip_comments(text: str) -> str:
    return re.sub(r"/\*.*?\*/", "", text, flags=re.S)


def split_top(text: str, sep: str = ",") -> list[str]:
    parts, depth, current = [], 0, []
    for ch in text:
        if ch == "(":
            depth += 1
        elif ch == ")":
            depth -= 1
        if ch == sep and depth == 0:
            parts.append("".join(current))
            current = []
        else:
            current.append(ch)
    parts.append("".join(current))
    return parts


def parse_blocks(text: str):
    result, index, n = [], 0, len(text)
    while index < n:
        brace = text.find("{", index)
        if brace < 0:
            break
        selector = text[index:brace].strip().split("}")[-1].strip()
        depth, end = 1, brace + 1
        while end < n and depth:
            if text[end] == "{":
                depth += 1
            elif text[end] == "}":
                depth -= 1
            end += 1
        result.append((selector, text[brace + 1 : end - 1]))
        index = end
    return result


def matches_theme(selector: str, theme: str) -> int | None:
    selector = selector.strip()
    if selector == ":root":
        return 1
    match = re.fullmatch(r':root\[data-theme="([^"]+)"\]', selector)
    if match:
        return 2 if match.group(1) == theme else None
    match = re.fullmatch(r":root:is\((.*)\)", selector)
    if match:
        listed = re.findall(r'\[data-theme="([^"]+)"\]', match.group(1))
        return 2 if theme in listed else None
    return None


def collect_vars(theme: str) -> dict[str, str]:
    values: dict[str, str] = {}
    specificity: dict[str, int] = {}
    for name in STYLE_FILES:
        text = strip_comments((ROOT / "src/styles" / f"{name}.css").read_text())
        text = re.sub(r"@media[^{]*\{(?:[^{}]*\{[^{}]*\})*[^{}]*\}", "", text, flags=re.S)
        for selector, body in parse_blocks(text):
            spec = matches_theme(selector, theme)
            if not spec:
                continue
            for match in re.finditer(r"(--[\w-]+)\s*:\s*([^;]+);", body):
                key, value = match.group(1), match.group(2).strip()
                if key not in specificity or spec >= specificity[key]:
                    values[key] = value
                    specificity[key] = spec
    return values


def parse_hex(value: str):
    value = value.strip()
    if not value.startswith("#"):
        return None
    digits = value[1:]
    if len(digits) == 3:
        digits = "".join(c * 2 for c in digits)
    if len(digits) == 4:
        digits = "".join(c * 2 for c in digits)
    if len(digits) == 6:
        digits += "ff"
    if len(digits) != 8:
        return None
    return tuple(int(digits[i : i + 2], 16) / 255 for i in (0, 2, 4, 6))


def parse_color(value: str):
    value = value.strip()
    if value in NAMED_RGB:
        return NAMED_RGB[value]
    if value.startswith("#"):
        return parse_hex(value)
    match = re.fullmatch(r"rgba?\(([^)]+)\)", value)
    if match:
        body = match.group(1).strip()
        if "/" in body:
            channels, alpha = body.split("/", 1)
            nums = [float(n) for n in re.findall(r"[\d.]+", channels)]
            alpha = alpha.strip()
            alpha = float(alpha[:-1]) / 100 if alpha.endswith("%") else float(alpha)
            return (nums[0] / 255, nums[1] / 255, nums[2] / 255, alpha)
        nums = [float(n) for n in re.findall(r"[\d.]+", body)]
        if len(nums) == 4:
            return (nums[0] / 255, nums[1] / 255, nums[2] / 255, nums[3])
        return (nums[0] / 255, nums[1] / 255, nums[2] / 255, 1.0)
    if value.startswith("color-mix(") and value.endswith(")"):
        parts = split_top(value[len("color-mix(") : -1])
        if len(parts) != 3:
            raise ValueError(f"unsupported color-mix: {value}")

        def argument(raw: str):
            raw = raw.strip()
            pct_match = re.search(r"\s(\d+(?:\.\d+)?)%$", raw)
            pct = 100.0
            if pct_match:
                pct = float(pct_match.group(1))
                raw = raw[: pct_match.start()].strip()
            return parse_color(raw), pct

        (c1, p1), (c2, p2) = argument(parts[1]), argument(parts[2])
        if p1 == 100.0 and p2 != 100.0:
            p1 = 100.0 - p2
        elif p2 == 100.0 and p1 != 100.0:
            p2 = 100.0 - p1
        r1, g1, b1, a1 = c1
        r2, g2, b2, a2 = c2
        w1, w2 = p1 / (p1 + p2), p2 / (p1 + p2)
        alpha = w1 * a1 + w2 * a2
        if alpha <= 0:
            return (0.0, 0.0, 0.0, 0.0)
        return (
            (w1 * r1 * a1 + w2 * r2 * a2) / alpha,
            (w1 * g1 * a1 + w2 * g2 * a2) / alpha,
            (w1 * b1 * a1 + w2 * b2 * a2) / alpha,
            alpha,
        )
    raise ValueError(f"unsupported color: {value}")


class Resolver:
    def __init__(self, raw: dict[str, str]):
        self.raw = raw
        self.cache: dict[str, tuple[float, float, float, float]] = {}

    def color(self, name: str, fallback: str | None = None):
        var = f"--{name}"
        if var in self.cache:
            return self.cache[var]
        if var in self.raw:
            result = self.eval(self.raw[var], (var,))
            self.cache[var] = result
            return result
        if fallback is not None:
            return self.eval(fallback, (var,))
        raise KeyError(name)

    def eval(self, expr: str, stack: tuple[str, ...]):
        resolved = self.sub_vars(expr, stack)
        return parse_color(resolved)

    def sub_vars(self, expr: str, stack: tuple[str, ...]) -> str:
        out, i, n = [], 0, len(expr)
        while i < n:
            if expr.startswith("var(", i):
                depth, j = 1, i + 4
                while j < n and depth:
                    if expr[j] == "(":
                        depth += 1
                    elif expr[j] == ")":
                        depth -= 1
                    j += 1
                inner = expr[i + 4 : j - 1]
                parts = split_top(inner)
                name = parts[0].strip()
                if name in stack:
                    raise ValueError(f"cyclic variable: {stack + (name,)}")
                if name.startswith("--") and name in self.raw:
                    color = self.color(name[2:])
                    out.append(to_css_hex(color))
                elif len(parts) > 1:
                    out.append(self.sub_vars(parts[1].strip(), stack))
                else:
                    raise ValueError(f"undefined variable {name} in {stack}")
                i = j
            else:
                out.append(expr[i])
                i += 1
        return "".join(out)


def to_css_hex(color) -> str:
    r, g, b, a = color
    return "#%02x%02x%02x%02x" % (
        round(r * 255), round(g * 255), round(b * 255), round(a * 255)
    )


def to_argb_hex(color) -> int:
    r, g, b, a = color
    return (round(r * 255) << 24) | (round(g * 255) << 16) | (round(b * 255) << 8) | round(a * 255)


def mix(c1, p1, c2, p2=100.0):
    return parse_color(f"color-mix(in srgb, {to_css_hex(c1)} {p1}%, {to_css_hex(c2)} {p2}%)")


def alpha(color, value):
    r, g, b, _ = color
    return (r, g, b, value)


PALETTE_FIELDS = [
    ("background", "background"),
    ("foreground", "foreground"),
    ("card", "card"),
    ("card_foreground", "card-foreground"),
    ("popover", "popover"),
    ("popover_foreground", "popover-foreground"),
    ("muted_foreground", "muted-foreground"),
    ("border", "border"),
    ("line_soft", "line-soft"),
    ("line_subtle", "line-subtle"),
    ("line_medium", "line-medium"),
    ("line_strong", "line-strong"),
    ("input", "input"),
    ("field_background", "field-background"),
    ("accent", "accent"),
    ("accent_foreground", "accent-foreground"),
    ("primary", "primary"),
    ("primary_foreground", "primary-foreground"),
    ("primary_hover", "primary-hover"),
    ("ring", "ring"),
    ("sidebar", "sidebar"),
    ("sidebar_foreground", "sidebar-foreground"),
    ("sidebar_muted_foreground", "sidebar-muted-foreground"),
    ("sidebar_border", "sidebar-border"),
    ("sidebar_row_hover", "sidebar-row-hover"),
    ("sidebar_row_active", "sidebar-row-active"),
    ("sidebar_row_selected", "sidebar-row-selected"),
    ("destructive", "destructive"),
    ("destructive_foreground", "destructive-foreground"),
    ("warning_foreground", "warning-foreground"),
    ("on_accent", "on-accent"),
    ("blue", "blue"),
    ("cyan", "cyan"),
    ("red", "red"),
    ("green", "green"),
    ("orange", "orange"),
    ("yellow", "yellow"),
    ("purple", "purple"),
    ("teal", "teal"),
    ("bright_cyan", "bright-cyan"),
    ("magenta2", "magenta2"),
    ("bg_dark", "bg-dark"),
    ("surface", "surface"),
    ("surface_soft", "surface-soft"),
    ("control", "control"),
    ("control_hover", "control-hover"),
    ("hover_bg", "hover-bg"),
    ("plot_curve", "plot-curve"),
    ("canvas_grid", "canvas-grid"),
    ("plot_red", "plot-red"),
    ("plot_orange", "plot-orange"),
    ("plot_yellow", "plot-yellow"),
    ("plot_green", "plot-green"),
    ("plot_teal", "plot-teal"),
    ("plot_cyan", "plot-cyan"),
    ("plot_blue", "plot-blue"),
    ("plot_purple", "plot-purple"),
    ("plot_teal2", "plot-teal2"),
    ("plot_magenta2", "plot-magenta2"),
]


def palette_for(theme: str):
    resolver = Resolver(collect_vars(theme))
    palette = {}
    for field, css_name in PALETTE_FIELDS:
        palette[field] = resolver.color(css_name)
    palette["canvas_grid_strong"] = resolver.color("canvas-grid-strong", to_css_hex(palette["canvas_grid"]))
    if "--canvas-grid-strong" not in resolver.raw:
        palette["canvas_grid_strong"] = palette["canvas_grid"]
    return resolver, palette


def gpui_colors(resolver: Resolver, palette: dict, dark: bool) -> dict[str, str]:
    c = lambda name: to_css_hex(palette[name])
    primary = palette["primary"]
    foreground = palette["foreground"]
    muted = palette["muted_foreground"]
    card = palette["card"]
    colors = {
        "accent.background": c("accent"),
        "accent.foreground": c("accent_foreground"),
        "accordion.background": c("bg_dark"),
        "background": c("background"),
        "border": c("border"),
        "group_box.background": c("card"),
        "group_box.foreground": c("card_foreground"),
        "caret": c("foreground"),
        "chart.1": c("plot_blue"),
        "chart.2": c("plot_red"),
        "chart.3": c("plot_green"),
        "chart.4": c("plot_orange"),
        "chart.5": c("plot_purple"),
        "chart.bullish": c("plot_green"),
        "chart.bearish": c("plot_red"),
        "chart.grid": c("canvas_grid"),
        "danger.background": c("destructive_foreground"),
        "danger.foreground": c("bg_dark"),
        "description_list.label.background": c("card"),
        "description_list.label.foreground": c("muted_foreground"),
        "drag.border": c("ring"),
        "drop_target.background": to_css_hex(alpha(primary, 0.2)),
        "foreground": c("foreground"),
        "info.background": c("plot_cyan"),
        "info.foreground": c("bg_dark"),
        "input.border": c("input"),
        "link": c("foreground"),
        "link.active": c("primary_foreground") if dark else c("foreground"),
        "link.hover": c("foreground"),
        "list.background": c("card"),
        "list.active.background": c("accent"),
        "list.active.border": c("primary"),
        "list.even.background": c("card"),
        "list.head.background": c("popover"),
        "list.highlight.foreground": c("plot_curve"),
        "list.hover.background": c("hover_bg"),
        "muted.background": c("accent"),
        "muted.foreground": c("muted_foreground"),
        "popover.background": c("popover"),
        "popover.foreground": c("popover_foreground"),
        "primary.background": c("primary"),
        "primary.active.background": c("primary_hover"),
        "primary.foreground": c("primary_foreground"),
        "primary.hover.background": c("primary_hover"),
        "progress.bar.background": c("primary"),
        "ring": c("ring"),
        "scrollbar.background": c("card")[:-2] + "00",
        "scrollbar.thumb.background": c("input"),
        "scrollbar.thumb.hover.background": c("control_hover"),
        "secondary.background": c("accent"),
        "secondary.active.background": c("accent"),
        "secondary.foreground": c("accent_foreground"),
        "secondary.hover.background": c("hover_bg"),
        "selection.background": to_css_hex(alpha(primary, 0.3)),
        "sidebar.background": c("sidebar"),
        "sidebar.accent.background": c("sidebar_row_active"),
        "sidebar.accent.foreground": c("sidebar_foreground"),
        "sidebar.border": c("sidebar_border"),
        "sidebar.foreground": c("sidebar_foreground"),
        "sidebar.primary.background": c("primary"),
        "sidebar.primary.foreground": c("primary_foreground"),
        "skeleton.background": c("accent"),
        "slider.background": to_css_hex(alpha(muted, 0.3)),
        "slider.thumb.background": c("blue"),
        "success.background": c("plot_green"),
        "success.foreground": c("bg_dark"),
        "switch.background": to_css_hex(mix(muted, 40.0, card)),
        "switch.thumb.background": to_css_hex(alpha(foreground, 0.8)),
        "tab.background": c("card"),
        "tab.active.background": c("accent"),
        "tab.active.foreground": c("accent_foreground"),
        "tab_bar.background": c("card"),
        "tab_bar.segmented.background": c("popover"),
        "tab.foreground": c("muted_foreground"),
        "table.background": c("card"),
        "table.head.foreground": c("muted_foreground"),
        "table.row.border": c("border"),
        "title_bar.background": c("card"),
        "title_bar.border": c("border"),
        "status_bar.background": c("card"),
        "status_bar.border": c("border"),
        "warning.background": c("warning_foreground"),
        "warning.foreground": c("bg_dark"),
        "overlay": to_css_hex(alpha(resolver.color("bg-darker-rgb", "#101014") if False else (0.067, 0.067, 0.106, 1.0), 0.8)),
        "window.border": c("border"),
        "base.red": c("red"),
        "base.red.light": c("plot_red"),
        "base.green": c("green"),
        "base.green.light": c("plot_green"),
        "base.blue": c("blue"),
        "base.blue.light": c("plot_blue"),
        "base.yellow": c("yellow"),
        "base.yellow.light": c("plot_yellow"),
        "base.magenta": c("magenta2"),
        "base.magenta.light": c("plot_purple"),
        "base.cyan": c("cyan"),
        "base.cyan.light": c("plot_cyan"),
        "list.hover.background": c("hover_bg"),
        "table.even.background": c("card"),
        "table.hover.background": c("hover_bg"),
        "table.active.background": c("accent"),
    }
    # Resolve --bg-darker-rgb or fall back to the dark background for overlay.
    raw = resolver.raw.get("--bg-darker-rgb")
    if raw:
        parts = raw.split()
        if len(parts) != 3:
            raise ValueError(
                f"--bg-darker-rgb for {theme.get('id')} must have 3 components, got {raw!r}"
            )
        nums = [round(float(v)) for v in parts]
        overlay = to_css_hex((nums[0] / 255, nums[1] / 255, nums[2] / 255, 0.8))
        colors["overlay"] = overlay
    return colors


def rust_string(value: str) -> str:
    return json.dumps(value)


def main():
    out_rust = [
        "// Copyright (c) 2026 Bukutsu",
        "// SPDX-License-Identifier: GPL-3.0-only",
        "",
        "// @generated by src-gpui/scripts/gen_themes.py from src/styles/*.css.",
        "// Edit the CSS or the generator, not this table.",
        "",
        "#[derive(Clone, Copy, Debug, PartialEq, Eq)]",
        "pub enum ThemeModeDef {",
        "    Dark,",
        "    Light,",
        "}",
        "",
        "#[allow(dead_code)]",
        "#[derive(Clone, Copy, Debug)]",
        "pub struct PaletteDef {",
    ]
    for field, _ in PALETTE_FIELDS:
        out_rust.append(f"    pub {field}: u32,")
    out_rust.extend([
        "    pub canvas_grid_strong: u32,",
        "    pub plot_colors: [u32; 10],",
        "}",
        "",
        "#[allow(dead_code)]",
        "#[derive(Clone, Copy, Debug)]",
        "pub struct ThemeDef {",
        "    pub id: &'static str,",
        "    pub gpui_name: &'static str,",
        "    pub mode: ThemeModeDef,",
        "    pub palette: PaletteDef,",
        "}",
        "",
        "pub const THEMES: [ThemeDef; 8] = [",
    ])
    theme_set = {
        "name": "Glacier EQ",
        "author": "Glacier EQ",
        "themes": [],
    }
    for theme_id, gpui_name, dark in THEMES:
        resolver, palette = palette_for(theme_id)
        out_rust.append("    ThemeDef {")
        out_rust.append(f"        id: {rust_string(theme_id)},")
        out_rust.append(f"        gpui_name: {rust_string(gpui_name)},")
        out_rust.append(f"        mode: ThemeModeDef::{'Dark' if dark else 'Light'},")
        out_rust.append("        palette: PaletteDef {")
        for field, _ in PALETTE_FIELDS:
            out_rust.append(f"            {field}: 0x{to_argb_hex(palette[field]):08x},")
        out_rust.append(f"            canvas_grid_strong: 0x{to_argb_hex(palette['canvas_grid_strong']):08x},")
        plot_names = ["plot_red", "plot_orange", "plot_yellow", "plot_green", "plot_teal", "plot_cyan", "plot_blue", "plot_purple", "plot_teal2", "plot_magenta2"]
        out_rust.append("            plot_colors: [")
        for name in plot_names:
            out_rust.append(f"                0x{to_argb_hex(palette[name]):08x},")
        out_rust.append("            ],")
        out_rust.append("        },")
        out_rust.append("    },")
        theme_set["themes"].append({
            "is_default": False,
            "name": gpui_name,
            "mode": "dark" if dark else "light",
            "colors": gpui_colors(resolver, palette, dark),
        })
    out_rust.extend([
        "];",
        "",
        "pub fn theme_def(id: &str) -> Option<&'static ThemeDef> {",
        "    THEMES.iter().find(|theme| theme.id == id)",
        "}",
        "",
    ])
    (ROOT / "src-gpui/src/themes.rs").write_text(chr(10).join(out_rust))
    (ROOT / "src-gpui/assets/glacier-themes.json").write_text(
        json.dumps(theme_set, indent=2) + chr(10)
    )


if __name__ == "__main__":
    main()
