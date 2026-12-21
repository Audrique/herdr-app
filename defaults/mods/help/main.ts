// The keybind list (Herdr's prefix+?), grouped, filterable by typing.
// Reads keys.json through keys(); edit keys.json to change any of them.

import type { Context, AsyncContext } from "gpui-kit";
import { View, div } from "gpui-kit";
import { DialogKeys, dialogBorder, dialogOutline, listIndex, listMotion } from "./dialog-keys.js";
import { v_flex, h_flex, InputState, Input, ScrollHandle } from "gpui-base";
import { keys, props, closeOverlay, theme, window } from "herdr";

const GROUPS: [string, RegExp][] = [
  ["spaces", /^space\./],
  ["tabs", /^tab\./],
  ["panes", /^pane\./],
  ["agents", /^agent\./],
  ["terminal", /^terminal\.|^send:/],
  ["window", /./],
];

function formatShortcut(keys: string | undefined, mac: boolean) {
  const labels: Record<string, string> = mac
    ? { control: "⌃", alt: "⌥", shift: "⇧", platform: "⌘", function: "Fn" }
    : { control: "Ctrl", alt: "Alt", shift: "⇧", platform: "Super", function: "Fn" };
  const modifier = new Map([
    ["ctrl", "control"],
    ["alt", "alt"],
    ["shift", "shift"],
    ["fn", "function"],
    ["cmd", "platform"],
    ["super", "platform"],
    ["win", "platform"],
    ["secondary", mac ? "platform" : "control"],
  ]);
  const keyLabels = new Map([
    ...Object.entries(labels),
    ["escape", "Esc"],
    ["pageup", "Page Up"],
    ["pagedown", "Page Down"],
  ]);
  const lowerAscii = (text: string) => text.replace(/[A-Z]/g, (letter) => letter.toLowerCase());

  return (keys ?? "")
    .split(/\p{White_Space}+/u)
    .filter(Boolean)
    .map((stroke) => {
      const parts = stroke.split("-");
      const held = new Set();
      let key: string | undefined;
      for (let i = 0; i < parts.length; i++) {
        const part = parts[i];
        const lower = lowerAscii(part);
        const mod = modifier.get(lower);
        if (mod) {
          held.add(mod);
        } else if (i === parts.length - 1) {
          if (/^[A-Z]$/.test(part)) held.add("shift");
          key = lower;
        } else if (parts[i + 1] === "" && stroke.endsWith("-")) {
          key = "-";
          break;
        } else if (parts[i + 1].length > 1 && parts[i + 1].startsWith(">")) {
          key = part;
          i++;
        } else {
          return stroke;
        }
      }
      // A modifier-only stroke presses the first held key in GPUI's priority order.
      if (key === undefined) {
        key = ["shift", "control", "alt", "platform", "function"].find((mod) => held.has(mod));
        if (key === undefined) return stroke;
        held.delete(key);
      }
      const first = [...key][0] ?? "";
      const label = keyLabels.get(key) ?? first.toUpperCase() + key.slice(first.length);
      return [
        ...Object.keys(labels)
          .filter((mod) => held.has(mod))
          .map((mod) => labels[mod]),
        label,
      ].join(mac ? "" : " ");
    })
    .join(", ");
}

function label(action: string) {
  if (action.startsWith("send:")) return "type " + JSON.stringify(action.slice(5));
  const [name, arg] = action.split(":");
  const words = name.replace(/[._]/g, " ");
  return arg ? `${words} ${arg}` : words;
}

export default class Help extends View {
  declare filter: string;
  declare input: InputState;
  declare at: number;
  declare scroll: ScrollHandle;
  declare keys: DialogKeys;

  init(_props: unknown, cx: AsyncContext) {
    this.filter = "";
    this.input = InputState.new({ placeholder: "Type to filter…" });
    this.input.on("change", (_e, cx) => {
      this.filter = this.input.value();
      this.at = 0;
      this.scroll.scroll_to_item(0);
      cx.notify();
    });
    this.at = 0;
    this.scroll = ScrollHandle.new();
    this.keys = new DialogKeys(cx, "filter", { filter: this.input });
    this.input.focus();
    this.keys.autofocus(cx);
  }

  render(cx: Context) {
    const t = theme();
    const f = this.filter.toLowerCase();
    const mac = window()?.platform === "macos";
    const all = keys()
      .map((k) => ({ ...k, shortcut: formatShortcut(k.keys, mac) }))
      .filter(
        (k) =>
          !f || k.keys.toLowerCase().includes(f) || k.shortcut.toLowerCase().includes(f) || label(k.action).includes(f),
      );
    const seen = new Set();
    const groups = GROUPS.map(([name, re]) => {
      const rows = all.filter((k) => !seen.has(k) && re.test(k.action) && (seen.add(k) || true));
      return [name, rows] as const;
    }).filter(([, rows]) => rows.length > 0);
    const lines = groups.flatMap(([name, rows]) => [name, ...rows]);
    const body = this.keys
      .bind(v_flex().id("help"), (key, cx) => {
        if (this.keys.typing || !listMotion(key)) return;
        this.at = listIndex(this.at, key, lines.length);
        this.scroll.scroll_to_item(this.at);
        cx.notify();
      })
      .size_full()
      .min_h(0)
      .p(18)
      .gap(14)
      .bg(t.popover)
      .text_size(12)
      .child(
        h_flex()
          .h(22)
          .items_center()
          .justify_between()
          .child(div().text_size(15).font_semibold().text_color(t.foreground).child("Keybinds"))
          .child(
            div()
              .id("help-esc")
              .px(6)
              .py(2)
              .rounded(5)
              .text_size(11)
              .text_color(t.dim)
              .cursor_pointer()
              .hover((s) => s.bg(t.hover).text_color(t.foreground))
              .on_click(() => closeOverlay(props().overlay))
              .child("Esc"),
          ),
      )
      .child(
        dialogBorder(
          Input.new(this.input)
            .h(36)
            .flex_none()
            .px(10)
            .rounded(9)
            .border_1()
            .border_color(t.accent)
            .bg(t.background)
            .text_size(12.8)
            .text_color(t.foreground),
          this.keys.typing,
          this.keys.typing || !lines.length,
        ),
      )
      .child(
        v_flex()
          .flex_1()
          .min_h(0)
          .overflow_y_scrollbar()
          .track_scroll(this.scroll)
          .py(2)
          .gap(2)
          .children(
            lines.map((k, i) =>
              (typeof k === "string"
                ? div().pt(8).text_size(11.5).font_medium().text_color(t.dim).child(k)
                : h_flex()
                    .h(32)
                    .px(8)
                    .rounded(7)
                    .items_center()
                    .child(
                      div()
                        .w(190)
                        .text_color(t.accent)
                        .child(k.shortcut + (k.section !== "global" ? `  (${k.section})` : "")),
                    )
                    .child(div().text_color(t.foreground).child(label(k.action)))
              )
                .flex_none()
                .when(!this.keys.typing && this.at === i, (el) => dialogOutline(el.bg(t.selected))),
            ),
          ),
      );
    return this.keys.frame(body, {
      fill: true,
      label: this.keys.typing ? "Esc  Close" : "j/k  Move · i  Filter · Esc  Close",
    });
  }
}
