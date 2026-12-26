// Render the same read-only Brief in Scheduled Tasks and Artifacts. All
// strings are plain GPUI text. In particular, evidence cannot load an image.
import { div } from "gpui-kit";
import { h_flex, v_flex } from "gpui-base";
import type { Theme } from "../../frontend.js";
import type { Brief, BriefSummary, Measure } from "../../types/artifacts.js";
import { stamp } from "./calendar.js";

export function summaryLine(t: Theme, item: BriefSummary) {
  return v_flex()
    .gap(4)
    .child(
      h_flex()
        .gap(8)
        .items_center()
        .child(div().min_w(0).flex_1().truncate().text_size(11.5).text_color(t.accent).child(item.task))
        .child(div().flex_none().text_size(11.5).text_color(t.muted).child(stamp(item.time))),
    )
    .child(div().truncate().font_semibold().text_size(14).child(item.title))
    .child(div().truncate().text_color(t.muted).child(item.conclusion));
}

function amount(m: Measure, n = m.value) {
  const symbol = ({ EUR: "€", USD: "$", GBP: "£" } as Record<string, string>)[m.unit];
  const value = String(Math.abs(n));
  const sign = n < 0 ? "−" : "";
  if (typeof symbol === "string") {
    return sign + symbol + value;
  }
  return sign + value + (m.unit === "count" ? "" : m.unit === "%" ? "%" : " " + m.unit);
}

// The reader subtracts two observations. A move from 60% to 72% is
// 12 percentage points, even though the relative change is 20%.
function difference(m: Measure, delta: number) {
  const points = Math.abs(delta) === 1 ? "percentage point" : "percentage points";
  const unit = m.unit === "%" || m.unit === "percent" ? points : m.unit;
  return (delta > 0 ? "+" : "") + amount({ ...m, unit }, delta);
}

function measurement(t: Theme, m: Measure, delta?: number) {
  const heading = h_flex()
    .flex_wrap()
    .gap(6)
    .text_size(12)
    .text_color(t.muted)
    .child(div().flex_1().min_w(0).child(m.label));
  if (m.target !== undefined) {
    heading.child(div().child("Target " + amount(m, m.target)));
  }
  const value = h_flex()
    .flex_wrap()
    .items_center()
    .gap(10)
    .child(div().text_size(25).font_semibold().child(amount(m)));
  if (delta !== undefined) {
    value.child(
      div()
        .bg(t.raised)
        .rounded(5)
        .px(7)
        .py(3)
        .text_size(12)
        .text_color(t.accent)
        .child(difference(m, delta) + " vs prior Brief"),
    );
  }
  return v_flex().bg(t.popover).border_1().border_color(t.border).rounded(8).p(12).gap(4).child(heading).child(value);
}

function label(t: Theme, text: string) {
  return div().text_size(12).font_semibold().text_color(t.accent).child(text);
}

// Keep individual rows small enough for Whistle to reveal them in a narrow
// or stacked panel. The previous row remains stable when new reports arrive.
export function briefRows(b: Brief) {
  const rows = [
    {
      id: "title",
      draw: (t: Theme) =>
        v_flex()
          .gap(5)
          .child(
            div()
              .text_size(11.5)
              .text_color(t.muted)
              .child(b.task + "   ·   " + stamp(b.time)),
          )
          .child(div().font_semibold().text_size(20).child(b.title))
          .when(!!b.context, (el) => el.child(div().text_size(12).text_color(t.muted).child(b.context))),
    },
  ];
  const section = (id: string, title: string, text: string) => {
    const parts = text.match(/[\s\S]{1,360}(?:\s|$)|[\s\S]{1,360}/gu) ?? [];
    for (const [i, part] of parts.entries()) {
      rows.push({
        id: id + "-" + i,
        draw: (t: Theme) =>
          v_flex()
            .gap(6)
            .when(id === "next", (el) => el.bg(t.popover).rounded(7).p(10))
            .when(i === 0, (el) => el.child(label(t, title)))
            .child(
              div()
                .whitespace_normal()
                .when(id === "conclusion", (el) => el.font_medium().text_size(17))
                .child(part.trim()),
            ),
      });
    }
  };
  section("conclusion", "Conclusion", b.conclusion);
  const metric = b.metric;
  if (metric) {
    rows.push({ id: "measure", draw: (t: Theme) => measurement(t, metric, b.comparison) });
  }
  section("change", "What changed", b.change);
  const data = b.evidence;
  if (typeof data === "string") {
    section("evidence", "Evidence", data);
  } else if (
    data.columns.length <= 4 &&
    [data.columns, ...data.rows].every((row) => row.every((cell) => cell.length <= 12))
  ) {
    const line = (t: Theme, cells: Array<string>, header = false) =>
      h_flex()
        .gap(6)
        .px(7)
        .py(5)
        .when(header, (el) => el.bg(t.popover).text_color(t.muted).text_size(12))
        .when(!header, (el) => el.border_b(1).border_color(t.border))
        .children(
          cells.map((cell, index) =>
            div()
              .flex_1()
              .min_w(0)
              .whitespace_normal()
              .when(index === cells.length - 1, (el) => el.text_right().font_medium())
              .child(cell),
          ),
        );
    // Keep a small table together, but retain a navigable row for longer tables.
    rows.push({
      id: "evidence",
      draw: (t: Theme) =>
        v_flex()
          .gap(6)
          .child(label(t, "Evidence"))
          .child(
            v_flex()
              .child(line(t, data.columns, true))
              .children(data.rows.slice(0, 4).map((cells) => line(t, cells))),
          ),
    });
    for (const [i, cells] of data.rows.slice(4).entries()) {
      rows.push({ id: "evidence-" + i, draw: (t: Theme) => line(t, cells) });
    }
  } else {
    // A wide table would squeeze every column in the side panel.
    rows.push({ id: "evidence", draw: (t: Theme) => label(t, "Evidence") });
    for (const [i, cells] of data.rows.entries()) {
      rows.push({
        id: "evidence-" + i,
        draw: (t: Theme) =>
          v_flex()
            .gap(5)
            .border_b(1)
            .border_color(t.border)
            .pb(7)
            .children(
              cells.map((cell, index) =>
                h_flex()
                  .gap(8)
                  .child(div().flex_1().min_w(0).text_size(12).text_color(t.muted).child(data.columns[index]))
                  .child(div().flex_1().min_w(0).font_medium().child(cell)),
              ),
            ),
      });
    }
  }
  section("next", "Next check", b.next);
  rows.push({ id: "source", draw: (t: Theme) => div().text_color(t.muted).text_size(11).child(b.path) });
  return rows;
}
