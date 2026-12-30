import type { Theme } from "../../../frontend.js";
import type { Page, PageOf } from "../pages/navigation.js";
import { dialogHints, withDialogBar } from "../shared/input/dialog-keys.js";
import { hints, shortcut } from "./controls.js";
import type { Frame, PanelControls } from "./controls.js";
import { renderList, renderListRow, renderMeasuredList } from "./list.js";
import { renderToolbar, sessionPath } from "./toolbar.js";
import { v_flex } from "gpui-base";
import { div } from "gpui-kit";

export function renderMergePopup(panel: PanelControls, frame: Frame, page: Page, list: PageOf<"list">, t: Theme) {
  const { rows, previous, keys } = frame;
  const active = panel.nav.inside && !panel.typing && !page.control && !page.posting ? page.at : -1;
  const reveal = active >= 0 && (panel.reveal || previous !== page.at);
  // A large selection already uses the virtual list behind the dialog.
  // Use measured rows for long lists of warnings or results.
  const measured = (page.kind === "batch" || page.kind === "confirm-action") && rows.length >= 24 && !!list.cardSizes;
  // Keep the scope or final status visible above the scrolling choices.
  const scope = rows[0]?.id === "merge-scope" ? rows[0].heading : undefined;
  const feedback = rows.length > 1 && rows[0].id === "merge-feedback";
  const pinned = scope || feedback ? 1 : 0;
  page.measuredFrom = measured ? pinned : undefined;
  if (rows.length && reveal) {
    (measured ? panel.scroll : panel.popupScroll).scroll_to_item(Math.max(0, active - pinned));
    panel.reveal = false;
  }
  const message = page.actionTitle ? "" : page.error || page.note || (page.loading ? "Checking…" : "");
  const preferred = rows.find((item) => item.preferred) ?? rows.find((item) => item.id?.startsWith("method:"));
  const body = measured
    ? renderMeasuredList(panel, page, rows, t, active, pinned)
    : v_flex()
        .id("pr-merge-options")
        .min_h(0)
        .overflow_y_scroll()
        .track_scroll(panel.popupScroll)
        .p(7)
        .children(
          rows.slice(pinned).map((item, i) => {
            const choice = item.id?.startsWith("method:") ? { ...item, primary: item === preferred } : item;
            return renderListRow(panel, page, choice, i + pinned, t, active === i + pinned);
          }),
        );
  const label = panel.typing
    ? dialogHints(["cancel", "Done"])
    : page.posting
      ? ""
      : hints(
          shortcut(rows.length && !panel.narrow ? keys?.move : undefined, "Move"),
          shortcut(rows.some((item) => item.action) ? keys?.pick : undefined, "Select"),
          shortcut(keys?.close, "Close"),
        );
  const content = v_flex()
    .min_h(0)
    .child(renderToolbar(panel, frame, t, true))
    .when(feedback, (el) =>
      el.child(
        v_flex()
          .id("pr-merge-outcome")
          .max_h(panel.short ? 88 : 144)
          .overflow_y_scroll()
          .pt(7)
          .px(7)
          .child(renderListRow(panel, page, rows[0], 0, t, active === 0)),
      ),
    )
    .when(!!scope, (el) =>
      el.child(
        div()
          .flex_none()
          .px(14)
          .pt(6)
          .text_size(12)
          .font_semibold()
          .truncate()
          .tooltip(scope ?? "")
          .child(scope ?? ""),
      ),
    )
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
  const popup = withDialogBar(content, { label, height: measured ? 410 : undefined }, panel.typing)
    .id("pr-merge-popup")
    .w_full()
    .max_w(392)
    .max_h_full()
    .rounded(10)
    .border_1()
    .border_color(t.border)
    .bg(t.raised)
    .shadow_lg()
    .overflow_hidden();

  // Keep the list and its own scroll handle mounted. Actions on a stale
  // page cannot run while the dialog owns the panel.
  const background = panel.rows(list);
  return v_flex()
    .relative()
    .flex_1()
    .min_h(0)
    .child(renderToolbar(panel, { ...frame, page: list, view: null }, t))
    .child(sessionPath(frame, panel.session.review.repo, t))
    .child(renderList(panel, list, background, t, false))
    .child(v_flex().absolute().inset_0().bg("#00000080").p(10).items_center().justify_center().child(popup));
}
