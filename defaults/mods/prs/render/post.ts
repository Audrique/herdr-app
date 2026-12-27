import type { Theme } from "../../../frontend.js";
import type { Post, PullRow } from "../../../types/pulls.js";
import { TextView, h_flex, v_flex } from "gpui-base";
import type { Element } from "gpui-kit";
import { div } from "gpui-kit";

export function markdown(id: string, document: string) {
  return TextView.markdown(`pr-body:${id}`, document)
    .raw_html(false)
    .markdown_images(false)
    .selectable(true)
    .scrollable(false)
    .w_full()
    .min_w(0);
}

function verb(post: Post) {
  switch (post.review) {
    case "APPROVED":
      return "approved";
    case "CHANGES_REQUESTED":
      return "requested changes";
    case "DISMISSED":
      return "review dismissed";
    case "COMMENTED":
      return "reviewed";
    default:
      return "commented";
  }
}

function when(value: string) {
  const date = new Date(value);
  if (!Number.isFinite(date.getTime())) {
    return "";
  }
  const elapsed = Math.max(0, Date.now() - date.getTime());
  if (elapsed < 60_000) {
    return "now";
  }
  if (elapsed < 86_400_000) {
    return elapsed < 3_600_000 ? `${Math.floor(elapsed / 60_000)}m ago` : `${Math.floor(elapsed / 3_600_000)}h ago`;
  }
  const month = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][
    date.getUTCMonth()
  ];
  return `on ${month} ${date.getUTCDate()}${date.getUTCFullYear() === new Date().getUTCFullYear() ? "" : `, ${date.getUTCFullYear()}`}`;
}

export function paintPost(line: Element, post: Post, row: PullRow, t: Theme) {
  const login = post.author?.login ?? "ghost";
  const opening = row.id === "body";
  const event = post.review && !post.body.trim();
  const color = post.review === "APPROVED" ? t.ansi2 : post.review === "CHANGES_REQUESTED" ? t.ansi1 : t.accent;
  const header = h_flex()
    .gap_x(6)
    .gap_y(2)
    .items_center()
    .px(10)
    .py(7)
    .text_size(12)
    .flex_wrap()
    .when(!event, (el) =>
      el
        .bg(opening ? `${t.accent}12` : t.raised)
        .rounded_t(6)
        .border_b(1)
        .border_color(opening ? `${t.accent}55` : t.border),
    )
    .child(
      div()
        .size(18)
        .rounded(9)
        .bg(`${color}24`)
        .text_color(color)
        .text_center()
        .line_height("18px")
        .font_semibold()
        .child(post.review === "APPROVED" ? "✓" : login.slice(0, 1).toUpperCase()),
    )
    .child(div().min_w(0).font_semibold().truncate().child(login))
    .child(
      div()
        .text_color(post.review ? color : t.muted)
        .child(row.reply ? "replied" : verb(post)),
    )
    .when(!!post.createdAt, (el) =>
      el.child(div().text_color(t.muted).tooltip(post.createdAt).child(when(post.createdAt))),
    );
  line
    .p(0)
    .gap(0)
    .min_w(0)
    .mt(row.reply ? 0 : 5)
    .when(!!row.reply, (el) => el.ml(12));
  if (event) {
    return line.child(header);
  }
  return line
    .border_1()
    .border_color(opening ? `${t.accent}55` : t.border)
    .child(header)
    .child(
      v_flex()
        .min_w(0)
        .px(12)
        .py(10)
        .child(
          post.body
            ? markdown(row.id ?? post.id, post.body)
            : div()
                .text_color(t.muted)
                .italic()
                .child(opening ? "No description provided." : "No comment provided."),
        ),
    );
}
