import type { Element, Color } from "gpui-kit";
import type { Theme } from "../../../frontend.js";
import type { PullRow } from "../../../types/pulls.js";
import { div, svg } from "gpui-kit";
import { h_flex, v_flex } from "gpui-base";
import { settings } from "herdr";
import { mergeStatus } from "../github/client.js";

const icon = (name: string, color: Color) =>
  svg(`mods/workspace-chrome/${name}.svg`).size(14).flex_none().text_color(color);
const caption = (text: string, color: Color) => div().text_size(11).text_color(color).truncate().child(text);

function stats(item: { additions: number; deletions: number }, t: Theme) {
  return h_flex()
    .flex_none()
    .gap(5)
    .text_size(12)
    .font_medium()
    .child(div().text_color(t.ansi2).child(`+${item.additions}`))
    .child(div().text_color(t.ansi1).child(`−${item.deletions}`));
}

function summary(line: Element, item: PullRow, t: Theme, grouped = false, bounded = false) {
  const { pr, number, tag, count } = item;
  if (item.compact && pr) {
    return line.tooltip(pr.title).child(div().truncate().font_semibold().child(pr.title));
  }
  const readiness = pr && mergeStatus(pr, item.activity);
  const state = readiness?.label ?? "View";
  const color = readiness ? t[readiness.color] : t.accent;
  line
    .gap(grouped ? 4 : 7)
    .py(grouped ? 7 : 10)
    .when(!!number, (el) => el.border_1().border_color(t.border))
    .child(
      h_flex()
        .gap(6)
        .items_center()
        .child(
          h_flex()
            .flex_none()
            .items_center()
            .gap(4)
            .px(7)
            .py(2)
            .rounded(10)
            .bg(`${color}1c`)
            .tooltip(readiness?.reason ?? "Open to load details")
            .child(icon("prs", color))
            .child(div().font_semibold().text_color(color).text_size(12).child(state)),
        )
        .child(
          caption(`#${pr?.number ?? number}`, t.muted)
            .flex_1()
            .min_w(0),
        )
        .when(!!count, (el) => el.child(caption(`${count} local`, t.accent)))
        .child(caption(tag ?? (pr?.updatedAt ? `Updated ${pr.updatedAt.slice(0, 10)}` : ""), t.muted)),
    );
  if (!pr) {
    return line.child(caption("Open to load details", t.muted));
  }
  return line
    .child(
      div()
        .font_semibold()
        .text_size(number ? 14 : 16)
        .whitespace_normal()
        .when(bounded, (el) => el.line_height("20px").max_h(40).overflow_hidden().tooltip(pr.title))
        .child(pr.title),
    )
    .when(!grouped, (el) =>
      el.child(
        h_flex()
          .gap(6)
          .items_center()
          .child(icon("git-branch", t.muted))
          .child(caption(pr.headRefName, t.accent).min_w(0).text_ellipsis_middle())
          .child(caption("→", t.muted).flex_none())
          .child(caption(pr.baseRefName, t.accent).min_w(0)),
      ),
    )
    .child(
      h_flex()
        .gap(6)
        .items_center()
        .child(
          caption(
            `@${pr.author?.login ?? "unknown"}  ·  ${pr.changedFiles} ${pr.changedFiles === 1 ? "file" : "files"}`,
            t.muted,
          )
            .flex_1()
            .min_w(0),
        )
        .child(stats(pr, t)),
    );
}

function banner(
  line: Element,
  {
    banner,
    title,
    tag,
    subtitle,
  }: { banner: NonNullable<PullRow["banner"]>; title: string; tag: string; subtitle: string },
  t: Theme,
) {
  const suggested = !banner.number;
  const color = suggested || banner.proposed ? t.accent : t.ansi5;
  return line
    .py(10)
    .border_1()
    .border_color(`${color}52`)
    .bg(`${color}12`)
    .child(
      h_flex()
        .items_center()
        .gap(9)
        .child(
          h_flex()
            .size(29)
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(8)
            .bg(`${color}20`)
            .child(icon("layers", color)),
        )
        .child(
          v_flex()
            .flex_1()
            .min_w(0)
            .gap(2)
            .child(div().truncate().font_semibold().text_color(color).child(title))
            .child(caption(suggested ? `Base branch · ${subtitle}` : `Stack #${banner.number} · ${subtitle}`, t.muted)),
        )
        .child(caption(tag, color).flex_none().font_medium())
        .child(icon("chevron-right", color)),
    );
}

function layer(line: Element, item: PullRow, t: Theme, bounded: boolean) {
  const { position, current, trunk } = item;
  const rail = () => div().absolute().left(18).w(2).bg(`${t.accent}55`);
  const node = h_flex()
    .size(24)
    .flex_none()
    .rounded(12)
    .items_center()
    .justify_center()
    .bg(current ? t.accent : t.raised)
    .border_1()
    .border_color(current ? t.accent : t.border)
    .font_semibold()
    .text_size(12)
    .text_color(current ? t.canvas : t.accent)
    .child(trunk ? icon("git-branch", t.muted) : String(position));
  line.relative().pl(7).pr(5).py(4);
  if (item.above) {
    line.child(rail().top(-3).bottom_1_2());
  }
  if (item.below) {
    line.child(rail().top_1_2().bottom(0));
  }
  if (trunk) {
    return line.child(
      h_flex()
        .items_center()
        .gap(9)
        .child(node)
        .child(div().flex_1().min_w(0).font_medium().truncate().child(trunk))
        .child(caption("Base branch", t.muted).flex_none()),
    );
  }
  const card = summary(
    v_flex().min_w(0).flex_1().px(10).rounded(7),
    {
      ...item,
      number: item.pr?.number ?? item.number,
      tag: item.proposed ? (current ? "Viewing · New" : "Proposed") : current ? "Viewing" : (item.tag ?? ""),
    },
    t,
    !!item.number,
    bounded,
  ).bg(current ? `${t.accent}10` : t.canvas);
  if (current || item.proposed) {
    card.border_color(t.accent);
  }
  return line.child(h_flex().gap(9).child(node).child(card));
}

export function paintRow(line: Element, item: PullRow, t: Theme, bounded = false) {
  const { file, heading, title, subtitle, tag, text, banner: stack, status } = item;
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
          .child(icon(item.id === "method:queue" ? "clock" : "git-branch", t.ansi2))
          .child(div().flex_1().min_w(0).font_semibold().whitespace_normal().child(title))
          .child(icon("chevron-right", t.dim)),
      )
      .child(div().text_size(12).text_color(t.muted).whitespace_normal().child(subtitle));
  }
  if (stack && title && tag && subtitle) {
    return banner(line, { banner: stack, title, tag, subtitle }, t);
  }
  if (item.position || item.trunk) {
    return layer(line, item, t, bounded);
  }
  if (item.pr || item.number) {
    return summary(line, item, t, false, bounded);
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
  if (item.author) {
    const tint = item.reply ? t.ansi5 : t.accent;
    return line
      .gap(8)
      .py(10)
      .bg(t.canvas)
      .border_1()
      .border_color(t.border)
      .when(!!item.reply, (el) => el.ml(16))
      .child(
        h_flex()
          .items_center()
          .gap(7)
          .child(
            h_flex()
              .size(22)
              .flex_none()
              .items_center()
              .justify_center()
              .rounded(11)
              .bg(`${tint}24`)
              .text_color(tint)
              .font_semibold()
              .text_size(12)
              .child(item.author.slice(0, 1).toUpperCase()),
          )
          .child(div().flex_1().min_w(0).font_medium().truncate().child(`@${item.author}`))
          .when(!!tag, (el) => el.child(caption(tag ?? "", tag === "approved" ? t.ansi2 : t.muted))),
      )
      .when(!!text, (el) =>
        el.child(
          div()
            .whitespace_normal()
            .child(text ?? ""),
        ),
      );
  }
  if (item.text !== undefined) {
    return line
      .whitespace_normal()
      .text_color(item.id?.startsWith("body:") ? t.foreground : t.muted)
      .child(item.text);
  }
  const label = heading ?? title ?? "";
  const color = status ? { Passed: t.ansi2, Failed: t.ansi1, Pending: t.ansi3, Skipped: t.muted }[status] : t.accent;
  const glyph =
    item.collapsed !== undefined
      ? item.collapsed
        ? "chevron-right"
        : "chevron-down"
      : item.file
        ? "file-text"
        : item.status
          ? { Passed: "circle-check", Failed: "x", Pending: "clock", Skipped: "minus" }[item.status]
          : (
              {
                "Link a pull request": "plus",
                "Write a comment": "square-pen",
                Comments: "layers",
              } as Record<string, string | undefined>
            )[label];
  const badge = status ?? tag;
  if (item.heading) {
    line.pt(10).pb(3).text_size(13).font_semibold();
  }
  if (item.status) {
    line.py(4).text_size(12);
  }
  if (item.file?.patch) {
    line.border_1().border_color(t.border);
  }
  const body = h_flex().gap(7).items_center();
  if (glyph) {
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
  if (item.action && !file && !heading) {
    body.child(icon("chevron-right", t.dim));
  }
  line.tooltip(subtitle ? `${label} · ${subtitle}` : label).child(body);
  if (item.subtitle) {
    line.child(caption(item.subtitle, t.muted));
  }
  return line;
}
