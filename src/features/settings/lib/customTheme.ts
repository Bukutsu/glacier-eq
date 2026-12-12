import type { AppSettings, ThemeColors } from "@/types";
import { mixHex } from "./materialYou";

type CustomTheme = NonNullable<AppSettings["custom_theme"]>;

const DEFAULT_CUSTOM_THEME: Readonly<ThemeColors> = {
  accent: "#5370b5",
  background: "#20212b",
  foreground: "#c4c8da",
};

export const QUICK_THEME_PALETTES = {
  mauve: { background: "#211c26", accent: "#b9799d", foreground: "#eee2eb" },
  violet: { background: "#20192d", accent: "#a88bc9", foreground: "#eee7f6" },
  midnight: { background: "#172233", accent: "#c4a96b", foreground: "#e3eaf5" },
  plum: { background: "#241a29", accent: "#c3779a", foreground: "#f0e3ee" },
} as const satisfies Record<string, ThemeColors>;

export function normalizeThemeHex(value: unknown): string | undefined {
  if (typeof value !== "string") return;
  const hex = value.trim().replace(/^#/, "").toLowerCase();
  if (/^[0-9a-f]{6}$/.test(hex)) return `#${hex}`;
  if (/^[0-9a-f]{3}$/.test(hex)) return `#${hex.replace(/./g, "$&$&")}`;
}

export function customThemeColors(saved?: ThemeColors): ThemeColors {
  return {
    accent: normalizeThemeHex(saved?.accent) ?? DEFAULT_CUSTOM_THEME.accent,
    background: normalizeThemeHex(saved?.background) ?? DEFAULT_CUSTOM_THEME.background,
    foreground: normalizeThemeHex(saved?.foreground) ?? DEFAULT_CUSTOM_THEME.foreground,
  };
}

export function captureCustomTheme(): CustomTheme {
  const style = getComputedStyle(document.documentElement);
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = 1;
  const context = canvas.getContext("2d", { willReadFrequently: true });
  function read(name: string, fallback: string): string {
    const value = style.getPropertyValue(name).trim();
    const hex = normalizeThemeHex(value);
    if (hex) return hex;
    if (!context || !CSS.supports("color", value)) return fallback;
    context.clearRect(0, 0, 1, 1);
    context.fillStyle = value;
    context.fillRect(0, 0, 1, 1);
    const [r, g, b, a] = context.getImageData(0, 0, 1, 1).data;
    return a === 255
      ? `#${[r, g, b].map((channel) => channel.toString(16).padStart(2, "0")).join("")}`
      : fallback;
  }
  const base = {
    accent: read("--primary", DEFAULT_CUSTOM_THEME.accent),
    background: read("--background", DEFAULT_CUSTOM_THEME.background),
    foreground: read("--foreground", DEFAULT_CUSTOM_THEME.foreground),
    panel: read("--card", "#1e1f27"),
    field: read("--field-background", "#21222b"),
    muted: read("--muted-foreground", "#989cad"),
    surface: read("--control-hover", "#363844"),
    soft: read("--control", "#2c2e3b"),
  };
  const { accent, background, foreground } = base;
  return { accent, background, foreground, base };
}

export function recentThemeColors(colors: unknown): string[] {
  if (!Array.isArray(colors)) return [];
  return [...new Set(colors.map(normalizeThemeHex).filter((hex) => hex !== undefined))].slice(0, 6);
}

function channels(hex: string): number[] {
  return [1, 3, 5].map((offset) => Number.parseInt(hex.slice(offset, offset + 2), 16));
}

function cssRgb(hex: string): string {
  return channels(hex).join(" ");
}

function luminance(hex: string): number {
  const [r, g, b] = channels(hex).map((part) => {
    const value = part / 255;
    return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
  });
  return r * 0.2126 + g * 0.7152 + b * 0.0722;
}

function contrast(a: string, b: string): number {
  return contrastRatio(luminance(a), luminance(b));
}

function contrastRatio(first: number, second: number): number {
  return (Math.max(first, second) + 0.05) / (Math.min(first, second) + 0.05);
}

function readableText(background: string): string {
  return contrast(background, "#ffffff") >= contrast(background, "#000000")
    ? "#ffffff"
    : "#000000";
}

function readableShade(color: string, surfaces: string[], ratio = 4.5): string {
  const luminances = surfaces.map(luminance);
  const minimumContrast = (hex: string) => {
    const value = luminance(hex);
    return Math.min(...luminances.map((surface) => contrastRatio(value, surface)));
  };
  if (minimumContrast(color) >= ratio) return color;
  const white = minimumContrast("#ffffff");
  const black = minimumContrast("#000000");
  const target = white >= black ? "#ffffff" : "#000000";
  if (Math.max(white, black) < ratio) return target;
  let low = 0;
  let high = 1;
  for (let step = 0; step < 10; step++) {
    const middle = (low + high) / 2;
    if (minimumContrast(mixHex(color, target, middle)) >= ratio) high = middle;
    else low = middle;
  }
  return mixHex(color, target, high);
}

export function customThemeStyle(saved?: CustomTheme) {
  const colors = customThemeColors(saved);
  const { background, accent } = colors;
  const neutral = readableText(background);
  const base = background === saved?.base?.background ? saved.base : undefined;
  const tint = (weight: number) => {
    const tinted = mixHex(background, neutral, weight);
    // Keep nearby surfaces on the readable side of the contrast threshold.
    return contrast(neutral, tinted) >= 4.5
      ? tinted
      : mixHex(background, readableText(neutral), weight);
  };
  const panel = normalizeThemeHex(base?.panel) ?? tint(0.04);
  const field = normalizeThemeHex(base?.field) ?? tint(0.075);
  const surface = normalizeThemeHex(base?.surface) ?? tint(0.16);
  const soft = normalizeThemeHex(base?.soft) ?? tint(0.10);
  const surfaces = [background, panel, field, soft, surface];
  const foreground = readableShade(colors.foreground, surfaces);
  const muted = readableShade(
    (foreground === base?.foreground && normalizeThemeHex(base.muted)) ||
      mixHex(foreground, background, 0.19),
    [background, panel, field, soft],
  );
  const primary = readableShade(accent, [background, panel], 3);
  return {
    colorScheme: neutral === "#ffffff" ? "dark" : "light",
    textAdjusted: foreground !== colors.foreground,
    variables: {
      "--custom-background": background,
      "--custom-panel": panel,
      "--custom-panel-rgb": cssRgb(panel),
      "--custom-field": field,
      "--custom-field-rgb": cssRgb(field),
      "--custom-surface": surface,
      "--custom-soft": soft,
      "--custom-muted": muted,
      "--custom-input-border": readableShade(mixHex(field, foreground, 0.38), [background, panel, field], 3),
      "--custom-foreground": foreground,
      "--custom-foreground-rgb": cssRgb(foreground),
      "--custom-accent": primary,
      "--custom-accent-rgb": cssRgb(primary),
      "--custom-on-accent": readableText(primary),
      "--custom-ring": readableShade(accent, [background, panel, field], 3),
    },
  };
}
