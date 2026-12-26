// The keybind list (Herdr's prefix+?), grouped, filterable by typing.
// Combine the active native shortcuts and the current Whistle commands.

import type { Context, AsyncContext } from "gpui-kit";
import type { Theme } from "../../frontend.js";
import type { ShortcutGroup } from "../../types/whistle.js";
import { View, div } from "gpui-kit";
import {
  DialogKeys,
  dialogHints,
  dialogLabel,
  dialogBorder,
  dialogOutline,
  listIndex,
  listMotion,
} from "./dialog-keys.js";
import { v_flex, h_flex, InputState, Input, VirtualListScrollHandle, v_virtual_list, Scrollbar } from "gpui-base";
import { appHome, keys, props, closeOverlay, theme, window } from "herdr";
import { desktopBinding, keyLabel, keyName } from "./keynames.js";

const GROUPS: Array<[string, RegExp]> = [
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
  const lowerAscii = (text: string) => text.replaceAll(/[A-Z]/g, (letter) => letter.toLowerCase());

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
          if (/^[A-Z]$/.test(part)) {
            held.add("shift");
          }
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
        if (key === undefined) {
          return stroke;
        }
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
  if (action.startsWith("send:")) {
    return "type " + JSON.stringify(action.slice(5));
  }
  if (action === "app.undo") {
    return "Undo the latest available action";
  }
  if (action === "app.history") {
    return "Show action history";
  }
  if (action === "nix-whistle.mode:whistle") {
    return "Enter Whistle or leave Resize";
  }
  const [name, arg] = action.split(":");
  const words = name.replaceAll(/[._]/g, " ");
  return arg ? `${words} ${arg}` : words;
}

type Line = { id: string; item: string | ShortcutGroup["rows"][number] };

function shortcutLine(k: Line["item"], t: Theme, guide: boolean, selected: boolean) {
  return (
    typeof k === "string"
      ? div()
          .h(28)
          .pt(8)
          .px(8)
          .pb(2)
          .truncate()
          .text_size(11.5)
          .font_semibold()
          .text_color(k.startsWith("Here  ·") ? t.accent : t.muted)
          .child(k)
      : h_flex()
          .h(32)
          .px(8)
          .rounded(7)
          .items_center()
          .child(
            div()
              .w(guide ? 145 : 190)
              .min_w(0)
              .truncate()
              .text_color(t.accent)
              .tooltip(k.shortcut)
              .child(k.shortcut),
          )
          .child(div().flex_1().min_w(0).truncate().text_color(t.foreground).tooltip(k.label).child(k.label))
  )
    .flex_none()
    .w_full()
    .when(selected, (el) => dialogOutline(el.bg(t.selected)));
}

export default class Help extends View {
  declare guide?: Array<ShortcutGroup>;
  declare guideKeys: Array<string>;
  declare filter: string;
  declare input: InputState;
  declare at: number;
  declare scroll: VirtualListScrollHandle;
  declare copied?: boolean;
  declare keys: DialogKeys;

  init(_props: unknown, cx: AsyncContext) {
    this.guide = props()?.whistleGuide;
    this.guideKeys = props()?.guideKeys ?? ["?"];
    this.filter = "";
    const filter = [dialogLabel("filter"), dialogLabel("edit")].filter(Boolean).join(" or ");
    this.input = InputState.new({
      placeholder: this.guide && filter ? `Press ${filter} to find a key, action or view` : "Type to filter…",
    });
    this.input.on("change", (_e, cx) => {
      this.filter = this.input.value();
      this.at = 0;
      this.scroll.scroll_to_item(0);
      cx.notify();
    });
    this.at = 0;
    this.scroll = VirtualListScrollHandle.new();
    this.keys = new DialogKeys(cx, "filter", { filter: this.input });
    if (this.guide) {
      this.keys.move("filter", cx);
    } else {
      this.input.focus();
      this.keys.autofocus(cx);
    }
  }

  render(cx: Context) {
    const t = theme();
    const f = this.filter.toLowerCase();
    const file = props()?.clientFile === "keybindings.json" ? "keybindings.json" : "keybindings.toml";
    const mac = window()?.platform === "macos";
    const bindings = keys();
    const widgets = new Map<string, Map<string, Array<string>>>();
    for (const binding of bindings) {
      if (!binding.section.startsWith("widgets.")) {
        continue;
      }
      const name = binding.section.slice("widgets.".length).replaceAll("-", " ");
      const group = widgets.get(name) ?? new Map<string, Array<string>>();
      const keys = group.get(binding.action) ?? [];
      keys.push(binding.keys);
      group.set(binding.action, keys);
      widgets.set(name, group);
    }
    const controls = [...widgets].map(([name, group]) => ({
      title: name === "input" ? "Text fields · TYPE" : "Controls · " + name,
      rows: [...group].map(([label, aliases]) => ({
        shortcut: aliases.map((stroke) => formatShortcut(stroke, mac)).join(" / "),
        label: (label[0].toUpperCase() + label.slice(1)).replaceAll("-", " "),
        keys: aliases.join(" "),
      })),
    }));
    const all = bindings
      .filter(
        (k) =>
          !k.section.startsWith("widgets.") &&
          (!this.guide || (k.section !== "dialog" && k.section !== "browser" && !desktopBinding(k))),
      )
      .map((k) => ({ ...k, shortcut: formatShortcut(k.keys, mac) }));
    const seen = new Set();
    const groups = GROUPS.map(([name, re]) => {
      const rows = all
        .filter((k) => !seen.has(k) && re.test(k.action) && (seen.add(k) || true))
        .map((k) => ({
          shortcut: k.shortcut + (k.section !== "global" ? `  (${k.section})` : ""),
          label: label(k.action),
          keys: k.keys,
        }));
      return { title: name, rows };
    });
    // Index within the unfiltered group so a search keeps each row's identity.
    const lines = [...(this.guide ?? []), ...groups, ...controls].flatMap<Line>((g, group) => {
      const found = g.rows.flatMap((k, row) =>
        !f ||
        [g.title, k.shortcut, k.label, "keys" in k ? k.keys : ""].some((value) =>
          String(value).toLowerCase().includes(f),
        )
          ? [{ id: `${group}-${row}`, item: k }]
          : [],
      );
      const here = "here" in g && g.here;
      return found.length ? [{ id: String(group), item: (here ? "Here  ·  " : "") + g.title }, ...found] : [];
    });
    // Headers label groups. Keep the keyboard outline on an actual shortcut.
    const choices = lines.flatMap((line, i) => (typeof line.item === "string" ? [] : [i]));
    this.at = Math.max(0, Math.min(this.at, choices.length - 1));
    const body = this.keys
      .bind(v_flex().id("help"), (key, cx, event) => {
        if (this.keys.typing) {
          return;
        }
        if (this.guide && event && !event.is_held && this.guideKeys.includes(keyName(event))) {
          closeOverlay(props().overlay);
          cx.stop_propagation();
          return;
        }
        if (this.guide && key === "/") {
          this.input.focus();
          cx.stop_propagation();
          return;
        }
        const jump = key === "pageup" ? -1 : key === "pagedown" ? 1 : 0;
        if (!jump && !listMotion(key)) {
          return;
        }
        const previous = this.at;
        this.at = listIndex(
          this.at + jump * Math.max(1, Math.floor(this.scroll.viewport_size().height / 34)),
          key,
          choices.length,
        );
        const line = choices[this.at];
        if (line !== undefined) {
          this.scroll.scroll_to_item(
            this.at <= previous && typeof lines[line - 1]?.item === "string" ? line - 1 : line,
          );
        }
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
          .gap(8)
          .child(
            div()
              .flex_1()
              .min_w(0)
              .truncate()
              .text_size(15)
              .font_semibold()
              .text_color(t.foreground)
              .child(this.guide ? "Whistle shortcuts" : "Keybinds"),
          )
          .when(!!this.guide, (el) =>
            el.child(
              div()
                .id("help-copy-path")
                .px(7)
                .py(3)
                .rounded(5)
                .min_w(0)
                .truncate()
                .text_size(11)
                .text_color(t.muted)
                .tooltip(`Copy ${appHome()}/${file} · Save edits to reload`)
                .cursor_pointer()
                .hover((s) => s.bg(t.hover).text_color(t.foreground))
                .on_click((_e, cx) => {
                  cx.write_to_clipboard(`${appHome()}/${file}`);
                  this.copied = true;
                  cx.notify();
                })
                .child(file + (this.copied ? " · Copied" : " · Copy path")),
            ),
          )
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
              .child(dialogLabel("cancel") || "Close"),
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
        !lines.length
          ? div().flex_1().py(12).text_color(t.muted).child("No matching shortcuts")
          : div()
              .flex_1()
              .relative()
              .min_h(0)
              .child(
                v_virtual_list(
                  "help-keys",
                  lines.length,
                  lines.map(({ item }) => (typeof item === "string" ? 30 : 34)),
                  (i) => lines[i].id,
                  (range) =>
                    lines
                      .slice(range.start, range.end)
                      .map(({ item: k }, i) =>
                        shortcutLine(k, t, !!this.guide, !this.keys.typing && choices[this.at] === range.start + i),
                      ),
                )
                  .size_full()
                  .track_scroll(this.scroll),
              )
              .child(Scrollbar.vertical("help-keys").absolute().inset_0()),
      );
    const close = [
      !this.keys.typing && this.guide && this.guideKeys[0] && keyLabel(this.guideKeys[0]),
      dialogLabel("cancel"),
    ]
      .filter(Boolean)
      .join(" or ");
    const filterKey = this.guide && dialogLabel("filter") ? "filter" : "edit";
    return this.keys.frame(body, {
      fill: true,
      label: [!this.keys.typing && dialogHints(["vertical", "Move"], [filterKey, "Filter"]), close && close + "  Close"]
        .filter(Boolean)
        .join(" · "),
    });
  }
}
