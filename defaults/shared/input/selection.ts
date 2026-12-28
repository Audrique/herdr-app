export function sameOrder<T>(rows: ReadonlyArray<T>, previous: ReadonlyArray<T> | null | undefined) {
  return previous?.length === rows.length && rows.every((id, i) => previous[i] === id);
}

export function listMotion(key: string | undefined) {
  return key !== undefined && ["up", "down", "first", "last", "row-start", "row-end"].includes(key);
}

export function listIndex(at: number, key: string | undefined, count: number) {
  if (key === "first" || key === "row-start") {
    return 0;
  }
  if (key === "last" || key === "row-end") {
    return Math.max(0, count - 1);
  }
  const delta = key === "up" ? -1 : key === "down" ? 1 : 0;
  return Math.max(0, Math.min(count - 1, at + delta));
}

// A two-button footer is one row. Vertical entry lands on its primary (right)
// button. Only explicit Tab traversal cycles through the entire form.
export function neighbor(rows: Array<Array<string>>, field: string, key: string) {
  const y = rows.findIndex((row) => row.includes(field));
  if (y < 0) {
    return field;
  }
  const row = rows[y];
  if (key === "first") {
    return rows[0][0] ?? field;
  }
  if (key === "last") {
    return rows.at(-1)?.at(-1) ?? field;
  }
  if (key === "row-start") {
    return row[0];
  }
  if (key === "row-end") {
    return row.at(-1) ?? field;
  }
  if (key === "next" || key === "previous") {
    const fields = rows.flat();
    const step = key === "next" ? 1 : -1;
    return fields[(fields.indexOf(field) + step + fields.length) % fields.length];
  }
  if (key === "left" || key === "right") {
    return row[row.indexOf(field) + (key === "left" ? -1 : 1)] ?? field;
  }
  if (key === "up" || key === "down") {
    return rows[y + (key === "down" ? 1 : -1)]?.at(-1) ?? field;
  }
  return field;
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
