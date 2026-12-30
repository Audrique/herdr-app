import type { Theme } from "../../../frontend.js";
import type { Page, PageOf } from "../pages/navigation.js";
import type { Frame, PanelControls } from "./controls.js";
import { renderList, renderListRow } from "./list.js";
import { renderToolbar, sessionPath } from "./toolbar.js";
import { v_flex } from "gpui-base";
import { div } from "gpui-kit";

// Only list-initiated merges float over the list. Keep the existing
// Conversation, stack and close flows, including their back targets.
export function mergeParent(page: Page) {
  if (page.kind === "batch" && page.method !== "close" && !page.result) {
    const parent = page.method ? page.parent?.parent : page.parent;
    return parent?.kind === "list" ? parent : undefined;
  }
  const menu = page.kind === "confirm-action" ? page.parent : page;
  return menu?.kind === "merge" && menu.parent?.kind === "list" ? menu.parent : undefined;
}

export function renderMergePopup(panel: PanelControls, frame: Frame, page: Page, list: PageOf<"list">, t: Theme) {
  const { rows, previous } = frame;
  const active = panel.nav.inside && !panel.typing && !page.onBack ? page.at : -1;
  const reveal = active >= 0 && (panel.reveal || previous !== page.at);
  // A large selection already uses the virtual list behind the dialog.
  // Keep the measured renderer for long confirmations as well.
  const measured = page.kind === "batch" && rows.length >= 24 && !!list.cardSizes;
  if (rows.length && reveal && !measured) {
    panel.popupScroll.scroll_to_item(active);
    panel.reveal = false;
  }
  const message =
    page.error || page.note || (page.loading ? "Checking merge options…" : page.posting ? "Updating GitHub…" : "");
  const preferred = rows.find((item) => item.preferred) ?? rows.find((item) => item.id?.startsWith("method:"));
  const body = measured
    ? renderList(panel, page, rows, t, reveal)
    : v_flex()
        .id("pr-merge-options")
        .min_h(0)
        .overflow_y_scroll()
        .track_scroll(panel.popupScroll)
        .p(7)
        .children(
          rows.map((item, i) => {
            const choice = item.id?.startsWith("method:")
              ? { ...item, primary: item === preferred, subtitle: null }
              : item;
            return renderListRow(panel, page, choice, i, t, active === i);
          }),
        );
  const popup = v_flex()
    .id("pr-merge-popup")
    .w_full()
    .max_w(392)
    .when(measured, (el) => el.h(410))
    .max_h_full()
    .rounded(10)
    .border_1()
    .border_color(t.border)
    .bg(t.raised)
    .shadow_lg()
    .overflow_hidden()
    .child(renderToolbar(panel, frame, t, false, false, true))
    .when(!!message, (el) =>
      el.child(
        div()
          .id("pr-merge-message")
          .max_h(panel.short ? 85 : 130)
          .overflow_y_scroll()
          .px(14)
          .py(10)
          .text_size(12)
          .whitespace_normal()
          .text_color(page.error ? t.ansi1 : t.muted)
          .child(message),
      ),
    )
    .when(!!rows.length, (el) => el.child(body));

  // Keep the list and its own scroll handle mounted. Actions on a stale
  // page cannot run while the dialog owns the panel.
  const background = panel.rows(list);
  return v_flex()
    .relative()
    .flex_1()
    .min_h(0)
    .child(renderToolbar(panel, { ...frame, page: list, view: null }, t, true, false))
    .child(sessionPath(frame, panel.session.review.repo, t))
    .child(renderList(panel, list, background.slice(0, -1), t, false))
    .child(v_flex().absolute().inset_0().bg("#00000080").p(10).items_center().justify_center().child(popup));
}
