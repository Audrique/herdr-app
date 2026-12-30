// A view supplies enabled targets in display order, including unmounted rows.
// Coordinates are logical columns or measured bounds in one coordinate system.
// IDs identify the control, never a transient index in the rendered array.
export interface FocusTarget {
  id: string;
  region: string;
  row: number;
  start: number;
  end?: number;
  role: "content" | "control";
}

export const rowMotion = (key?: string) =>
  key === "left" || key === "right" || key === "row-start" || key === "row-end";

export function focusRows(rows: ReadonlyArray<ReadonlyArray<string>>, region = "form"): Array<FocusTarget> {
  return rows.flatMap((ids, row) => ids.map((id, start) => ({ id, row, start, region, role: "control" as const })));
}

function distance(target: FocusTarget, column: number) {
  return Math.max(target.start - column, column - (target.end ?? target.start), 0);
}

// A vertical step crosses one eligible row, retaining the preferred column
// through singletons. Equal distances keep the author's display order.
export function resolveFocus<T extends FocusTarget>(
  targets: ReadonlyArray<T>,
  id: string | undefined,
  key: string,
  preferred?: number,
) {
  const here = targets.find((target) => target.id === id);
  if (!here) {
    return;
  }
  const region = targets.filter((target) => target.region === here.region);
  if (key === "first" || key === "last") {
    const content = region.filter((target) => target.role === "content");
    const target = (content.length ? content : region).at(key === "first" ? 0 : -1);
    return target && { target, column: target.start };
  }
  if (rowMotion(key)) {
    const row = region.filter((target) => target.row === here.row);
    const at = row.indexOf(here);
    const target = lineTarget(row, at, key, true);
    return target && { target, column: row.length === 1 ? (preferred ?? target.start) : target.start };
  }
  if (key !== "up" && key !== "down") {
    return;
  }
  const column = preferred ?? (here.start + (here.end ?? here.start)) / 2;
  const row =
    key === "up"
      ? region.findLast((target) => target.row < here.row)?.row
      : region.find((target) => target.row > here.row)?.row;
  let best: T | undefined;
  for (const target of region) {
    if (target.row === row && (!best || distance(target, column) < distance(best, column))) {
      best = target;
    }
  }
  return best && { target: best, column };
}

// Only explicit region traversal cycles. A surviving cursor takes precedence
// over a region's entry point. Empty regions do not participate.
export function stepRegion<T extends FocusTarget>(
  targets: ReadonlyArray<T>,
  region: string,
  step: -1 | 1,
  saved: ReadonlyMap<string, string>,
) {
  const regions = [...new Set(targets.map((target) => target.region))];
  const index = regions.indexOf(region);
  const next = index < 0 ? regions[0] : regions[(index + step + regions.length) % regions.length];
  const items = targets.filter((target) => target.region === next);
  return items.find((target) => target.id === saved.get(next)) ?? items[0];
}

// A single strip or column has an implicit position for every item. Use
// this projection for lists whose callers already track stable item IDs.
// Returning no neighbor lets the layout decide whether to cross a boundary.
export function lineTarget<T>(items: ReadonlyArray<T>, at: number, key: string, horizontal = false) {
  if (key === "first" || (horizontal && key === "row-start")) {
    return items[0];
  }
  if (key === "last" || (horizontal && key === "row-end")) {
    return items.at(-1);
  }
  if (key === (horizontal ? "left" : "up")) {
    return at < 0 ? items.at(-1) : items[at - 1];
  }
  if (key === (horizontal ? "right" : "down")) {
    return items[at + 1];
  }
}
