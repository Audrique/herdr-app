import type { PullRow } from "../../../types/pulls.js";
import type { VirtualListScrollHandle } from "gpui-base";

// Keep short lists at their natural height. On longer lists the script
// must only build the cards on screen, even for a single cursor move.
export function cardSizes(rows: Array<PullRow>) {
  if (rows.length < 16) {
    return;
  }
  return rows.map((item) => {
    if (item.banner) {
      return 36;
    }
    if (item.mapHeader) {
      return 128;
    }
    if (item.id === "session" || item.id === "repository") {
      return 32;
    }
    if (item.number) {
      // One title line, metadata, vertical padding and divider.
      return 40;
    }
    if (item.heading || item.trunk) {
      return 38;
    }
    if (item.pr) {
      return item.mapLabel ? 102 : item.position ? 78 : 84;
    }
    if (item.text) {
      return 64;
    }
    return item.subtitle ? 62 : 38;
  });
}

// Count all rendered cards, including any skipped labels, for page motion.
export function cardStep(sizes: Array<number>, at: number, height: number, direction: -1 | 1) {
  let distance = 0;
  let index = at;
  while (distance < height) {
    const size = sizes[direction === 1 ? index : index - 1];
    if (size === undefined) {
      break;
    }
    distance += size;
    index += direction;
  }
  return index - at || direction;
}

export const FILE_HEIGHT = 24;

// A virtual "top" request only reveals a hidden card. If an insertion
// pushed our anchor down into the viewport, center a later row instead.
export function restoreCard(
  cards: Pick<VirtualListScrollHandle, "offset" | "viewport_size" | "scroll_to_item">,
  sizes: Array<number>,
  index: number,
) {
  const y = sizes.slice(0, index).reduce((sum, h) => sum + h, 0);
  const current = cards.offset().y;
  if (current >= y) {
    if (current >= y + sizes[index]) {
      cards.scroll_to_item(index);
    }
    return;
  }
  let distance = cards.viewport_size().height / 2;
  for (let i = index; i < sizes.length; i++) {
    if (sizes[i] / 2 >= distance || i === sizes.length - 1) {
      return cards.scroll_to_item(i, "center");
    }
    distance -= sizes[i];
  }
}
