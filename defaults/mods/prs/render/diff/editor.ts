import type { Theme } from "../../../../frontend.js";
import type { PullRow } from "../../../../types/pulls.js";
import type { PageOf } from "../../pages/navigation.js";
import { rowId } from "../../pages/navigation.js";
import { location } from "../../review/drafts.js";
import type { PanelControls } from "../controls.js";
import { actionButton } from "../controls.js";
import { patchHeight } from "./geometry.js";
import { renderPatch } from "./patch.js";
import { Textarea, h_flex, v_flex } from "gpui-base";
import { div } from "gpui-kit";

// Keep the patch mounted behind the draft, with the original lines marked.
// Reuse edit actions so saving, confirmation and keyboard routing stay identical.
export function renderComment(
  panel: PanelControls,
  page: PageOf<"edit">,
  diff: PageOf<"diff">,
  rows: Array<PullRow>,
  t: Theme,
) {
  const anchor = location(page.draft.anchor);
  const above = (diff.at - (diff.top ?? 0)) * patchHeight() > panel.lines.viewport_size().height / 2;
  const actions = h_flex().flex_none().flex_wrap().gap(6).items_center();
  for (const [index, item] of rows.entries()) {
    if (!item.action || !item.title) {
      continue;
    }
    const title = item.title;
    const label = panel.narrow ? title.replace(" to GitHub", "").replace(" draft", "") : title;
    const button = actionButton(
      panel,
      `pr-comment-${index}`,
      label,
      (cx) => panel.pick(page, index, cx, rowId(item)),
      t,
    )
      .tooltip(item.subtitle ?? title)
      .text_size(12)
      .font_medium()
      .bg(index === 0 ? t.ansi2 : t.selected)
      .text_color(index === 0 ? t.canvas : title === "Discard draft" ? t.ansi1 : t.foreground);
    actions.child(panel.nav.mark(button, !panel.typing && !page.onBack && page.at === index));
  }
  const popup = v_flex()
    .id("pr-comment-popup")
    .w_full()
    .max_w(530)
    .max_h_full()
    .rounded(9)
    .shadow_lg()
    .border_1()
    .border_color(t.border)
    .bg(t.raised)
    .p(10)
    .gap(8)
    .child(div().flex_none().font_semibold().truncate().child("Add a comment"))
    .child(
      div()
        .flex_none()
        .text_size(11)
        .text_color(t.muted)
        .truncate()
        .text_ellipsis_middle()
        .tooltip(anchor)
        .child(anchor),
    )
    .child(renderDraftEditor(panel, t))
    .child(actions);
  return v_flex()
    .relative()
    .flex_1()
    .min_h(0)
    .child(renderPatch(panel, diff, t, page.range))
    .child(
      v_flex()
        .absolute()
        .inset_0()
        .p(10)
        .items_center()
        .when(!above, (el) => el.justify_end())
        .child(popup),
    );
}

export function renderDraftEditor(panel: PanelControls, t: Theme) {
  return div()
    .p(7)
    .rounded(7)
    .h(panel.short ? 68 : 105)
    .min_h(42)
    .border_1()
    .border_color(panel.typing ? t.accent : t.border)
    .bg(t.input)
    .child(Textarea.new(panel.input).size_full().text_size(13).text_color(t.foreground));
}
