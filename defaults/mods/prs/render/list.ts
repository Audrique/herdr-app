import type { Theme } from "../../../frontend.js";
import type { PullRow } from "../../../types/pulls.js";
import { paintRow } from "../pages/cards.js";
import { cardSizes } from "../pages/measurements.js";
import type { Page } from "../pages/navigation.js";
import { rowId } from "../pages/navigation.js";
import { fieldOutline } from "../shared/input/field-outline.js";
import { VISUAL_ACCENT, VISUAL_BACKGROUND, VISUAL_SECONDARY, selectedRows } from "../shared/input/visual-lines.js";
import type { PanelControls } from "./controls.js";
import { Scrollbar, h_flex, v_flex, v_virtual_list } from "gpui-base";
import { div, list as measuredList } from "gpui-kit";

function renderMeasuredList(
  panel: PanelControls,
  page: Page,
  rows: Array<PullRow>,
  t: Theme,
  active: number,
  pinned: number,
) {
  const { cardSizes: sizes } = page;
  const range = page.kind === "list" && page.range;
  const marked = range && new Set(selectedRows(range));
  const mark = fieldOutline("prs", true, range ? VISUAL_ACCENT : undefined);
  const paint = (index: number) => {
    const item = rows[index];
    const selected = index === active;
    const included = !!marked && marked.has(rowId(item));
    const line = v_flex()
      .rounded(7)
      .px(10)
      .py(7)
      .gap(4)
      .when(selected && !range, (el) => el.bg(t.selected))
      .when(included, (el) => el.bg(VISUAL_BACKGROUND))
      .when(!!item.action && !range, (el) => el.cursor_pointer().hover((s) => s.bg(t.hover)));
    if (sizes) {
      line.h(sizes[index] - 3).justify_center();
    }
    const card = mark(paintRow(line, item, t, !!sizes), selected, 6, included ? VISUAL_SECONDARY : undefined);
    return sizes ? card : div().pb(3).child(card);
  };
  const id = sizes ? "pr-cards" : "pr-activity";
  const count = rows.length - pinned;
  const key = (i: number) => rowId(rows[pinned + i]);
  const list = sizes
    ? v_virtual_list(id, count, sizes.slice(pinned), key, (range) =>
        Array.from({ length: range.end - range.start }, (_, i) => paint(pinned + range.start + i)),
      ).track_scroll(panel.cards)
    : measuredList(id, count, key, (i) => paint(pinned + i)).track_scroll(panel.scroll);
  list.size_full().on_item_click((id, cx) => {
    const index = rows.findIndex((item) => rowId(item) === id);
    if (rows[index]?.action) {
      panel.pick(page, index, cx, id);
    }
  });
  return div().relative().flex_1().min_h(0).m(7).child(list).child(Scrollbar.vertical(id).absolute().inset_0());
}

function renderListRow(
  panel: PanelControls,
  page: Page,
  item: PullRow,
  index: number,
  t: Theme,
  selected: boolean,
  pinned = false,
) {
  if (item.tabs && page.pr) {
    const active = page.kind === "files" ? 1 : 0;
    return h_flex()
      .flex_none()
      .gap(4)
      .border_b(1)
      .border_color(t.border)
      .children(
        ["Overview", `Changes  ${page.pr.changedFiles}`].map((name, tab) =>
          panel.nav.mark(
            div()
              .id(`pr-tab-${tab}`)
              .flex_1()
              .min_w(0)
              .py(8)
              .text_center()
              .truncate()
              .cursor_pointer()
              .font_medium()
              .text_color(tab === active ? t.accent : t.muted)
              .when(tab === active, (el) => el.bg(`${t.accent}0d`).font_semibold())
              .border_b(2)
              .border_color(tab === active ? t.accent : t.border)
              .hover((el) => el.bg(t.hover))
              .on_click((_e, cx) => {
                if (!panel.current(page)) {
                  return;
                }
                panel.nav.select();
                page.onBack = false;
                page.at = index;
                page.tab = tab;
                panel.switchTab(page, tab, cx);
                cx.notify();
              })
              .child(name),
            selected && (page.tab ?? 1 - active) === tab,
            5,
          ),
        ),
      );
  }
  // Short lists use natural-height rows, not the virtual card renderer.
  const range = page.kind === "list" && page.range;
  const included = !!range && selectedRows(range).includes(rowId(item));
  const line = paintRow(
    v_flex()
      .id(`pr-${item.id ?? index}`)
      .flex_none()
      .rounded(7)
      .px(10)
      .py(7)
      .gap(4)
      .when(selected && !range, (el) => el.bg(t.selected))
      .when(included, (el) => el.bg(VISUAL_BACKGROUND))
      .when(!!item.action && !range, (el) =>
        el
          .cursor_pointer()
          .hover((s) => s.bg(t.hover))
          .on_click((_e, cx) => panel.pick(page, index, cx, rowId(item))),
      ),
    item,
    t,
    pinned,
  );
  if (range && (selected || included)) {
    return fieldOutline("prs", true, VISUAL_ACCENT)(line, selected, 6, VISUAL_SECONDARY);
  }
  return panel.nav.mark(line, selected);
}

export function renderList(panel: PanelControls, page: Page, rows: Array<PullRow>, t: Theme, reveal: boolean) {
  const active = panel.nav.inside && !panel.typing && !page.onBack ? page.at : -1;
  const paint = (item: PullRow, i: number) => renderListRow(panel, page, item, i, t, active === i);
  const files = page.kind === "files" && rows[1]?.tabs;
  page.cardSizes = page.kind === "list" || page.kind === "stack" || files ? cardSizes(rows) : undefined;
  // Checks, comments and reviews wrap to different heights. Let GPUI
  // measure only the visible rows and the small band beside them.
  const activity = rows.length >= 24 && ["detail", "conversation", "review", "deliver", "batch"].includes(page.kind);
  if (page.cardSizes || activity) {
    // A lazy row can only receive one click action. Keep the two tab
    // targets and title above the scrolling rows.
    const pinned = rows[1]?.tabs ? 2 : 0;
    if (reveal) {
      (page.cardSizes ? panel.cards : panel.scroll).scroll_to_item(Math.max(page.at - pinned, 0));
    }
    const list = renderMeasuredList(panel, page, rows, t, active, pinned);
    if (!pinned) {
      return list;
    }
    return v_flex()
      .flex_1()
      .min_h(0)
      .child(
        v_flex()
          .flex_none()
          .pt(7)
          .px(7)
          .gap(3)
          .child(renderListRow(panel, page, { ...rows[0], compact: !!files || panel.short }, 0, t, active === 0, true))
          .child(paint(rows[1], 1)),
      )
      .child(list);
  }
  if (reveal) {
    panel.scroll.scroll_to_item(page.at);
  }
  return div()
    .flex_1()
    .min_h(0)
    .relative()
    .child(
      v_flex()
        .id("pr-list")
        .absolute()
        .inset_0()
        .overflow_y_scroll()
        .track_scroll(panel.scroll)
        .p(7)
        .gap(3)
        .children(rows.map(paint)),
    )
    .child(Scrollbar.vertical("pr-list").absolute().inset_0());
}
