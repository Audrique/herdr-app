import type { Theme } from "../../../frontend.js";
import { activeVisit } from "../checkout.js";
import { backLabel, previousPage, reviewable } from "../pages/navigation.js";
import type { Frame, PanelControls } from "./controls.js";
import { actionButton, shortcut, tooltip } from "./controls.js";
import { icon } from "./stack.js";
import { h_flex } from "gpui-base";
import { div, svg } from "gpui-kit";

export function renderToolbar(
  panel: PanelControls,
  frame: Frame,
  t: Theme,
  refresh: boolean,
  onRefresh: boolean,
  popup = false,
) {
  const { page, visit, view, keys, sessionColor } = frame;
  const pr = reviewable(page);
  const parent = page && previousPage(page);
  const back = page?.kind === "files" ? "Conversation" : parent ? backLabel(parent) : "";
  const reviewCount = pr ? panel.session.review.drafts(pr.number).filter((d) => d.body.trim()).length : 0;
  const outcome =
    page?.kind === "confirm-action"
      ? page.result?.status
      : page?.kind === "batch" && page.result && !page.stopped
        ? page.method === "queue"
          ? "enqueued"
          : "merged"
        : undefined;
  const title = (popup && page?.error ? page.title?.replace(/\?$/, "") : page?.title) ?? "Pull requests";
  const reading = (page?.kind === "detail" || page?.kind === "files") && !!page.pr;
  const caption = reading
    ? ""
    : panel.narrow && page?.kind === "diff"
      ? title.slice(title.lastIndexOf("/") + 1)
      : title;
  const action = view?.action;
  return h_flex()
    .h(34)
    .flex_none()
    .px(panel.narrow ? 4 : 7)
    .gap(panel.narrow ? 3 : 6)
    .items_center()
    .border_b(1)
    .border_color(t.border)
    .when(!popup && !!parent, (el) =>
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
    .when(popup && !!page?.error, (el) => el.child(icon("x", t.ansi1)))
    .when(popup && (outcome === "merged" || outcome === "rebased"), (el) => el.child(icon("circle-check", t.ansi2)))
    .when(popup && (outcome === "enqueued" || outcome === "pending"), (el) => el.child(icon("clock", t.ansi3)))
    .when(!popup && !panel.narrow && !reading, (el) =>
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
    .when(action === "create" || action === "extend", (el) =>
      el.child(
        actionButton(
          panel,
          "pr-stack-action",
          action === "extend" ? "Add to stack…" : "Create stack…",
          (cx) => page && panel.pick(page, action + "-stack", cx),
          t,
        )
          .text_color(t.accent)
          .tooltip(tooltip("Review order", keys?.activateLast)),
      ),
    )
    .when(!!pr, (el) =>
      el.child(
        actionButton(
          panel,
          "pr-review",
          !reviewCount ? "Review" : `Review (${reviewCount})`,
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
            .on_click((_e, cx) => page && panel.pick(page, "refresh", cx))
            .child(svg("mods/workspace-chrome/refresh.svg").size(15)),
          onRefresh,
        ),
      ),
    )
    .when(popup && !page?.posting, (el) =>
      el.child(
        panel.nav.mark(
          actionButton(panel, "pr-merge-close", "×", (cx) => page && panel.dismissMerge(page, cx), t).tooltip(
            tooltip("Close", keys?.close),
          ),
          !!page?.onBack && !panel.typing,
        ),
      ),
    )
    .when(!popup, (el) =>
      el.child(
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
      ),
    );
}

export function sessionPath(frame: Frame, repo: string, t: Theme) {
  return div()
    .px(12)
    .py(5)
    .flex_none()
    .truncate()
    .text_color(t.muted)
    .text_size(11)
    .child(`${frame.visit?.space.name}  /  ${repo}`);
}
