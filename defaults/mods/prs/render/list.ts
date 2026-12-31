import type { Theme } from "../../../frontend.js";
import type { PullRow } from "../../../types/pulls.js";
import { prIcon } from "./stack.js";
import { paintRow } from "./cards.js";
import { cardSizes, restoreCard } from "../pages/measurements.js";
import type { Page } from "../pages/navigation.js";
import { rowId } from "../pages/navigation.js";
import { fieldOutline } from "../shared/input/field-outline.js";
import { VISUAL_ACCENT, VISUAL_BACKGROUND, VISUAL_SECONDARY, selectedRows } from "../shared/input/visual-lines.js";
import type { PanelControls } from "./controls.js";
import { Input, Scrollbar, Textarea, h_flex, v_flex, v_virtual_list } from "gpui-base";
import { div, list as measuredList } from "gpui-kit";

export function renderMeasuredList(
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
      .when(selected && !range && !item.post, (el) => el.bg(t.selected))
      .when(included, (el) => el.bg(VISUAL_BACKGROUND))
      .when(!!item.action && !range, (el) => el.cursor_pointer().hover((s) => s.bg(t.hover)));
    if (sizes) {
      line.h(item.number ? sizes[index] : sizes[index] - 3).justify_center();
    }
    const card = mark(paintRow(line, item, t, !!sizes), selected, 6, included ? VISUAL_SECONDARY : undefined);
    return sizes
      ? card
      : div()
          .pb(item.map || item.mapHeader ? 0 : 3)
          .child(card);
  };
  const id = sizes ? `pr-${page.kind}-cards` : `pr-${page.kind}-${page.pr?.number ?? 0}`;
  const count = rows.length - pinned;
  const key = (i: number) => rowId(rows[pinned + i]);
  const list = sizes
    ? v_virtual_list(id, count, sizes.slice(pinned), key, (range) =>
        Array.from({ length: range.end - range.start }, (_, i) => paint(pinned + range.start + i)),
      ).track_scroll(panel.cardScroll(page))
    : measuredList(id, count, key, (i) => paint(pinned + i)).track_scroll(panel.scroll);
  list.size_full().on_item_click((id, cx) => {
    const row = rows.find((item) => rowId(item) === id);
    if (row?.action || row?.post) {
      panel.pick(page, id, cx);
    }
  });
  return div().relative().flex_1().min_h(0).m(7).child(list).child(Scrollbar.vertical(id).absolute().inset_0());
}

export function renderListRow(
  panel: PanelControls,
  page: Page,
  item: PullRow,
  index: number,
  t: Theme,
  selected: boolean,
  pinned = false,
) {
  if (item.commitField) {
    const title = item.commitField === "title";
    const field = title ? Input.new(panel.commitTitle) : Textarea.new(panel.commitBody);
    return panel.nav.mark(
      v_flex()
        .id(`pr-commit-${item.commitField}`)
        .flex_none()
        .p(7)
        .gap(5)
        .child(
          div()
            .text_size(12)
            .font_semibold()
            .child(item.title ?? ""),
        )
        .child(
          div()
            .h(title ? 36 : panel.short ? 74 : 116)
            .px(8)
            .py(6)
            .bg(t.input)
            .rounded(6)
            .border_1()
            .border_color(selected || (panel.typing && page.at === index) ? t.accent : t.border)
            .child(field.size_full().text_size(13).text_color(t.foreground)),
        ),
      selected,
    );
  }
  if (item.tabs && page.pr) {
    const active = page.kind === "files" ? 1 : 0;
    const counts = [page.pr.comments, page.pr.changedFiles];
    return h_flex()
      .flex_none()
      .gap(4)
      .border_b(1)
      .border_color(t.border)
      .children(
        ["Conversation", "Files changed"].map((name, tab) =>
          panel.nav.mark(
            h_flex()
              .id(`pr-tab-${tab}`)
              .items_center()
              .justify_center()
              .gap(6)
              .flex_1()
              .min_w(0)
              .py(8)
              .cursor_pointer()
              .text_color(tab === active ? t.foreground : t.muted)
              .when(tab === active, (el) => el.rounded_t(6).border_t(1).border_l(1).border_r(1).font_semibold())
              .when(tab !== active, (el) => el.border_b(1))
              .border_color(t.input)
              .hover((el) => el.bg(t.hover))
              .on_click((_e, cx) => {
                panel.activateControl(page, tab === 1 ? "files" : "conversation", cx);
              })
              .when(!panel.narrow, (el) => el.child(prIcon(tab ? "diff" : "discussion", t.muted)))
              .child(div().min_w(0).truncate().child(name))
              .when(!panel.narrow && counts[tab] !== undefined, (el) =>
                el.child(div().px(6).text_size(11).rounded(10).bg(t.selected).child(String(counts[tab]))),
              ),
            selected && page.control === (tab ? "files" : "conversation"),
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
          .on_click((_e, cx) => panel.pick(page, rowId(item), cx)),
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
  const active =
    panel.page !== page || !panel.nav.inside || panel.typing
      ? -1
      : page.control === "summary"
        ? 0
        : page.control === "conversation" || page.control === "files"
          ? 1
          : page.control
            ? -1
            : page.at;
  const paint = (item: PullRow, i: number) => renderListRow(panel, page, item, i, t, active === i);
  const files = page.kind === "files" && rows[1]?.tabs;
  page.cardSizes = page.kind === "list" || page.kind === "stack" ? cardSizes(rows) : undefined;
  // Checks, comments and reviews wrap to different heights. Let GPUI
  // measure only the visible rows and the small band beside them.
  const activity =
    ["detail", "files", "conversation", "review", "deliver", "confirm"].includes(page.kind) ||
    (rows.length >= 24 && (page.kind === "batch" || page.kind === "confirm-action"));
  page.measuredFrom = activity ? (rows[1]?.tabs ? 2 : 0) : undefined;
  if (page.cardSizes || activity) {
    // A lazy row can only receive one click action. Keep the two tab
    // targets and title above the scrolling rows.
    const pinned = rows[1]?.tabs ? 2 : 0;
    const resume = page.resume;
    const index = resume ? page.selection.indexOf(resume.key) : -1;
    page.resume = undefined;
    if (resume && index >= pinned && index < rows.length) {
      if (page.cardSizes) {
        restoreCard(panel.cardScroll(page), page.cardSizes, index - pinned);
      } else {
        panel.scroll.scroll_to_item(index - pinned, resume.offset);
      }
    } else if (reveal) {
      (page.cardSizes ? panel.cardScroll(page) : panel.scroll).scroll_to_item(Math.max(page.at - pinned, 0));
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
        .gap(0)
        .children(rows.map(paint)),
    )
    .child(Scrollbar.vertical("pr-list").absolute().inset_0());
}
