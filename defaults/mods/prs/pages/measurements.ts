import type { PullRow } from "../../../types/pulls.js";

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

// Include the pinned refresh button just after the last card. Stepping
// up from it must still land a page above the bottom of the list.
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
