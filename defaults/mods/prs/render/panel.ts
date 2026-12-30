import type { Theme } from "../../../frontend.js";
import { location } from "../review/drafts.js";
import { readingCenter } from "../review/patch.js";
import { dialogShortcut } from "../shared/input/dialog-keys.js";
import type { Frame, PanelControls } from "./controls.js";
import { renderComment, renderDraftEditor } from "./diff/editor.js";
import { renderDiff } from "./diff/files.js";
import { patchHeight } from "./diff/geometry.js";
import { renderDiffHints, renderFileStrip } from "./diff/navigation.js";
import { renderList } from "./list.js";
import { mergeParent } from "../pages/navigation.js";
import { renderMergePopup } from "./merge.js";
import { renderToolbar, sessionPath } from "./toolbar.js";
import { Input, v_flex } from "gpui-base";
import type { Context } from "gpui-kit";
import { div } from "gpui-kit";
import { settings } from "herdr";

export function renderPanel(panel: PanelControls, frame: Frame, t: Theme) {
  const { page, rows, previous, visit, keys } = frame;
  const refresh = (page?.kind === "list" || page?.kind === "detail") && rows.at(-1)?.id === "refresh";
  const onRefresh = refresh && !page?.onBack && page?.at === rows.length - 1;
  const normal = (_e: unknown, cx: Context) => panel.leaveInput(cx);
  const root = v_flex()
    .id("prs")
    .on_size_change(({ width, height }, cx) => {
      // A utility can move below the terminal while a row is selected.
      // Width and height change independently on a stacked layout.
      const zoom = settings().zoom;
      const logical = width / zoom;
      panel.short = height / zoom < 410;
      panel.narrow = logical < 330;
      panel.columnWidth = logical >= 700 ? Math.min(300, Math.floor(logical * 0.36)) : 0;
      if (panel.page?.kind === "diff") {
        panel.page.revealFile = true;
      }
      panel.reveal = panel.nav.inside;
      cx.notify();
    })
    .size_full()
    .overflow_hidden()
    .text_size(13)
    .text_color(t.foreground)
    .when(panel.nav.enabled, (el) => panel.nav.bindEditor(el, normal))
    .on_key_down((e, cx) => {
      if (panel.typing && dialogShortcut(e, "cancel", "escape")) {
        normal(e, cx);
        cx.stop_propagation();
      }
    });
  const list = page && mergeParent(page);
  if (list && page) {
    return panel.nav.frame(root.child(renderMergePopup(panel, frame, page, list, t)));
  }
  root.child(renderToolbar(panel, frame, t, refresh, onRefresh));
  if (!page) {
    return panel.nav.frame(
      root.child(div().p(14).text_color(t.muted).child("Select a local session and terminal to review pull requests.")),
    );
  }
  const composing = page.kind === "edit" && page.parent?.kind === "diff";
  if (page.kind === "diff") {
    root.child(renderFileStrip(panel, page, t, keys));
  } else if (visit && panel.session.checkout && !composing && page.kind === "list") {
    root.child(sessionPath(frame, panel.session.checkout.repo, t));
  }
  if (page.kind === "ready" || page.loading || page.posting || (page.refreshing && !rows.length)) {
    root.child(
      div()
        .p(14)
        .text_color(t.muted)
        .child(
          !page.posting
            ? "Loading…"
            : page.kind === "batch" || page.kind === "confirm-action"
              ? "Updating GitHub…"
              : page.kind === "deliver" && page.target
                ? "Sending…"
                : "Posting…",
        ),
    );
  }
  const notice = page.error || page.note;
  if (notice) {
    root.child(
      div()
        .px(12)
        .py(6)
        .text_color(page.error ? t.ansi1 : page.warning || page.kind === "diff" ? t.ansi3 : t.ansi2)
        .child(notice),
    );
  }
  if (page.kind === "link" && !page.loading) {
    root.child(
      div()
        .mx(10)
        .my(6)
        .px(8)
        .h(36)
        .rounded(7)
        .border_1()
        .border_color(panel.typing ? t.accent : t.border)
        .bg(t.input)
        .child(Input.new(panel.linkInput).size_full().text_size(13).text_color(t.foreground)),
    );
  }
  if (page.kind === "edit") {
    if (page.parent?.kind === "diff") {
      return panel.nav.frame(root.child(renderComment(panel, page, page.parent, rows, t)));
    }
    root
      .child(div().px(12).py(4).truncate().text_color(t.muted).child(location(page.draft.anchor)))
      .child(renderDraftEditor(panel, t).mx(10));
  }
  if (rows.length) {
    const diff = page.kind === "diff";
    const reveal = !onRefresh && page.at >= 0 && (panel.reveal || previous !== page.at);
    if (reveal && diff) {
      // The native default scrolls just far enough to reveal its target.
      // Request the cursor directly for motion, including G and paging.
      if (page.top === undefined) {
        panel.lines.scroll_to_item(page.at);
      } else {
        const center = readingCenter(
          page.at,
          page.top,
          page.rows.length,
          panel.lines.viewport_size().height,
          patchHeight(),
        );
        panel.lines.scroll_to_item(center, "center");
      }
      page.top = undefined;
    }
    panel.reveal = false;
    root.child(
      diff ? renderDiff(panel, page, t, keys) : renderList(panel, page, refresh ? rows.slice(0, -1) : rows, t, reveal),
    );
    if (diff) {
      root.child(renderDiffHints(panel, page, t, frame));
    }
  }
  return panel.nav.frame(root);
}
