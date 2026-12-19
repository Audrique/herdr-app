import { div, svg } from "gpui-kit";
import { h_flex } from "gpui-base";

const icon = (name, color) => svg(`mods/workspace-chrome/${name}.svg`).size(14).flex_none().text_color(color);
const caption = (text, color) => div().text_size(11).text_color(color).truncate().child(text);

function stats(item, t) {
  return h_flex()
    .flex_none()
    .gap(5)
    .text_size(12)
    .font_medium()
    .child(div().text_color(t.ansi2).child(`+${item.additions}`))
    .child(div().text_color(t.ansi1).child(`−${item.deletions}`));
}

function summary(line, item, t) {
  const { pr, number, tag, count } = item;
  const state = !pr
    ? "View"
    : pr.state === "MERGED"
      ? "Merged"
      : pr.state === "CLOSED"
        ? "Closed"
        : pr.isDraft
          ? "Draft"
          : "Open";
  const color = { Open: t.ansi2, Closed: t.ansi1, Merged: t.ansi5, Draft: t.muted, View: t.accent }[state];
  line
    .gap(7)
    .py(10)
    .when(!!number, (el) => el.border_1().border_color(t.border))
    .child(
      h_flex()
        .gap(6)
        .items_center()
        .child(icon("prs", color))
        .child(div().font_semibold().text_color(color).text_size(12).child(state))
        .child(
          caption(`#${pr?.number ?? number}`, t.muted)
            .flex_1()
            .min_w(0),
        )
        .when(!!count, (el) => el.child(caption(`${count} local`, t.accent)))
        .child(caption(tag ?? pr?.updatedAt?.slice(0, 10) ?? "", t.muted)),
    );
  if (!pr) return line.child(caption("Open to load details", t.muted));
  return line
    .child(
      div()
        .font_semibold()
        .text_size(number ? 14 : 16)
        .whitespace_normal()
        .child(pr.title),
    )
    .child(
      h_flex()
        .gap(6)
        .items_center()
        .child(icon("git-branch", t.muted))
        .child(caption(pr.headRefName, t.accent).min_w(0).text_ellipsis_middle())
        .child(caption("→", t.muted).flex_none())
        .child(caption(pr.baseRefName, t.accent).min_w(0)),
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

export function paintRow(line, item, t) {
  if (item.pr || item.number) return summary(line, item, t);
  if (item.text !== undefined) return line.whitespace_normal().text_color(t.muted).child(item.text);
  const title = item.heading ?? item.title;
  const color = { Passed: t.ansi2, Failed: t.ansi1, Pending: t.ansi3, Skipped: t.muted }[item.status];
  const glyph = item.file
    ? "file-text"
    : item.status
      ? { Passed: "circle-check", Failed: "x", Pending: "clock", Skipped: "minus" }[item.status]
      : {
          "Link a pull request": "plus",
          "Write a comment": "square-pen",
          "Load pull requests": "prs",
          Comments: "layers",
        }[item.title];
  const tag = item.status ?? item.tag;
  if (item.heading) line.pt(11).pb(3).text_size(12).font_semibold();
  if (item.status) line.py(4).text_size(12);
  if (item.reply) line.ml(12).border_l(2).border_color(t.border);
  line.tooltip(title).child(
    h_flex()
      .gap(7)
      .items_center()
      .when(!!glyph, (el) => el.child(icon(glyph, color ?? t.accent)))
      .child(
        div()
          .flex_1()
          .min_w(0)
          .truncate()
          .when(!!item.file, (el) => el.text_ellipsis_middle())
          .child(title),
      )
      .when(!!item.file, (el) => el.child(stats(item.file, t)))
      .when(!!tag, (el) => el.child(caption(tag, color ?? t.accent).flex_none()))
      .when(!!item.action && !item.file, (el) => el.child(icon("chevron-right", t.dim))),
  );
  if (item.subtitle) line.child(caption(item.subtitle, t.muted));
  return line;
}
