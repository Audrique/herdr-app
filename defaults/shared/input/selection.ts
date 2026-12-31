import { focusRows, resolveFocus } from "./focus.js";

export function sameOrder<T>(rows: ReadonlyArray<T>, previous: ReadonlyArray<T> | null | undefined) {
  return previous?.length === rows.length && rows.every((id, i) => previous[i] === id);
}

export function listMotion(key: string | undefined) {
  return key !== undefined && ["up", "down", "first", "last"].includes(key);
}

export function listIndex(at: number, key: string | undefined, count: number) {
  if (key === "first") {
    return 0;
  }
  if (key === "last") {
    return Math.max(0, count - 1);
  }
  if (key === "row-start" || key === "row-end") {
    return at;
  }
  const delta = key === "up" ? -1 : key === "down" ? 1 : 0;
  return Math.max(0, Math.min(count - 1, at + delta));
}

// A form without an explicit column enters its footer on the primary
// (rightmost) button. Only Tab cycles through the whole form.
export class FormFocus {
  private column?: number;

  move(rows: Array<Array<string>>, field: string, key: string) {
    const targets = focusRows(rows);
    if (key === "next" || key === "previous") {
      const at = targets.findIndex((target) => target.id === field);
      this.column = undefined;
      return at < 0 ? field : targets[(at + (key === "next" ? 1 : -1) + targets.length) % targets.length].id;
    }
    const here = targets.find((target) => target.id === field);
    const primary = here && rows[here.row].length === 1 ? Number.MAX_SAFE_INTEGER : undefined;
    const next = resolveFocus(targets, field, key, this.column ?? primary);
    if (next && next.target.id !== field) {
      this.column = next.column;
      return next.target.id;
    }
    return field;
  }
}

export function neighbor(rows: Array<Array<string>>, field: string, key: string) {
  return new FormFocus().move(rows, field, key);
}

export class ListSelection<T> {
  private ids?: Array<string>;
  private readonly identify: (item: T) => string;
  private readonly missing: "clear" | "nearest";

  constructor(identify: (item: T) => string, missing: "clear" | "nearest" = "clear") {
    this.identify = identify;
    this.missing = missing;
  }

  get count() {
    return this.ids?.length;
  }

  idAt(index: number) {
    return this.ids?.[index];
  }

  indexOf(id: string) {
    return this.ids?.indexOf(id) ?? -1;
  }

  matches(items: Array<T>) {
    return sameOrder(items.map(this.identify), this.ids);
  }

  // Follow the rendered item across reorderings. Most lists require explicit
  // movement if it disappears. Tab overflow keeps the nearest surviving row.
  reconcile(items: Array<T>, at: number) {
    const previous = this.ids?.[at];
    this.ids = items.map(this.identify);
    if (previous !== undefined) {
      const current = this.indexOf(previous);
      if (current >= 0 || this.missing === "clear") {
        return current;
      }
    }
    return Math.min(at, Math.max(0, items.length - 1));
  }

  resetList() {
    this.ids = undefined;
  }

  // A click can outlive a repaint. Its ID must belong to both the last
  // painted list and the live data, even when it moved between them.
  pick(items: Array<T>, target: string | number) {
    if (!this.ids) {
      return;
    }
    const at = typeof target === "string" ? this.indexOf(target) : target;
    const item = this.chosen(items, at);
    return item === undefined ? undefined : { at, item };
  }

  chosen(items: Array<T>, at: number) {
    if (!this.ids) {
      return items[at];
    }
    const id = this.ids[at];
    return id === undefined ? undefined : items.find((item) => this.identify(item) === id);
  }
}
