import type { Theme } from "../../../frontend.js";
import type { Detail, GitHubStack, PullRow, Stack } from "../../../types/pulls.js";
import { mergeStatus } from "../github/client.js";
import { h_flex, v_flex } from "gpui-base";
import type { Color, Element } from "gpui-kit";
import { div, svg } from "gpui-kit";

export const prIcon = (name: "merged" | "discussion" | "diff" | "up", color: Color) =>
  svg(`mods/prs/${name}.svg`).size(14).flex_none().text_color(color);

export const icon = (name: string, color: Color) =>
  svg(`mods/workspace-chrome/${name}.svg`).size(14).flex_none().text_color(color);

export const caption = (text: string, color: Color) => div().text_size(11).text_color(color).truncate().child(text);

export function stackBadge(stack: GitHubStack, t: Theme, compact = false) {
  const position = `${stack.position}/${stack.size}`;
  return h_flex()
    .flex_none()
    .cursor_pointer()
    .items_center()
    .gap(4)
    .px(6)
    .py(3)
    .rounded(6)
    .bg(`${t.accent}18`)
    .text_color(t.accent)
    .hover((el) => el.bg(`${t.accent}33`))
    .tooltip(`View stack #${stack.number} · ${stack.position} of ${stack.size}`)
    .child(icon("layers", t.accent))
    .child(
      div()
        .text_size(12)
        .font_semibold()
        .child(compact ? position : `Stack #${stack.number} · ${position}`),
    )
    .child(icon("chevron-down", t.accent).size(12));
}

// Keep the opening list to two lines. Only secondary text shrinks
// between the PR number and status. The row tooltip has the full title.
export function pullContent(item: PullRow, pr: Detail, t: Theme, status: Element) {
  const title = div().font_semibold().truncate().line_height("16px").child(pr.title);
  const owner = item.owner && `Session · ${item.owner}`;
  const context = item.position
    ? owner || pr.headRefName
    : [pr.author?.login && `by ${pr.author.login}`, owner || item.tag].filter(Boolean).join(" · ");
  const meta = h_flex()
    .items_center()
    .gap(5)
    .h(15)
    .child(caption(`#${pr.number}`, t.muted).flex_none())
    .child(
      caption(context, item.owner ? t.accent : t.muted)
        .flex_1()
        .min_w(0)
        .text_ellipsis_middle()
        .tooltip(context),
    );
  if (item.count) {
    meta.child(caption(`${item.count} local`, t.accent).flex_none());
  }
  if (!item.position && pr.comments) {
    meta.child(
      h_flex()
        .flex_none()
        .items_center()
        .gap(3)
        .child(prIcon("discussion", t.muted).size(12))
        .child(caption(String(pr.comments), t.muted)),
    );
  }
  return v_flex().flex_1().min_w(0).child(title).child(meta.child(status));
}

export function banner(line: Element, stack: Stack, item: PullRow, t: Theme) {
  const confirmed = stack.number && !stack.proposed;
  return line
    .py(5)
    .px(8)
    .tooltip(`${item.title} · ${stack.base}`)
    .child(
      h_flex()
        .gap(6)
        .items_center()
        .text_size(12)
        .child(icon("layers", t.accent))
        .child(
          div()
            .font_semibold()
            .child(confirmed ? `Stack #${stack.number}` : "Preview stack"),
        )
        .child(caption(item.tag ?? "", t.muted).flex_none())
        .child(
          caption(confirmed ? `→ ${stack.base}` : stack.base, confirmed ? t.muted : t.accent)
            .text_ellipsis_middle()
            .flex_1()
            .min_w(0)
            .when(!confirmed, (el) => el.text_right()),
        )
        .when(!!confirmed, (el) => el.child(caption("Actions", t.accent).flex_none().font_semibold()))
        .child(icon(confirmed ? "chevron-down" : "chevron-right", t.muted)),
    );
}

export function mapTitle(line: Element, item: PullRow, state: NonNullable<PullRow["mapHeader"]>, t: Theme) {
  const color = state.ready ? t.ansi2 : t.muted;
  return line
    .py(9)
    .gap(9)
    .bg(t.raised)
    .border_1()
    .border_color(state.ready ? `${color}72` : t.border)
    .rounded_b(item.collapsed ? 7 : 0)
    .child(
      h_flex()
        .gap(8)
        .items_start()
        .child(h_flex().size(24).items_center().justify_center().rounded(12).bg(color).child(icon("layers", t.canvas)))
        .child(
          v_flex()
            .min_w(0)
            .flex_1()
            .gap(3)
            .child(
              div()
                .font_semibold()
                .whitespace_normal()
                .child(state.ready ? "Able to merge as a stack" : "Stack status"),
            )
            .child(div().text_size(12).text_color(t.muted).whitespace_normal().child(state.message)),
        )
        .when(item.collapsed !== undefined, (el) =>
          el.child(item.collapsed ? icon("chevron-down", t.muted) : prIcon("up", t.muted)),
        ),
    );
}

// The rail runs only through adjacent, known positions. Keep the current
// layer's blue marker distinct from keyboard focus and the readiness badge.
export function layer(line: Element, item: PullRow, t: Theme, bounded: boolean) {
  const { current, trunk, pr } = item;
  const status = pr && mergeStatus(pr, item.activity);
  const color = status?.color === "ansi5" ? "#bc8cff" : status ? t[status.color] : t.muted;
  const badge = item.proposed ? "Proposed" : status?.label === "Mergeable" ? "Ready" : (status?.label ?? "Open");
  const rail = () => div().absolute().left(16).w(2).bg(`${color}70`);
  line
    .relative()
    .pl(10)
    .pr(6)
    .py(item.map ? 7 : 4)
    .gap(0)
    .rounded(0)
    .when(!!item.map, (el) => el.bg(t.canvas).border_l(1).border_r(1).border_color(t.border))
    .when(!!item.mapLabel, (el) =>
      el.child(
        caption(item.mapLabel ?? "", t.muted)
          .pb(8)
          .font_semibold(),
      ),
    )
    .when(!!current, (el) =>
      el.child(
        div()
          .absolute()
          .left(0)
          .top(item.mapLabel ? 32 : 10)
          .bottom(10)
          .w(3)
          .rounded(2)
          .bg("#4493f8"),
      ),
    );
  if (item.above) {
    line.child(
      rail()
        .top(-3)
        .h(item.map ? 10 : 7),
    );
  }
  if (item.below) {
    line.child(
      rail()
        .top(item.mapLabel ? 49 : item.map ? 25 : 22)
        .bottom(-3),
    );
  }
  if (trunk) {
    return line.child(
      h_flex()
        .gap(8)
        .items_center()
        .child(div().size(9).ml(3).mr(2).rounded(5).border_1().border_color(t.muted))
        .child(caption(trunk, t.accent).bg(`${t.accent}18`).px(5).py(2).rounded(4).text_ellipsis_middle()),
    );
  }
  if (!pr) {
    return line;
  }
  const glyph =
    badge === "Ready" && !item.compact
      ? div().size(12).rounded(6).bg(color).child(icon("check", t.canvas).size(12))
      : badge === "Merged"
        ? prIcon("merged", color)
        : icon("prs", color);
  line.tooltip(`#${pr.number}  ${pr.title} · ${item.position} · ${status?.reason ?? ""}`);
  if (!item.map) {
    const pill = caption(badge, color).flex_none().bg(`${color}18`).px(6).rounded(10).font_medium();
    return line.child(
      h_flex()
        .gap(8)
        .items_start()
        .child(div().mt(3).w(14).child(glyph))
        .child(pullContent(item, pr, t, pill)),
    );
  }
  const title = div().font_semibold().whitespace_normal().line_height("17px").child(pr.title);
  if (bounded) {
    title.max_h(34).overflow_hidden();
  }
  return line.child(
    h_flex()
      .gap(8)
      .items_start()
      .when(!!current, (el) => el.bg(t.raised).rounded(6).mx(-5).my(-5).p(5))
      .child(div().mt(3).w(14).child(glyph))
      .child(
        v_flex()
          .flex_1()
          .min_w(0)
          .gap(3)
          .child(title)
          .child(caption(`#${pr.number} · ${pr.headRefName}`, t.muted).text_ellipsis_middle()),
      )
      .when(!item.compact, (el) =>
        el.child(
          v_flex()
            .gap(3)
            .items_end()
            .child(caption(badge, color).bg(`${color}18`).px(6).py(1).rounded(10).font_medium())
            .when(!!item.count, (el) => el.child(caption(`${item.count} local`, t.accent))),
        ),
      ),
  );
}
