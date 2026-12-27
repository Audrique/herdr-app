import { listIndex, listMotion } from "../shared/input/selection.js";
import { cardStep } from "./measurements.js";
import type { Page } from "./navigation.js";

type Viewport = () => { height: number; line: number };

function pageStep(page: Page, key: string, viewport: Viewport) {
  if (key !== "page-up" && key !== "page-down") {
    return 0;
  }
  const direction = key === "page-up" ? -1 : 1;
  const { height, line } = viewport();
  return page.cardSizes
    ? cardStep(page.cardSizes, page.at, height, direction)
    : direction * Math.max(1, Math.floor(height / line));
}

// The header stays mounted while a child loads. Its selection must survive
// the response, even if the first selectable row moves before Enter.
export function moveCursor(page: Page, key: string, viewport: Viewport) {
  if (page.parent && (key === "first" || ((key === "up" || key === "page-up") && (page.loading || page.at <= 0)))) {
    page.onBack = true;
    return true;
  }
  if (page.loading) {
    return false;
  }
  if (page.onBack) {
    if (!["down", "right", "page-down", "last"].includes(key)) {
      return false;
    }
    page.onBack = false;
    page.at = 0;
    if (key === "down" || key === "right") {
      return true;
    }
  }
  if (key === "left" || key === "right") {
    const tabs = page.selection.indexOf("tabs");
    if (tabs >= 0) {
      page.at = tabs;
      page.tab = key === "left" ? 0 : 1;
      return true;
    }
    if (key === "left" && page.parent) {
      page.onBack = true;
      return true;
    }
    key = key === "right" ? "down" : "up";
  }
  const count = page.kind === "diff" ? page.rows.length : page.selection.count;
  if (!count || (!listMotion(key) && key !== "page-up" && key !== "page-down")) {
    return false;
  }
  page.at = listIndex(page.at + pageStep(page, key, viewport), key, count);
  return true;
}
