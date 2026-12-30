import type { PullRow } from "../../../../types/pulls.js";
import { listIndex, sameOrder } from "../../shared/input/selection.js";
import { selectedRows, toggleSkipped } from "../../shared/input/visual-lines.js";
import type { PageOf } from "../navigation.js";
import { rowId } from "../navigation.js";

// Pin the actual snapshots. A changed head can keep the same PR number.
export function rangeCards(page: PageOf<"list">, rows: Array<PullRow>) {
  const cards = rows.flatMap((row) => (row.pr?.state === "OPEN" ? [row.pr] : []));
  if (page.range && !sameOrder(cards, page.range.cards)) {
    page.range = undefined;
    page.note = "PR list changed. Select again.";
    page.warning = true;
    return;
  }
  return cards;
}

export function selectPulls(page: PageOf<"list">, rows: Array<PullRow>, key: string) {
  if (page.control || page.loading || page.error || !page.selection.count) {
    return;
  }
  const cards = rangeCards(page, rows);
  if (!cards?.length) {
    return;
  }
  const range = page.range;
  if (!range) {
    if (key === "merge-options") {
      const pr = page.selection.pick(rows, page.at)?.item.pr;
      return pr && pr.state === "OPEN" ? [pr] : undefined;
    }
    if (key !== "visual" || !page.selection.matches(rows)) {
      return;
    }
    const row = rows[page.at];
    // Starting on a group heading makes v G useful from the top of the list.
    const start = row?.heading ? rows.slice(page.at + 1).find((r) => r.pr?.state === "OPEN") : row;
    const ids = cards.map((pr) => "pr:" + pr.number);
    const anchor = start ? ids.indexOf(rowId(start)) : -1;
    if (anchor < 0) {
      return;
    }
    page.range = { kind: "pull", rows: ids, cards, anchor, cursor: anchor };
  } else if (["visual", "cancel", "back"].includes(key)) {
    page.range = undefined;
  } else if (key === "skip") {
    page.range = toggleSkipped(range);
  } else if (key === "merge-options" || key === "close-selection") {
    const selected = new Set(selectedRows(range));
    if (selected.size) {
      page.range = undefined;
      return cards.filter((_, i) => selected.has(range.rows[i]));
    }
  } else {
    range.cursor = listIndex(range.cursor, key, cards.length);
  }
  if (page.range) {
    page.at = page.selection.indexOf(page.range.rows[page.range.cursor]);
  }
}
