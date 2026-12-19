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
  if (item.compact) return line.tooltip(pr.title).child(div().truncate().font_semibold().child(pr.title));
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
        .child(
          h_flex()
            .flex_none()
            .items_center()
            .gap(4)
            .px(7)
            .py(2)
            .rounded(10)
            .bg(`${color}1c`)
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
  if (item.code) {
    const tint = item.code[0] === "-" ? t.ansi1 : item.code[0] === "+" ? t.ansi2 : t.accent;
    return line
      .bg(`${tint}18`)
      .border_l(3)
      .border_color(tint)
      .font_family(item.mono)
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
      .when(item.reply, (el) => el.ml(16))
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
          .child(caption(item.tag, item.tag === "approved" ? t.ansi2 : t.muted)),
      )
      .when(!!item.text, (el) => el.child(div().whitespace_normal().child(item.text)));
  }
  if (item.text !== undefined)
    return line
      .whitespace_normal()
      .text_color(item.id?.startsWith("body:") ? t.foreground : t.muted)
      .child(item.text);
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
  if (item.heading) line.pt(10).pb(3).text_size(13).font_semibold();
  if (item.status) line.py(4).text_size(12);
  if (item.file && item.file.patch) line.border_1().border_color(t.border);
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
