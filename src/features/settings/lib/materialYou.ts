// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

function hexToRgb(hex: string): string {
  const clean = hex.replace("#", "");
  const num = Number.parseInt(
    clean.length === 3
      ? clean
          .split("")
          .map((c) => c + c)
          .join("")
      : clean,
    16,
  );
  if (Number.isNaN(num)) return "125 207 255";
  return `${(num >> 16) & 255} ${(num >> 8) & 255} ${num & 255}`;
}

function hexToTuple(hex: string): [number, number, number] {
  const [r, g, b] = hexToRgb(hex).split(" ").map(Number);
  return [r, g, b];
}

function toHex(r: number, g: number, b: number): string {
  const clamp = (v: number) =>
    Math.max(0, Math.min(255, Math.round(v)))
      .toString(16)
      .padStart(2, "0");
  return `#${clamp(r)}${clamp(g)}${clamp(b)}`;
}

/** Linear blend of two hex colors; `t` is the weight of `b`. */
export function mixHex(a: string, b: string, t: number): string {
  const [r1, g1, b1] = hexToTuple(a);
  const [r2, g2, b2] = hexToTuple(b);
  return toHex(r1 + (r2 - r1) * t, g1 + (g2 - g1) * t, b1 + (b2 - b1) * t);
}

export const THEME_VARS_CHANGED_EVENT = "theme-vars-changed";

function notifyThemeVarsChanged(): void {
  if (typeof window !== "undefined") {
    window.dispatchEvent(new CustomEvent(THEME_VARS_CHANGED_EVENT));
  }
}

const MATERIAL_YOU_VARS = [
  "--m3-primary",
  "--m3-secondary",
  "--m3-tertiary",
  "--cyan",
  "--cyan-rgb",
  "--azure",
  "--sky",
  "--blue",
  "--blue-rgb",
  "--purple",
  "--purple-rgb",
  "--teal",
  "--teal-rgb",
  "--bg",
  "--bg-dark",
  "--bg-dark-rgb",
  "--bg-darker-rgb",
  "--panel",
  "--panel-rgb",
  "--surface",
  "--surface-soft",
  "--input-bg",
  "--input-border",
  "--panel-border",
  "--list-hover-bg",
  "--scrollbar-color",
  "--text",
  "--text-rgb",
  "--muted",
  "--comment",
  "--steel",
  "--red",
  "--red-rgb",
  "--crimson",
  "--green",
  "--green-rgb",
  "--orange",
  "--orange-rgb",
  "--yellow",
  "--yellow-rgb",
  "--bright-cyan",
  "--magenta2",
  "--magenta2-rgb",
  "--navy",
  "--sea",
  "--teal2",
  "--teal2-rgb",
  "--terminal-black-rgb",
  "--sync-ok",
  "--sync-working",
  "--sync-unsaved",
  "--on-accent",
];

export function clearMaterialYouVars(): void {
  if (typeof document === "undefined") return;
  const root = document.documentElement;
  for (const name of MATERIAL_YOU_VARS) {
    root.style.removeProperty(name);
  }
  notifyThemeVarsChanged();
}
