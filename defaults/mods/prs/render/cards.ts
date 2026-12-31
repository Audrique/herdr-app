import type { Element } from "gpui-kit";
import type { Theme } from "../../../frontend.js";
import type { Detail, PullRow } from "../../../types/pulls.js";
import { div, svg } from "gpui-kit";
import { h_flex } from "gpui-base";
import { settings } from "herdr";
import { mergeStatus } from "../github/client.js";

import { fileMark } from "./controls.js";
import { markdown, paintPost } from "./post.js";
import { banner, caption, icon, layer, mapTitle, mergeGreen, prIcon, pullContent } from "./stack.js";

function stats(item: { additions: number; deletions: number }, t: Theme) {
  return h_flex()
    .flex_none()
    .gap(5)
    .text_size(12)
    .font_medium()
    .child(div().text_color(t.ansi2).child(`+${item.additions}`))
    .child(div().text_color(t.ansi1).child(`−${item.deletions}`));
}

function pullState(pr: Detail, t: Theme) {
  if (pr.state === "MERGED") {
    return { label: "Merged", color: t.ansi5 };
  }
  if (pr.state === "CLOSED") {
    return { label: "Closed", color: t.ansi1 };
  }
  return pr.isDraft ? { label: "Draft", color: t.muted } : { label: "Open", color: t.ansi2 };
}

function header(line: Element, item: PullRow, pr: Detail, t: Theme) {
  const { label } = pullState(pr, t);
  const badge =
    label === "Merged" ? "#8957e5" : label === "Closed" ? "#da3633" : label === "Draft" ? "#656c76" : mergeGreen;
  const native = pr.stack;
  const compact = !!item.compact;
  const branch = (value: string) =>
    caption(value, t.accent)
      .text_size(11)
      .font_family(settings().font_family ?? "JetBrains Mono")
      .py(2)
      .px(5)
      .bg(`${t.accent}18`)
      .rounded(5)
      .min_w(0)
      .text_ellipsis_middle()
      .tooltip(value);
  return line
    .px(6)
    .py(3)
    .gap(compact ? 4 : 7)
    .child(
      h_flex()
        .gap(6)
        .items_start()
        .child(
          div()
            .min_w(0)
            .flex_1()
            .font_medium()
            .text_size(compact ? 14 : 18)
            .whitespace_normal()
            .line_height(compact ? "17px" : "22px")
            .max_h(compact ? 51 : 110)
            .overflow_hidden()
            .tooltip(pr.title)
            .child(pr.title),
        )
        .child(
          div()
            .flex_none()
            .text_size(compact ? 13 : 15)
            .text_color(t.muted)
            .child(`#${pr.number}`),
        ),
    )
    .child(
      h_flex()
        .gap(6)
        .gap_y(4)
        .items_center()
        .flex_wrap()
        .child(
          h_flex()
            .gap(4)
            .px(8)
            .py(3)
            .rounded(16)
            .bg(badge)
            .flex_none()
            .items_center()
            .child(label === "Merged" ? prIcon("merged", "#ffffff") : icon("prs", "#ffffff"))
            .child(div().font_semibold().text_size(12).text_color("#ffffff").child(label)),
        )
        .when(!!native, (el) =>
          el.child(
            h_flex()
              .flex_none()
              .items_center()
              .gap(4)
              .px(7)
              .py(2)
              .rounded(14)
              .border_1()
              .border_color(t.input)
              .tooltip(`Stack #${native?.number} · ${native?.position} of ${native?.size}`)
              .child(icon("layers", t.muted))
              .child(div().text_size(12).child(`${native?.position}/${native?.size}`)),
          ),
        )
        .child(
          div()
            .text_size(12)
            .font_semibold()
            .min_w(0)
            .flex_grow(1)
            .truncate()
            .tooltip(pr.author?.login ?? "ghost")
            .child(pr.author?.login ?? "ghost"),
        )
        .child(stats(pr, t))
        .when(!!item.title, (el) =>
          el.child(
            caption(item.title ?? "", t.accent)
              .font_medium()
              .px(6)
              .py(2)
              .rounded(6)
              .bg(`${t.accent}18`)
              .tooltip(item.title ?? ""),
          ),
        ),
    )
    .child(
      h_flex()
        .items_center()
        .gap(5)
        .child(branch(pr.headRefName))
        .child(caption("→", t.muted).flex_none())
        .child(branch(pr.baseRefName)),
    );
}

function summary(line: Element, item: PullRow, t: Theme) {
  const { pr, number } = item;
  if (!pr) {
    return line.child(`#${number}`);
  }
  if (!number) {
    return header(line, item, pr, t);
  }
  const { color, label } = pullState(pr, t);
  const readiness = mergeStatus(pr);
  const glyph = readiness.color === "ansi2" ? "check" : readiness.color === "ansi1" ? "x" : "clock";
  const status =
    label === "Open"
      ? div().tooltip(readiness.label).child(icon(glyph, t[readiness.color]))
      : caption(label, color).font_medium().flex_none();
  return line
    .px(10)
    .py(4)
    .rounded(0)
    .border_b(1)
    .border_color(t.border)
    .tooltip(`${pr.title} · ${pr.headRefName} → ${pr.baseRefName} · ${readiness.reason}`)
    .child(
      h_flex()
        .gap(8)
        .items_start()
        .child(
          div()
            .mt(2)
            .child(label === "Merged" ? prIcon("merged", color) : icon("prs", color)),
        )
        .child(pullContent(item, pr, t, status)),
    );
}

function mergeButton(line: Element, item: PullRow, t: Theme) {
  const merge = item.id === "merge-options";
  const name = merge ? (item.mergeCount ? "Merge stack" : "Merge pull request") : (item.title ?? "");
  const queue = item.tag === "Queue only";
  const busy = item.id === "merge-progress";
  const feedback = busy || item.id === "merge-feedback";
  const color = busy
    ? t.working
    : item.status === "Failed"
      ? t.ansi1
      : item.status === "Pending"
        ? t.ansi3
        : feedback
          ? t.ansi2
          : mergeGreen;
  const button = h_flex()
    .items_center()
    .justify_center()
    .gap(7)
    .py(6)
    .px(10)
    .rounded(6)
    .bg(feedback ? `${color}1c` : color)
    .text_color(feedback ? color : "#ffffff")
    .when(busy, (el) => el.child(svg("mods/workspace-chrome/spinner.svg").size(14).text_color(t.working).spin(900)))
    .when(feedback && !busy, (el) =>
      el.child(icon(item.status === "Failed" ? "x" : item.status === "Pending" ? "clock" : "circle-check", color)),
    )
    .text_size(13)
    .font_semibold()
    .child(
      div()
        .min_w(0)
        .whitespace_normal()
        .child(queue ? "Add to merge queue" : name),
    )
    .when(!!item.mergeCount, (el) =>
      el.child(div().px(5).rounded(10).bg(`${t.canvas}28`).child(String(item.mergeCount))),
    )
    .when(merge && !queue, (el) => el.child(icon("chevron-down", "#ffffff")));
  if (feedback) {
    return line
      .gap(7)
      .py(10)
      .border_1()
      .border_color(`${color}80`)
      .bg(t.raised)
      .child(h_flex().child(button))
      .when(!!item.subtitle, (el) =>
        el.child(
          div()
            .text_size(12)
            .text_color(color)
            .whitespace_normal()
            .child(item.subtitle ?? ""),
        ),
      );
  }
  return line
    .gap(7)
    .py(10)
    .border_1()
    .bg(t.raised)
    .border_color(item.map ? t.border : `${color}b0`)
    .when(!!item.map, (el) => el.rounded_t(0))
    .when(!!item.subtitle && (!merge || queue || !item.subtitle.startsWith("Choose a method")), (el) =>
      el.child(
        div()
          .text_size(12)
          .text_color(t.muted)
          .whitespace_normal()
          .child(item.subtitle ?? ""),
      ),
    )
    .child(h_flex().child(button));
}

export function paintRow(line: Element, item: PullRow, t: Theme, bounded = false) {
  const { file, heading, title, subtitle, tag, banner: stack, status } = item;
  if (item.post) {
    return paintPost(line, item.post, item, t);
  }
  if (item.markdown !== undefined) {
    return line
      .when(!!title, (el) => el.child(caption(title ?? "", t.accent).tooltip(title ?? "")))
      .child(markdown(item.id ?? "draft", item.markdown));
  }
  if (item.thread) {
    return line
      .bg(t.raised)
      .font_family(settings().font_family ?? "JetBrains Mono")
      .text_size(12)
      .whitespace_normal()
      .child(item.thread);
  }
  if (item.id === "merge-options" || item.primary || item.id === "merge-progress" || item.id === "merge-feedback") {
    return mergeButton(line, item, t);
  }
  if (item.id?.startsWith("rebase-stack:") && title) {
    return line
      .py(6)
      .child(
        h_flex()
          .items_center()
          .child(
            div()
              .rounded(6)
              .border_1()
              .border_color(t.border)
              .bg(t.input)
              .px(12)
              .py(6)
              .text_size(13)
              .font_semibold()
              .text_color(t.foreground)
              .child(title),
          ),
      );
  }
  if (item.id?.startsWith("open-github:") && title) {
    return line
      .border_t(1)
      .border_color(t.border)
      .py(10)
      .tooltip("Open the pull request on GitHub")
      .child(
        h_flex()
          .items_center()
          .gap(7)
          .child(icon("prs", t.accent))
          .child(div().min_w(0).text_color(t.accent).whitespace_normal().child(title)),
      );
  }
  if (item.mapHeader) {
    return mapTitle(line, item, item.mapHeader, t);
  }
  if (item.id === "merge-scope" && heading) {
    return line.py(6).font_semibold().whitespace_normal().child(heading);
  }
  if (item.id?.startsWith("method:") && title && subtitle) {
    return line
      .border_1()
      .border_color(t.border)
      .py(10)
      .gap(5)
      .child(
        h_flex()
          .gap(7)
          .items_center()
          .child(
            icon(
              item.preferred ? "check" : item.id === "method:queue" ? "clock" : "git-branch",
              item.preferred ? t.ansi2 : t.muted,
            ),
          )
          .child(div().flex_1().min_w(0).font_semibold().whitespace_normal().child(title))
          .child(icon("chevron-right", t.dim)),
      )
      .child(div().text_size(12).text_color(t.muted).whitespace_normal().child(subtitle));
  }
  if (stack && title && tag && subtitle) {
    return banner(line, stack, item, t);
  }
  if (item.position || item.trunk) {
    return layer(line, item, t, bounded);
  }
  if (item.pr || item.number) {
    return summary(line, item, t);
  }
  if (item.code) {
    const tint = item.code[0] === "-" ? t.ansi1 : item.code[0] === "+" ? t.ansi2 : t.accent;
    return line
      .bg(`${tint}18`)
      .border_l(3)
      .border_color(tint)
      .font_family(settings().font_family ?? "JetBrains Mono")
      .text_size(12)
      .whitespace_normal()
      .child(item.code);
  }
  if (item.text !== undefined) {
    return line.whitespace_normal().text_color(t.muted).child(item.text);
  }
  if (item.id === "session" || item.id === "repository") {
    const color = item.id === "session" ? t.accent : t.muted;
    return line.py(5).child(
      h_flex()
        .gap(6)
        .items_center()
        .text_size(12)
        .child(icon(item.collapsed ? "chevron-right" : "chevron-down", color))
        .child(
          div()
            .min_w(0)
            .truncate()
            .font_semibold()
            .child(heading ?? ""),
        )
        .child(
          caption(tag ?? "", color)
            .flex_none()
            .px(6)
            .rounded(9)
            .bg(`${color}20`)
            .font_medium(),
        ),
    );
  }
  const label = heading ?? title ?? "";
  const color = status ? { Passed: t.ansi2, Failed: t.ansi1, Pending: t.ansi3, Skipped: t.muted }[status] : t.accent;
  const glyph =
    item.collapsed !== undefined
      ? item.collapsed
        ? "chevron-right"
        : "chevron-down"
      : item.status
        ? { Passed: "circle-check", Failed: "x", Pending: "clock", Skipped: "minus" }[item.status]
        : (
            {
              "Link a pull request": "plus",
              "Write a comment": "square-pen",
            } as Record<string, string | undefined>
          )[label];
  const badge = tag ?? status;
  if (item.heading) {
    line.pt(10).pb(3).text_size(13).font_semibold();
  }
  if (item.status) {
    line.py(4).text_size(12);
  }
  if (file) {
    line
      .py(subtitle ? 8 : 13)
      .rounded(0)
      .border_b(1)
      .border_color(t.border);
  }
  const body = h_flex().gap(7).items_center();
  if (file) {
    body.child(fileMark(file, t));
  } else if (glyph) {
    body.child(icon(glyph, color));
  }
  body.child(
    div()
      .flex_1()
      .min_w(0)
      .truncate()
      .when(!!item.file, (el) => el.text_ellipsis_middle())
      .child(label),
  );
  if (file) {
    body.child(stats(file, t));
  }
  if (badge) {
    body.child(caption(badge, color).flex_none());
  }
  if (item.action && !file && !heading && item.collapsed === undefined) {
    body.child(icon("chevron-right", t.dim));
  }
  line.tooltip([label, file?.status, subtitle].filter(Boolean).join(" · ")).child(body);
  if (subtitle && status === "Failed") {
    line.child(div().ml(21).text_color(t.ansi1).whitespace_normal().child(subtitle));
  } else if (subtitle) {
    line.child(caption(subtitle, t.muted).when(!!file, (el) => el.ml(21)));
  }
  return line;
}
