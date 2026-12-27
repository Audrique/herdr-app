// Catppuccin Macchiato Visual mode and selected rows.
export const VISUAL_ACCENT = "#c6a0f6";
export const VISUAL_SECONDARY = "#9079b2";
export const VISUAL_BACKGROUND = "#494d64";

// Pin identities when the list can change while a range is selected.
export type VisualKind = "session" | "agent" | "tab" | "pane" | "pull";
export interface VisualSelection<K extends VisualKind = VisualKind> {
  kind: K;
  rows: Array<string>;
  anchor: number;
  cursor: number;
  // Starting at a Space header limits motion to its visible sessions.
  project?: string;
  focused?: string;
  tab?: string;
  skipped?: Array<string>;
}

// Both endpoints are included. Keep the anchor as the cursor crosses it.
export function visualLines(anchor: number, cursor: number) {
  const from = Math.min(anchor, cursor);
  const to = Math.max(anchor, cursor);
  return { from, to, count: to - from + 1, includes: (index: number) => index >= from && index <= to };
}

export function selectedRows({ rows, anchor, cursor, skipped }: VisualSelection) {
  const { from, to } = visualLines(anchor, cursor);
  const selected = rows.slice(from, to + 1);
  if (!skipped?.length) {
    return selected;
  }
  const omit = new Set(skipped);
  return selected.filter((id) => !omit.has(id));
}

export function toggleSkipped<T extends VisualSelection>(selection: T) {
  const skipped = new Set(selection.skipped);
  const id = selection.rows[selection.cursor];
  if (!skipped.delete(id)) {
    skipped.add(id);
  }
  return { ...selection, skipped: [...skipped] };
}
