import { listIndex, listMotion } from "../shared/input/selection.js";
import { cardStep } from "./measurements.js";
import type { Page } from "./navigation.js";
import type { ScrollHandle } from "gpui-base";

type Measured = Pick<ScrollHandle, "list_position" | "scroll_to_item" | "viewport_size">;

// For a prepend, pin the selected comment even when the visible opening
// post crosses the insertion point. Otherwise preserve the first visible
// row, including a partial row scrolled into view with the wheel.
export function rememberTop(page: Page, scroll: Measured, prepend = false) {
  const start = page.measuredFrom;
  if (start === undefined || page.loading || page.error) {
    return;
  }
  const visible = prepend && page.at >= start ? scroll.list_position(page.at - start) : null;
  const top = visible ?? scroll.list_position();
  const key = top && page.selection.idAt(start + top.index);
  if (key && top) {
    page.resume = { key, offset: top.offset };
  }
}

export function restoreTab(page: Page) {
  const previous = page.tabFrom && page.selection.indexOf(page.tabFrom);
  if (typeof previous === "number" && previous >= 0) {
    page.at = previous;
  }
  page.tabFrom = undefined;
}

// One Markdown document can be much taller than the viewport. Read to
// its edge with the same motions before stepping to the adjacent row.
export function scrollPost(page: Page, key: string, scroll: Measured) {
  const start = page.measuredFrom;
  if (start === undefined || page.onBack || !["up", "down", "page-up", "page-down"].includes(key)) {
    return false;
  }
  // Paging straight from the pinned tabs should not skip a description
  // longer than the entire pane. It may follow a stack preview link.
  const fromTabs = page.at < start && key === "page-down" && page.kind === "detail";
  const at = fromTabs ? page.selection.indexOf("body") : page.at;
  if (at < start) {
    return false;
  }
  const row = scroll.list_position(at - start);
  const height = scroll.viewport_size().height;
  if (!row || height <= 0 || row.height <= height) {
    return false;
  }
  const delta = key.startsWith("page-") ? Math.max(32, height - 32) : 64;
  const offset = key.endsWith("up")
    ? Math.max(0, row.offset - delta)
    : Math.min(row.height - height, row.offset + delta);
  if (Math.abs(offset - row.offset) < 1) {
    return false;
  }
  if (fromTabs) {
    page.at = at;
    page.tabFrom = undefined;
  }
  scroll.scroll_to_item(row.index, offset);
  return true;
}

type Viewport = () => { height: number; line: number };

function pageStep(page: Page, key: string, viewport: Viewport) {
  if (key !== "page-up" && key !== "page-down") {
    return 0;
  }
  const direction = key === "page-up" ? -1 : 1;
  const { height, line } = viewport();
  if (page.cardSizes) {
    return cardStep(page.cardSizes, page.at, height, direction);
  }
  // Pinned tabs take no space in the measured file list.
  const pinned = page.kind === "files" && direction > 0 ? Math.max(0, (page.measuredFrom ?? 0) - page.at) : 0;
  return pinned + direction * Math.max(1, Math.floor(height / line));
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
      if (page.at !== tabs) {
        page.tabFrom = page.selection.idAt(page.at);
      }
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
  page.tabFrom = undefined;
  page.at = listIndex(page.at + pageStep(page, key, viewport), key, count);
  return true;
}
