import { normalizeThemeHex } from "./customTheme";

export type ColorFormat = "HEX" | "RGB" | "HSL";
export type HsvColor = { hue: number; saturation: number; brightness: number };

function fromRgb([r, g, b]: number[], previousHue = 0): HsvColor {
  const high = Math.max(r, g, b);
  const low = Math.min(r, g, b);
  const difference = high - low;
  let hue = previousHue;
  if (difference) {
    const sector = high === r ? (g - b) / difference
      : high === g ? (b - r) / difference + 2
      : (r - g) / difference + 4;
    hue = (sector * 60 + 360) % 360;
  }
  return { hue, saturation: high ? difference / high : 0, brightness: high };
}

function toRgb({ hue, saturation, brightness }: HsvColor): number[] {
  const chroma = brightness * saturation;
  const sector = (hue % 360) / 60;
  const second = chroma * (1 - Math.abs((sector % 2) - 1));
  const colors = [
    [chroma, second, 0], [second, chroma, 0], [0, chroma, second],
    [0, second, chroma], [second, 0, chroma], [chroma, 0, second],
  ];
  return colors[Math.floor(sector)].map((value) => value + brightness - chroma);
}

export function hexToHsv(hex: string, previousHue = 0): HsvColor {
  const rgb = [1, 3, 5].map((offset) => Number.parseInt(hex.slice(offset, offset + 2), 16) / 255);
  return fromRgb(rgb, previousHue);
}

export function hsvToHex(color: HsvColor): string {
  return `#${toRgb(color).map((value) => Math.round(value * 255).toString(16).padStart(2, "0")).join("")}`;
}

export function formatPickerColor(color: HsvColor, format: ColorFormat): string {
  if (format === "HEX") return hsvToHex(color).toUpperCase();
  if (format === "RGB") return toRgb(color).map((value) => Math.round(value * 255)).join(", ");
  const lightness = color.brightness * (1 - color.saturation / 2);
  const saturation = lightness === 0 || lightness === 1
    ? 0
    : (color.brightness - lightness) / Math.min(lightness, 1 - lightness);
  const percent = (value: number) => `${Number((value * 100).toFixed(2))}%`;
  return `${Number(color.hue.toFixed(2))}°, ${percent(saturation)}, ${percent(lightness)}`;
}

export function parsePickerColor(raw: string, format: ColorFormat, previousHue: number): HsvColor | undefined {
  if (format === "HEX") {
    const hex = normalizeThemeHex(raw);
    return hex ? hexToHsv(hex, previousHue) : undefined;
  }
  const value = raw.trim().replace(/^(?:rgb|hsl)\(\s*(.*?)\s*\)$/i, "$1");
  const parts = value.includes(",") ? value.split(",").map((part) => part.trim()) : value.split(/\s+/);
  if (parts.length !== 3) return;
  const numbers = parts.map((part, index) => {
    const allowedSuffix = index === 0 ? /°$/ : /%$/;
    const component = format === "HSL" ? part.replace(allowedSuffix, "") : part;
    return /^(?:\d+(?:\.\d+)?|\.\d+)$/.test(component) ? Number(component) : NaN;
  });
  if (numbers.some((number) => !Number.isFinite(number))) return;
  if (format === "RGB") {
    return numbers.every((number) => number <= 255)
      ? fromRgb(numbers.map((number) => number / 255), previousHue)
      : undefined;
  }
  const [hue, saturation, lightness] = numbers;
  if (hue > 360 || saturation > 100 || lightness > 100) return;
  const light = lightness / 100;
  const brightness = light + saturation / 100 * Math.min(light, 1 - light);
  return { hue, brightness, saturation: brightness ? 2 * (brightness - light) / brightness : 0 };
}
