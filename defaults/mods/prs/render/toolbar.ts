import type { Context } from "gpui-kit";
import type { Theme } from "../../../frontend.js";
import { canRefresh, selectedStack } from "../pages/cursor.js";
import type { PageControl } from "../pages/navigation.js";
import { backLabel, previousPage, reviewable } from "../pages/navigation.js";
import type { Frame, PanelControls } from "./controls.js";
import { actionButton, shortcut, tooltip } from "./controls.js";
import { icon, stackBadge } from "./stack.js";
import { h_flex } from "gpui-base";
import { div, svg } from "gpui-kit";

export function renderToolbar(panel: PanelControls, frame: Frame, t: Theme, popup = false) {
  const { page, view, keys, sessionColor } = frame;
  const active = (control: PageControl) => page === panel.page && page?.control === control && !panel.typing;
  const activate = (control: PageControl) => (cx: Context) => page && panel.activateControl(page, control, cx);
  const pr = reviewable(page);
  const parent = page && previousPage(page);
  const back = page?.kind === "files" ? "Conversation" : parent ? backLabel(parent) : "";
  const reviewCount = pr ? panel.session.review.drafts(pr.number).filter((d) => d.body.trim()).length : 0;
  const title =
    page?.actionTitle ?? (popup && page?.error ? page.title?.replace(/\?$/, "") : page?.title) ?? "Pull requests";
  const reading = (page?.kind === "detail" || page?.kind === "files") && !!page.pr;
  const caption = reading
    ? ""
    : panel.narrow && page?.kind === "diff"
      ? title.slice(title.lastIndexOf("/") + 1)
      : title;
  const action = view?.action;
  const target = page && page === panel.page ? selectedStack(page) : undefined;
  const progress = popup && !!page?.actionTitle;
  return h_flex()
    .min_h(34)
    .when(progress, (el) => el.py(5))
    .flex_none()
    .px(panel.narrow ? 4 : 7)
    .gap(panel.narrow ? 3 : 6)
    .items_center()
    .border_b(1)
    .border_color(t.border)
    .when(!popup && !!parent, (el) =>
      el.child(
        panel.nav.mark(
          actionButton(panel, "pr-back", panel.narrow ? "←" : `← ${back}`, activate("back"), t).tooltip(
            tooltip(`Back to ${back}`, [keys?.cancel, keys?.back].filter(Boolean).join(" or ")),
          ),
          active("back"),
        ),
      ),
    )
    .when(popup && !!page?.error && !page.actionTitle, (el) => el.child(icon("x", t.ansi1)))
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
        .when(!progress, (el) => el.truncate())
        .when(progress, (el) => el.whitespace_normal().max_h(44))
        .font_semibold()
        .tooltip(title)
        .when(page?.kind === "diff", (el) => el.text_ellipsis_middle())
        .child(caption),
    )
    .when(!!target, (el) =>
      target && page
        ? el.child(
            panel.nav.mark(
              stackBadge(target.stack, t, panel.narrow)
                .id("pr-view-stack")
                .on_click((_e, cx) => {
                  const current = selectedStack(page);
                  if (current?.member === target.member && current.stack.number === target.stack.number) {
                    panel.activateControl(page, "view-stack", cx);
                  }
                }),
              active("view-stack"),
            ),
          )
        : el,
    )
    .when(action === "create" || action === "extend", (el) =>
      el.child(
        panel.nav.mark(
          actionButton(
            panel,
            "pr-stack-action",
            action === "extend" ? "Add to stack…" : "Create stack…",
            activate("stack-action"),
            t,
          )
            .text_color(t.accent)
            .tooltip(tooltip("Review order", keys?.stackAction)),
          active("stack-action"),
        ),
      ),
    )
    .when(!!pr, (el) =>
      el.child(
        panel.nav.mark(
          actionButton(panel, "pr-review", !reviewCount ? "Review" : `Review (${reviewCount})`, activate("review"), t)
            .text_color(t.accent)
            .tooltip(
              tooltip("Review local comments", page?.kind === "diff" && page.browsing ? undefined : keys?.review),
            ),
          active("review"),
        ),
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
          .tooltip(tooltip("Loaded within 30 seconds", shortcut(keys?.refresh, "to refresh"))),
      ),
    )
    .when(!!page && canRefresh(page), (el) =>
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
            .tooltip(tooltip("Refresh", keys?.refresh))
            .on_click((_e, cx) => activate("refresh")(cx))
            .child(svg("mods/workspace-chrome/refresh.svg").size(15)),
          active("refresh"),
        ),
      ),
    )
    .when(popup && !page?.posting, (el) =>
      el.child(
        panel.nav.mark(
          actionButton(panel, "pr-merge-close", "×", activate("close"), t).tooltip(tooltip("Close", keys?.close)),
          active("close"),
        ),
      ),
    )
    .when(!popup, (el) =>
      el.child(
        panel.nav.mark(
          actionButton(
            panel,
            "pr-close",
            "×",
            (cx) => (page ? activate("close")(cx) : !panel.page && panel.nav.close()),
            t,
          ),
          active("close"),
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
