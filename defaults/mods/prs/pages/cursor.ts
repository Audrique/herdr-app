import { listIndex, listMotion } from "../shared/input/selection.js";
import { cardStep } from "./measurements.js";
import { commentButtons, mergeParent, previousPage, reviewable } from "./navigation.js";
import type { Page, PageControl, PageTarget } from "./navigation.js";
import { resolveFocus, stepRegion } from "../shared/input/focus.js";
import type { PullRow } from "../../../types/pulls.js";
import type { ScrollHandle } from "gpui-base";

type Measured = Pick<ScrollHandle, "list_position" | "scroll_to_item" | "viewport_size">;

// Virtual lists expose their pixel offset and the card heights, rather
// than a measured row position. Remember the top ID, never a row index.
export function listPosition(page: Page | null, cards: Pick<ScrollHandle, "offset">) {
  let list = page;
  while (list?.parent && list.kind !== "list") {
    list = list.parent;
  }
  if (list?.kind !== "list" || list.loading || list.error) {
    return;
  }
  const selected = list.selection.idAt(list.at);
  if (list.resume || list !== page) {
    return { selected, top: list.resume?.key };
  }
  if (list.cardSizes) {
    let remaining = cards.offset().y;
    for (const [i, height] of list.cardSizes.entries()) {
      if (remaining < height) {
        return { selected, top: list.selection.idAt(i) };
      }
      remaining -= height;
    }
  }
  return { selected };
}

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

// One Markdown document can be much taller than the viewport. Read to
// its edge with the same motions before stepping to the adjacent row.
export function scrollPost(page: Page, key: string, scroll: Measured) {
  const start = page.measuredFrom;
  if (start === undefined || page.control || !["up", "down", "page-up", "page-down"].includes(key)) {
    return false;
  }
  const at = page.at;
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
  return direction * Math.max(1, Math.floor(height / line));
}

export function canRefresh(page: Page) {
  return (
    !page.loading && !page.posting && !page.error && (page.kind === "list" || (page.kind === "detail" && !!page.pr))
  );
}

export function stackAction(page: Page) {
  const last = page.selection.idAt((page.selection.count ?? 0) - 1);
  return page.kind === "stack" && (last === "create-stack" || last === "extend-stack") ? last : undefined;
}

export function selectedStack(page: Page) {
  if (page.kind === "list" && !page.loading && !page.range) {
    return page.selection.stacks.get(page.at);
  }
}

function control(id: PageControl, region: string, start: number, row = 0): PageTarget {
  return { id, region, row, start, role: "control", control: id };
}

// The body keeps its own cursor when inspecting pinned controls. A patch
// has immutable rows for one file and revision, so only its current anchor
// participates in region traversal, even for a very large diff.
export function pageTargets(page: Page) {
  const { selection } = page;
  const targets: Array<PageTarget> = [];
  if (mergeParent(page)) {
    if (!page.posting) {
      targets.push(control("close", "body", 0, -1));
    }
  } else {
    if (previousPage(page)) {
      targets.push(control("back", "toolbar", 0));
    }
    if (stackAction(page)) {
      targets.push(control("stack-action", "toolbar", 1));
    }
    if (selectedStack(page)) {
      targets.push(control("view-stack", "toolbar", 1));
    }
    if (reviewable(page)) {
      targets.push(control("review", "toolbar", 2));
    }
    if (canRefresh(page)) {
      targets.push(control("refresh", "toolbar", 3));
    }
    targets.push(control("close", "toolbar", 4));
  }
  if (page.loading || page.posting) {
    return targets;
  }
  if (selection.idAt(1) === "tabs") {
    if (selection.summary) {
      targets.push({ ...control("summary", "tabs", 0), end: 1 });
    }
    targets.push(control("conversation", "tabs", 0, 1), control("files", "tabs", 1, 1));
  }
  if (page.kind === "diff") {
    targets.push({ id: "patch", region: "body", row: page.at, start: 0, role: "content" });
  } else if (selection.count) {
    for (const target of selection.targets) {
      targets.push(commentButtons(page) ? { ...target, row: 0, start: target.row } : target);
    }
  }
  return targets;
}

// Reconcile the body even while a pinned control is selected. If an
// identity vanishes, require a new motion before another Enter can act.
export function reconcileCursor(page: Page, rows: Array<PullRow>) {
  if (page.loading || page.posting || page.kind === "diff" || (!rows.length && page.refreshing)) {
    return;
  }
  const { selection, control } = page;
  const summary = selection.idAt(0);
  const previous = selectedStack(page);
  page.at = selection.reconcile(rows, page.at);
  const next = selectedStack(page);
  if (
    control &&
    ((control === "summary" && selection.idAt(0) !== summary) ||
      (control === "view-stack" &&
        (previous?.member !== next?.member || previous?.stack.number !== next?.stack.number)) ||
      !pageTargets(page).some((target) => target.control === control))
  ) {
    page.control = undefined;
    page.at = -1;
    return;
  }
  if (!control && !selection.targets.length) {
    if (mergeParent(page)) {
      page.control = "close";
    } else if (selection.idAt(1) === "tabs") {
      page.control = page.kind === "files" ? "files" : "conversation";
    }
  }
}

function select(page: Page, target: PageTarget, column?: number) {
  const at = !target.control && page.kind !== "diff" ? page.selection.indexOf(target.id) : page.at;
  const moved = page.at !== at || page.control !== target.control;
  page.control = target.control;
  page.at = at;
  page.column = column;
  return moved;
}

export function moveCursor(page: Page, key: string, viewport: Viewport) {
  const traversal = key === "next-region" || key === "previous-region";
  const paging = key === "page-up" || key === "page-down";
  if (page.kind === "diff" && !page.control && !traversal) {
    const at = listIndex(page.at + pageStep(page, key, viewport), key, page.rows.length);
    if (at === page.at) {
      return false;
    }
    page.at = at;
    return true;
  }
  const targets = pageTargets(page);
  const id = page.control ?? (page.kind === "diff" ? "patch" : page.selection.idAt(page.at));
  const here = targets.find((target) => target.id === id);
  if (traversal) {
    const saved = (page.regions ??= new Map([["tabs", page.kind === "files" ? "files" : "conversation"]]));
    if (here) {
      saved.set(here.region, here.id);
    }
    // Tab reaches tabs first, then the toolbar. Shift+Tab goes straight
    // from content to Back or Refresh. Restore the exact body selection.
    const next = stepRegion(targets, here?.region ?? "body", key === "next-region" ? -1 : 1, saved);
    return next && select(page, next);
  }
  if (!here && (page.loading || (!listMotion(key) && !paging))) {
    return false;
  }
  if (!here) {
    const eligible = targets.filter((target) => target.region === "body");
    const start = eligible[0];
    const next = start && resolveFocus(eligible, start.id, key === "last" || key === "up" ? "last" : "first");
    return next && select(page, next.target);
  }
  if (paging) {
    if (here.region !== "body" || commentButtons(page)) {
      return false;
    }
    const goal = here.row + pageStep(page, key, viewport);
    const rows = targets.filter((target) => target.region === here.region);
    const next =
      key === "page-down"
        ? (rows.find((target) => target.row >= goal) ?? rows.at(-1))
        : (rows.findLast((target) => target.row <= goal) ?? rows[0]);
    return next && select(page, next);
  }
  const next = resolveFocus(targets, here.id, key, page.column);
  return next && select(page, next.target, next.column);
}
