import type { Theme } from "../../../../frontend.js";
import { matches } from "../../github/client.js";
import type { PageOf } from "../../pages/navigation.js";
import { fieldOutline } from "../../shared/input/field-outline.js";
import { VISUAL_ACCENT, VISUAL_BACKGROUND, VISUAL_SECONDARY, visualLines } from "../../shared/input/visual-lines.js";
import type { PanelControls } from "../controls.js";
import { patchHeight, patchMetrics } from "./geometry.js";
import { Scrollbar, h_flex, v_flex, v_virtual_list } from "gpui-base";
import type { Color, Context } from "gpui-kit";
import { div } from "gpui-kit";
import { settings } from "herdr";

export function renderPatch(
  panel: PanelControls,
  page: PageOf<"diff">,
  t: Theme,
  preview?: ReturnType<typeof visualLines>,
) {
  const { size, gutterWidth, max } = patchMetrics(page, panel.patchWidth);
  const mono = settings().font_family ?? "JetBrains Mono";
  const selected = !preview && panel.nav.inside && !page.control && page.browsing === undefined ? page.at : -1;
  const selection = preview ?? (page.visual === undefined ? null : visualLines(page.visual, page.at));
  const cursorColor = selection ? VISUAL_ACCENT : t.accent;
  const mark = fieldOutline("prs", true, selection ? VISUAL_ACCENT : undefined);
  const notes = new Set(
    panel.session.review
      .drafts(page.pr.number)
      .flatMap(({ anchor }) =>
        anchor && anchor.path === page.file.filename && matches(anchor, page.pr)
          ? [`${anchor.side}:${anchor.line}`]
          : [],
      ),
  );
  const height = patchHeight();
  const offset = Math.min(page.pan, max);
  const gutter = (value: number | string | null | undefined, color: Color | null) =>
    div()
      .w(gutterWidth)
      .flex_none()
      .text_size(size - 1)
      .text_right()
      .text_color(color ?? t.muted)
      .child(String(value ?? ""));
  const list = v_virtual_list("pr-lines", page.rows.length, height, String, (range) =>
    page.rows.slice(range.start, range.end).map((r, i) => {
      const index = range.start + i;
      const current = index === selected;
      const { text, anchor, threads, oldLine, newLine, emphasis } = r;
      const sign = anchor ? text[0] : "";
      const color = sign === "+" ? t.ansi2 : sign === "-" ? t.ansi1 : null;
      const highlighted = anchor && selection?.includes(index);
      const line = h_flex()
        .h(height)
        .px(5)
        .gap(5)
        .items_center()
        .font_family(mono)
        .text_size(size)
        .bg(color ? `${color}${current ? "45" : "20"}` : threads ? t.raised : anchor ? t.canvas : `${t.accent}14`)
        .border_l(3)
        .border_color(current ? t.accent : (color ?? t.canvas))
        .when(current && !color, (el) => el.bg(`${t.accent}26`));
      if (highlighted) {
        line.bg(VISUAL_BACKGROUND).border_color(current ? VISUAL_ACCENT : VISUAL_SECONDARY);
      }
      if (!anchor) {
        const hunk = /^@@ (.*?) @@\s*(.*)/.exec(text);
        return line
          .when(!!threads, (el) => el.bg(`${t.accent}15`).border_color(t.accent).cursor_pointer().tooltip(text))
          .text_color(t.accent)
          .text_size(size - 1)
          .child(
            div()
              .flex_none()
              .child(threads ? "↳" : hunk ? "⋯" : ""),
          )
          .child(
            div()
              .flex_1()
              .truncate()
              .child(hunk?.[2] || (hunk ? `@@ ${hunk[1]} @@` : text)),
          )
          .when(!!hunk?.[2], (el) =>
            el.child(
              div()
                .text_color(t.muted)
                .child(hunk?.[1] ?? ""),
            ),
          );
      }
      // Pan only the text. Line numbers, +/- and the cursor stay visible.
      const code = h_flex().flex_none().whitespace_nowrap().ml(-offset).text_color(t.foreground);
      for (const [part, value] of (emphasis ?? [text.slice(1)]).entries()) {
        if (!value) {
          continue;
        }
        code.child(
          div()
            .flex_none()
            .when(part === 1 && !highlighted, (el) => (color ? el.bg(`${color}55`) : el))
            .child(value.replaceAll("\t", "    ")),
        );
      }
      line
        .child(gutter(oldLine, current ? cursorColor : color))
        .child(gutter(newLine, current ? cursorColor : color))
        .child(
          div()
            .flex_none()
            .w(10)
            .text_color(color ?? t.muted)
            .child(sign),
        )
        .child(h_flex().flex_1().min_w(0).overflow_hidden().child(code))
        .when(notes.has(`LEFT:${oldLine}`) || notes.has(`RIGHT:${newLine}`), (el) =>
          el.child(div().flex_none().text_size(10).text_color(VISUAL_ACCENT).child("Draft")),
        );
      return highlighted && !preview ? mark(line, current, 0, VISUAL_SECONDARY) : line;
    }),
  )
    .size_full()
    .track_scroll(panel.lines)
    .on_item_click((id, cx) => panel.pick(page, Number(id), cx));
  return mark(
    v_flex()
      .id("pr-patch")
      .flex_1()
      .min_h(0)
      .min_w(0)
      .m(6)
      .on_size_change(({ width }, cx) => {
        const logical = width / settings().zoom;
        if (!panel.current(page) || panel.patchWidth === logical) {
          return;
        }
        panel.patchWidth = logical;
        panel.pan(page, page.pan, cx);
      })
      .on_scroll_wheel((e, cx) => {
        const delta = e.delta.x || (e.modifiers.shift ? e.delta.y : 0);
        if (delta) {
          panel.pan(page, offset - delta / settings().zoom, cx);
        }
      })
      .child(div().flex_1().min_h(0).relative().child(list).child(Scrollbar.vertical("pr-lines").absolute().inset_0()))
      .when(max > 0, (el) => {
        const width = Math.max(25, panel.patchWidth ?? 300);
        const track = width - Math.max(24, (width * width) / (width + max));
        const seek = (x: number, cx: Context) =>
          panel.pan(page, ((x / settings().zoom - (width - track) / 2) / track) * max, cx);
        return el.child(
          div()
            .id("pr-pan")
            .h(8)
            .flex_none()
            .relative()
            .cursor_pointer()
            .on_mouse_down("left", (e, cx) => e.local_position && seek(e.local_position.x, cx))
            .on_mouse_move((e, cx) => {
              if (e.pressed_button === "left") {
                seek(e.local_position.x, cx);
              }
            })
            .child(
              div()
                .absolute()
                .left((track * offset) / max)
                .w(width - track)
                .h(5)
                .rounded(3)
                .bg(t.dim),
            ),
        );
      }),
    selected >= 0,
    6,
  );
}
