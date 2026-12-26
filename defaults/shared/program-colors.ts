import type { Color } from "gpui-kit";

function rgbHex(value: string | null | undefined): value is Color {
  return typeof value === "string" && /^#[\da-f]{6}$/i.test(value);
}

function linear(channel: number) {
  const value = channel / 255;
  return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
}

function blend(rgb: Array<number>, ink: number, weight: number): Color {
  const hex = rgb
    .map((channel) =>
      Math.round(channel + (ink - channel) * weight)
        .toString(16)
        .padStart(2, "0"),
    )
    .join("");
  return `#${hex}`;
}

// Text and controls on the same program background must use the same contrast.
export function programColors(background: string | null | undefined) {
  if (!rgbHex(background)) {
    return null;
  }
  const rgb = [1, 3, 5].map((i) => Number.parseInt(background.slice(i, i + 2), 16));
  const [r, g, b] = rgb.map(linear);
  const light = 0.2126 * r + 0.7152 * g + 0.0722 * b;
  const ink = (light + 0.05) / 0.05 >= 1.05 / (light + 0.05) ? 0 : 255;
  return { background, foreground: blend(rgb, ink, 1), dim: blend(rgb, ink, 0.78), hover: blend(rgb, ink, 0.12) };
}
