// Catppuccin Macchiato Visual mode and selected rows.
export const VISUAL_ACCENT = "#c6a0f6";
export const VISUAL_BACKGROUND = "#494d64";

// Pin identities when the list can change while a range is selected.
export interface VisualSelection {
  rows: string[];
  anchor: number;
  cursor: number;
}

// Both endpoints are included. Keep the anchor as the cursor crosses it.
export function visualLines(anchor: number, cursor: number) {
  const from = Math.min(anchor, cursor);
  const to = Math.max(anchor, cursor);
  return { from, to, count: to - from + 1, includes: (index: number) => index >= from && index <= to };
}

export function selectedRows({ rows, anchor, cursor }: VisualSelection) {
  const { from, to } = visualLines(anchor, cursor);
  return rows.slice(from, to + 1);
}
