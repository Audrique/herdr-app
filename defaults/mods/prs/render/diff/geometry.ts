import type { PageOf } from "../../pages/navigation.js";
import { settings } from "herdr";

const fontSize = () => Math.max(12, settings().font_size - 1);
export const patchHeight = () => Math.ceil(fontSize() * 1.8);

export function patchMetrics(page: PageOf<"diff">, width = 300) {
  const size = fontSize();
  const gutterWidth = Math.max(25, Math.ceil(page.digits * (size - 1) * 0.7));
  const max = Math.max(0, Math.ceil(page.columns * size * 0.72) + 2 * gutterWidth + 55 - width);
  return { size, gutterWidth, max };
}
