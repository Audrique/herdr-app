import type { Theme } from "../../../frontend.js";
import { activeVisit } from "../checkout.js";
import { backLabel, previousPage } from "../pages/navigation.js";
import type { Frame, PanelControls } from "./controls.js";
import { actionButton, shortcut, tooltip } from "./controls.js";
import { h_flex } from "gpui-base";
import { div, svg } from "gpui-kit";

export function renderToolbar(panel: PanelControls, frame: Frame, t: Theme, refresh: boolean, onRefresh: boolean) {
  const { page, visit, rows, keys, sessionColor } = frame;
  const reviewable =
    page?.pr && !page.error && !page.loading && ["detail", "conversation", "diff", "files", "edit"].includes(page.kind);
  const parent = page && previousPage(page);
  const back = parent ? backLabel(parent) : "";
  const reviewCount =
    reviewable && page.pr ? panel.session.review.drafts(page.pr.number).filter((d) => d.body.trim()).length : 0;
  const title = page?.title ?? "Pull requests";
  const caption = panel.narrow && page?.kind === "diff" ? title.slice(title.lastIndexOf("/") + 1) : title;
  const stackAction = page?.kind === "stack" && rows.at(-1)?.id;
  const mergeAt =
    page?.kind === "detail" || page?.kind === "stack" ? rows.findIndex((item) => item.id === "merge-options") : -1;
  return h_flex()
    .h(34)
    .flex_none()
    .px(panel.narrow ? 4 : 7)
    .gap(panel.narrow ? 3 : 6)
    .items_center()
    .border_b(1)
    .border_color(t.border)
    .when(!!parent, (el) =>
      el.child(
        panel.nav.mark(
          actionButton(
            panel,
            "pr-back",
            panel.narrow ? "←" : `← ${back}`,
            (cx) => panel.current(page) && panel.back(cx),
            t,
          ).tooltip(tooltip(`Back to ${back}`, [keys?.cancel, keys?.back].filter(Boolean).join(" or "))),
          !!page?.onBack && !panel.typing,
        ),
      ),
    )
    .when(!panel.narrow, (el) =>
      el.child(
        svg("mods/workspace-chrome/prs.svg")
          .size(14)
          .text_color(t[sessionColor ?? "muted"]),
      ),
    )
    .child(
      div()
        .flex_1()
        .min_w(0)
        .truncate()
        .font_semibold()
        .tooltip(title)
        .when(page?.kind === "diff", (el) => el.text_ellipsis_middle())
        .child(caption),
    )
    .when(stackAction === "create-stack" || stackAction === "extend-stack", (el) =>
      el.child(
        actionButton(
          panel,
          "pr-stack-action",
          stackAction === "extend-stack" ? "Add to stack…" : "Create stack…",
          (cx) => page && panel.pick(page, rows.length - 1, cx, String(stackAction)),
          t,
        )
          .text_color(t.accent)
          .tooltip(tooltip("Review order", keys?.activateLast)),
      ),
    )
    .when(mergeAt >= 0, (el) =>
      el.child(
        actionButton(
          panel,
          "pr-merge",
          page?.kind === "stack" ? "Merge stack…" : "Merge…",
          (cx) => page && panel.pick(page, mergeAt, cx, "merge-options"),
          t,
        )
          .text_color(t.accent)
          .tooltip(tooltip("Review merge options", keys?.merge)),
      ),
    )
    .when(!!reviewable, (el) =>
      el.child(
        actionButton(
          panel,
          "pr-review",
          panel.narrow && !reviewCount ? "Review" : `Review (${reviewCount})`,
          (cx) => page && panel.reviewPage(page, cx),
          t,
        )
          .text_color(t.accent)
          .tooltip(tooltip("Review local comments", page?.kind === "diff" && page.browsing ? undefined : keys?.review)),
      ),
    )
    .when(page?.kind === "list" && !page.loading && page.refreshing, (el) =>
      el.child(div().text_size(11).text_color(t.muted).child("Updating…")),
    )
    .when(!!page?.recent, (el) =>
      el.child(
        div()
          .text_size(11)
          .text_color(t.muted)
          .child("Recent")
          .tooltip(tooltip("Loaded within 30 seconds", shortcut(keys?.activateLast, "to refresh"))),
      ),
    )
    .when(refresh, (el) =>
      el.child(
        panel.nav.mark(
          div()
            .id("pr-refresh")
            .p(5)
            .flex_none()
            .rounded(5)
            .cursor_pointer()
            .text_color(t.muted)
            .hover((el) => el.bg(t.hover).text_color(t.foreground))
            .tooltip(tooltip("Refresh", keys?.activateLast))
            .on_click((_e, cx) => page && panel.pick(page, rows.length - 1, cx, "refresh"))
            .child(svg("mods/workspace-chrome/refresh.svg").size(15)),
          onRefresh,
        ),
      ),
    )
    .child(
      actionButton(
        panel,
        "pr-close",
        "×",
        () => {
          if (page === panel.page && visit?.key === activeVisit()?.key) {
            panel.nav.close();
          }
        },
        t,
      ),
    );
}
