// The frame's command palette: everything you can do, by name, with its key.
// Places (spaces, tabs) stay in the picker. Fuzzy: your letters in
// order, word starts and runs rank higher. Empty: recent first, then every
// group. Choices are entries of their own ("Layout: Zen"); commands that need
// a name ask for it. Mods add entries of their own with `palette` in their
// mod.json. Enter runs, ↑/↓ move, Esc closes.
// The app's own mod: rewritten from the binary on every start.

import type { AsyncContext, Element } from "gpui-kit";
import type { Theme } from "../../frontend.js";
import { DialogKeys, dialogOutline } from "./dialog-keys.js";
import { View, div, svg } from "gpui-kit";
import { v_flex, h_flex, InputState, Input } from "gpui-base";
import { exists, readdir, readFile } from "fs/promises";
import {
  appHome,
  commands,
  layouts,
  keys,
  run,
  theme,
  themes,
  settings,
  props,
  closeOverlay,
  openOverlay,
  shared,
  window as win,
} from "herdr";

type Command = ReturnType<typeof commands>[number];
type Args = Record<string, unknown>;
interface ModEntry {
  mod: string;
  command?: unknown;
  title?: unknown;
  group?: unknown;
  args?: Args;
  words?: unknown;
}
interface Entry {
  name: string;
  args: Args;
  group: string;
  title: string;
  words: string;
  id: string;
  modArgs?: Command["args"];
}
interface Row {
  e: Entry;
  head?: string;
  hits?: number[];
}

// The list keeps one height while you move: rows and group titles have fixed
// heights, and the window shows as many as fit in LIST_H.
// 10 rows: with the search line it fits the popup (at most 85% of the
// window) down to ~580 px windows at zoom 1.3.
const SHOWN = 10;
const ROW_H = 32;
const HEAD_H = 26;
const LIST_H = SHOWN * ROW_H;
const GROUPS = ["Recent", "Tab", "Pane", "Space", "Layout", "Terminal", "Agent", "Window", "Mod", "App"];

// The palette's names for commands: [command, args, group, title, keywords].
type Named = [string, Args, string, string, string];
const NAMED: Named[] = [
  ["tab.new", {}, "Tab", "New tab", "tab agent new task"],
  ["mod.open", { name: "picker" }, "Tab", "Go to session or tab…", "space switch jump find"],
  ["tab.rename", {}, "Tab", "Rename tab", "tab"],
  ["tab.close", {}, "Tab", "Close tab", "tab kill"],
  ["tab.next", {}, "Tab", "Next tab", "tab"],
  ["tab.prev", {}, "Tab", "Previous tab", "tab"],
  ["pane.split", { direction: "right" }, "Pane", "Split right", "vertical"],
  ["pane.split", { direction: "down" }, "Pane", "Split down", "horizontal"],
  ["pane.close", {}, "Pane", "Close pane", "kill"],
  ["pane.zoom", {}, "Pane", "Zoom pane", "maximize fullscreen"],
  ...["left", "right", "up", "down"].map(
    (d): Named => ["pane.go", { direction: d }, "Pane", `Focus pane ${d}`, "move go"],
  ),
  ...["left", "right", "up", "down"].map(
    (d): Named => ["pane.swap", { direction: d }, "Pane", `Swap pane ${d}`, "move"],
  ),
  ["space.new", {}, "Space", "New session", "workspace"],
  ["space.rename", {}, "Space", "Rename session", "workspace"],
  ["space.close", {}, "Space", "Close session", "workspace kill"],
  ["space.next", {}, "Space", "Next session", "workspace"],
  ["space.prev", {}, "Space", "Previous session", "workspace"],
  ["layout.switch", {}, "Layout", "Next layout", "look switch"],
  ["layout.reset", {}, "Layout", "Reset layout", "new version default restore herdr's"],
  ["layout.clone", {}, "Layout", "Duplicate layout", "clone copy customize"],
  ["mod.clone", {}, "Layout", "Duplicate mod", "clone copy customize"],
  ["terminal.open", {}, "Terminal", "New terminal", "shell"],
  ["terminal.copy", {}, "Terminal", "Copy", "clipboard"],
  ["terminal.paste", {}, "Terminal", "Paste", "clipboard"],
  ["agent.next", {}, "Agent", "Next agent", ""],
  ["agent.prev", {}, "Agent", "Previous agent", ""],
  ["window.minimize", {}, "Window", "Minimize window", ""],
  ["window.maximize", {}, "Window", "Maximize window", "restore"],
  ["window.close", {}, "Window", "Close window", "quit"],
  ["app.settings", {}, "App", "Settings", "preferences options config look font theme sound"],
  ["app.history", {}, "App", "Recent actions and undo", "history tab pane agent session"],
  ["app.recently_closed", {}, "App", "Recently Closed", "reopen restore tab pane session agent resume pi codex"],
  ["app.help", {}, "App", "Keys", "keybindings shortcuts help"],
  ["app.welcome", {}, "App", "Welcome", "intro start onboarding"],
  ["app.whats_new", {}, "App", "What's new", "release changes news update"],
  ["app.reset", {}, "App", "Reset to the default screen", "escape hatch broken restore"],
  ["app.zoom_in", {}, "App", "Zoom in", "bigger font size"],
  ["app.zoom_out", {}, "App", "Zoom out", "smaller font size"],
  ["app.zoom_reset", {}, "App", "Reset zoom", "font size"],
  ["app.quit", {}, "App", "Quit Herdr", "exit"],
];

// Commands that act on something you point at (ids, terminals): not for a list.
const HIDDEN = new Set([
  "space.move",
  "tab.move",
  "space.select",
  "tab.select",
  "pane.focus",
  "terminal.keep",
  "terminal.park",
  "terminal.kill",
  "terminal.show",
  "agent.focus",
  "layout.set",
  "layout.toggle",
  "layout.show",
  "layout.hide",
  "layout.resize",
  "layout.select",
  "mod.open",
  "overlay.close",
  "tab.settle",
  "tab.unsettle",
  "app.undo",
  "app.reopen",
  "app.forget_closed",
  "app.palette",
  "app.hide",
  "app.hide_others",
  "app.show_all",
  "app.theme",
  "app.settings",
]);

function titleOf(name: string) {
  const [noun, verb] = name.split(".");
  return {
    group: noun.charAt(0).toUpperCase() + noun.slice(1),
    title: `${verb.replace(/_/g, " ")} ${noun}`.replace(/^./, (c) => c.toUpperCase()),
  };
}

const isObject = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === "object" && !Array.isArray(v);

// The `palette` list of each mods/<name>/mod.json; unreadable ones are skipped.
export async function modPalettes(root: string) {
  const dir = `${root}/mods`;
  const found: ModEntry[] = [];
  let names: Set<string>;
  try {
    names = new Set((await readdir(dir)).filter((n) => !n.startsWith(".")).sort());
  } catch {
    return found;
  }
  for (const mod of names) {
    try {
      const list = JSON.parse(await readFile(`${dir}/${mod}/mod.json`, "utf8")).palette;
      if (!Array.isArray(list)) continue;
      for (const p of list) {
        if (!isObject(p)) continue;
        if (p.command === "mod.open") {
          const name = (p.args as Args | undefined)?.name;
          try {
            if (!names.has(name as string) || !(await exists(`${dir}/${name}/main.js`))) continue;
          } catch {
            continue;
          }
        }
        found.push({ ...p, mod });
      }
    } catch {}
  }
  return found;
}

const TARGET_ARGS = new Set(["id", "pane", "space", "terminal", "target"]);

// Check the manifest shape here; the command still checks its arguments and live targets.
function modEntry(p: ModEntry, known: Map<string, Command>) {
  if (typeof p.title !== "string" || !p.title.trim() || typeof p.command !== "string") return null;
  const args = p.args ?? {};
  if (!isObject(args)) return null;
  const c = known.get(p.command);
  if (c) {
    const names = c.args.map((a) => a.name);
    for (const [k, v] of Object.entries(args)) {
      if (!names.includes(k) || (TARGET_ARGS.has(k) && v != null && typeof v !== "string")) return null;
    }
    for (const { name, required } of c.args) {
      if (!required || (name === "name" && p.command.endsWith(".rename") && args.name == null)) continue;
      if (args[name] == null || (typeof args[name] === "string" && !args[name].trim())) return null;
    }
  } else {
    const at = p.command.indexOf(".");
    if (at < 1 || p.command.slice(0, at) !== p.mod || !p.command.slice(at + 1).trim() || Object.keys(args).length)
      return null;
  }
  const group = typeof p.group === "string" ? p.group.trim() : "";
  return {
    name: p.command,
    args,
    group: group && group !== "Recent" ? group : "Mod",
    title: p.title,
    words: `${typeof p.words === "string" ? p.words : ""} ${p.mod}`,
    modArgs: c?.args,
  };
}

function entryId(name: string, args: Record<string, unknown>) {
  return `${name}:${JSON.stringify(args, (_k, value) =>
    isObject(value)
      ? Object.fromEntries(
          Object.keys(value)
            .sort()
            .map((k) => [k, value[k]]),
        )
      : value,
  )}`;
}

// Every entry for the state we're in now.
function entries(mods: ModEntry[] = []) {
  const known = new Map(commands().map((c) => [c.name, c]));
  const mac = win()?.platform === "macos";
  const list = NAMED.filter(([n]) => known.has(n))
    .filter(([n]) => !(mac && n.startsWith("window.")))
    .map(([name, args, group, title, words]) => ({ name, args, group, title, words }));
  const shown = layouts();
  for (const l of shown) {
    const t = { main: "Herdr", terminals: "Terminals", win98: "Herdr 98" }[l] ?? l.charAt(0).toUpperCase() + l.slice(1);
    list.push({ name: "layout.switch", args: { name: l }, group: "Layout", title: `Layout: ${t}`, words: `look ${l}` });
  }
  // `app.theme` sets the half of its theme's lightness, so only the themes
  // that can show now are offered: dark ones in a dark window, light ones in a
  // light one. A theme named like a layout is that layout's own (as in Settings).
  const dark = Boolean(settings().dark);
  for (const { name, light } of themes()) {
    if (Boolean(light) === dark || (name !== shared("layout") && shown.includes(name))) continue;
    list.push({
      name: "app.theme",
      args: { name },
      group: "App",
      title: `Theme: ${name.replace(/-/g, " ")}`,
      words: "colors look",
    });
  }
  // Anything new in the app shows up too, until it gets a better name here.
  const named = new Set(NAMED.map(([n]) => n));
  for (const c of known.values()) {
    if (named.has(c.name) || HIDDEN.has(c.name) || c.args.some((a) => a.required && a.name !== "name")) continue;
    list.push({ name: c.name, args: {}, ...titleOf(c.name), words: c.about });
  }
  const all: Entry[] = list.map((e) => ({ ...e, id: `${e.name}:${JSON.stringify(e.args)}` }));
  if (!mods.length) return all;
  const have = new Set(all.map((e) => entryId(e.name, e.args)));
  for (const p of mods) {
    const e = modEntry(p, known);
    const id = e && entryId(e.name, e.args);
    if (!e || have.has(id!)) continue;
    have.add(id!);
    all.push({ ...e, id: id! });
  }
  return all;
}

// The global key whose action runs the same command and arguments.
function keyOf(e: Entry, bound: ReturnType<typeof keys>) {
  const [first, ...other] = Object.keys(e.args);
  const value = e.args[first];
  let want = first === undefined ? e.name : null;
  if (typeof value === "string" || typeof value === "number") {
    const numericIndex = e.modArgs?.some((a) => a.name === "index") && /^\+?\d+$/.test(String(value));
    const shorthand = numericIndex
      ? first === "index" && Number.isSafeInteger(value) && (value as number) >= 0
      : first === e.modArgs?.[0]?.name && typeof value === "string";
    if (!e.modArgs || (!other.length && shorthand)) want = `${e.name}:${value}`;
  }
  for (const { section, keys, action } of bound) {
    if (section !== "global") continue;
    if (action === want) return keys;
    if (e.modArgs && action.startsWith("{")) {
      try {
        const { command, args = {} } = JSON.parse(action);
        if (command === e.name && entryId(command, args) === e.id) return keys;
      } catch {}
    }
  }
  return null;
}

function formatShortcut(keys: string | null | undefined, mac: boolean) {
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
      const held = new Set<string>();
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

// Fuzzy score of `q` in `text`, with the matched positions; null: no match.
function fuzzy(q: string, text: string) {
  const t = text.toLowerCase();
  let score = 0;
  let at = 0;
  let run = 0;
  const hits: number[] = [];
  for (const ch of q) {
    const i = t.indexOf(ch, at);
    if (i < 0) return null;
    const start = i === 0 || /[\s:.\-_/]/.test(t[i - 1]);
    run = i === at && hits.length ? run + 1 : 0;
    score += 1 + (start ? 6 : 0) + run * 3 - Math.min(i - at, 6) * 0.3;
    hits.push(i);
    at = i + 1;
  }
  return { score: score - text.length * 0.02, hits };
}

export default class Palette extends View {
  declare query: string;
  declare input: InputState;
  declare keys: DialogKeys<string, Row>;
  declare at: number;
  declare scroll: number;
  declare recent: string[];
  declare mods: ModEntry[];
  declare maxScroll: number;

  init(_props: unknown, cx: AsyncContext) {
    this.query = "";
    this.input = InputState.new({ placeholder: "Type a command…" });
    this.input.on("change", (_e, cx) => {
      this.query = this.input.value();
      this.keys.resetList();
      this.at = 0;
      cx.notify();
    });
    this.input.on("submit", () => this.choose(this.at));
    this.keys = new DialogKeys(cx, "filter", { filter: this.input });
    this.input.focus();
    this.keys.autofocus(cx);
    this.at = 0;
    // How far the list is scrolled, px.
    this.scroll = 0;
    this.recent = JSON.parse(localStorage.getItem("recent") ?? "[]");
    this.mods = [];
    cx.spawn(async (cx) => {
      const mods = await modPalettes(appHome());
      if (!mods.length) return;
      this.mods = mods;
      cx.notify();
    });
  }

  close() {
    closeOverlay(props().overlay);
  }

  choose(at: number) {
    // Mod entries can arrive after the last paint, including during native submit.
    this.go(this.keys.chosen(this.rows(), at)?.e);
  }

  go(e: Entry | undefined) {
    if (!e) return;
    this.recent = [e.id, ...this.recent.filter((r) => r !== e.id)].slice(0, 20);
    localStorage.setItem("recent", JSON.stringify(this.recent));
    this.close();
    if (e.name === "mod.clone" && !e.args.name) {
      openOverlay({
        mod: "prompt",
        kind: "dialog",
        width: 380,
        props: {
          title: "Duplicate mod",
          hint: "Mod to copy; creates <name>-copy",
          command: { name: "mod.clone", args: {} },
        },
      });
    } else {
      run(e.name, e.name === "layout.clone" && !e.args.name ? { name: shared("layout") ?? "main" } : e.args);
    }
  }

  // The rows to show: grouped when empty, ranked while typing.
  rows(): Row[] {
    const all = entries(this.mods);
    const q = this.query.trim().toLowerCase().replace(/\s+/g, "");
    if (!q) {
      const recent = this.recent
        .map((id) => all.find((e) => e.id === id))
        .filter((e) => !!e)
        .slice(0, 5);
      const rest = GROUPS.slice(1).flatMap((g) => all.filter((e) => e.group === g && !recent.includes(e)));
      const others = all.filter((e) => !GROUPS.includes(e.group) && !recent.includes(e));
      return [
        ...recent.map((e) => ({ e, head: "Recent" })),
        ...[...rest, ...others].map((e) => ({ e, head: e.group })),
      ];
    }
    const rank = (e: Entry) => this.recent.indexOf(e.id);
    return all
      .map((e) => {
        const title = fuzzy(q, e.title);
        const more = fuzzy(q, `${e.group} ${e.title} ${e.name} ${e.words}`);
        const best = title ?? (more && { score: more.score - 4, hits: [] });
        return best && { e, score: best.score, hits: best.hits };
      })
      .filter((m) => !!m)
      .sort((a, b) => b.score - a.score || (rank(a.e) < 0 ? 99 : rank(a.e)) - (rank(b.e) < 0 ? 99 : rank(b.e)));
  }

  title(t: Theme, text: string, hits: number[] | undefined, on: boolean) {
    if (!hits?.length)
      return div()
        .text_color(on ? t.foreground : t.muted)
        .child(text);
    const parts: [string, boolean][] = [];
    let cur = "";
    let lit = false;
    [...text].forEach((ch, i) => {
      const h = hits.includes(i);
      if (h !== lit && cur) {
        parts.push([cur, lit]);
        cur = "";
      }
      lit = h;
      cur += ch;
    });
    if (cur) parts.push([cur, lit]);
    return h_flex().children(
      parts.map(([s, h]) =>
        div()
          .text_color(h ? t.accent : on ? t.foreground : t.muted)
          .when(h, (d) => d.font_semibold())
          .child(s.replace(/ /g, "\u00a0")),
      ),
    );
  }

  render() {
    const t = theme();
    const rows = this.rows();
    const bound = keys();
    this.at = this.keys.reconcile(rows, this.at, (row) => row.e.id);
    // One continuous strip: each row (and the group title before it) at a
    // fixed y. Scrolling moves the strip in pixels, only as far as it takes to
    // keep the selected row (and its group's title, if it opens one) in view.
    const tops: { head: boolean; title: number; row: number }[] = [];
    let y = 0;
    rows.forEach((r, i) => {
      const head = !this.query && (i === 0 || r.head !== rows[i - 1].head);
      tops.push({ head, title: y, row: y + (head ? HEAD_H : 0) });
      y += (head ? HEAD_H : 0) + ROW_H;
    });
    const total = y;
    const fixed = total > LIST_H;
    this.maxScroll = Math.max(0, total - LIST_H);
    const sel = tops[this.at];
    if (sel) {
      const from = sel.head ? sel.title : sel.row;
      if (from < this.scroll) this.scroll = from;
      if (sel.row + ROW_H > this.scroll + LIST_H) this.scroll = sel.row + ROW_H - LIST_H;
    }
    this.scroll = Math.max(0, Math.min(this.scroll, this.maxScroll));
    const mac = win()?.platform === "macos";
    // In a scrolling list each item is placed at its edges from the model
    // above, not stacked: GPUI rounds every height to whole pixels, and a
    // stack of rounded heights drifts away from the model (19 px at zoom 1.3
    // by row 40, cutting the selection off). Edges from the model can't add up.
    const place = (el: Element, start: number, end: number) =>
      fixed
        ? el
            .absolute()
            .left(0)
            .right(0)
            .top(start - this.scroll)
            .bottom(LIST_H - (end - this.scroll))
        : el.flex_none().h(end - start);
    const visible = (start: number, end: number) => !fixed || (end > this.scroll && start < this.scroll + LIST_H);
    const list: Element[] = [];
    rows.forEach((r, i) => {
      const { head, title, row } = tops[i];
      if (head && visible(title, row))
        list.push(
          place(h_flex(), title, row)
            .px(14)
            .pb(4)
            .items_end()
            .text_size(11)
            .font_semibold()
            .text_color(t.dim)
            .child(r.head!),
        );
      if (!visible(row, row + ROW_H)) return;
      const on = i === this.at;
      const k = keyOf(r.e, bound);
      list.push(
        place(h_flex(), row, row + ROW_H)
          .id(`pl-${r.e.id}`)
          .mx(6)
          .px(10)
          .gap(10)
          .items_center()
          .rounded(7)
          .cursor_pointer()
          .text_size(12.8)
          .when(on, (el) => el.bg(t.selected))
          .when(on && !this.keys.typing, dialogOutline)
          .hover((s) => s.bg(t.hover))
          .on_click(() => this.go(this.rows().find(({ e }) => e.id === r.e.id)?.e))
          .child(
            div()
              .flex_1()
              .min_w(0)
              .child(this.title(t, r.e.title, r.hits, on)),
          )
          .when(Boolean(this.query), (el) => el.child(div().text_size(11.5).text_color(t.dim).child(r.e.group)))
          .when(Boolean(k), (el) =>
            el.child(div().flex_none().text_size(11).text_color(t.dim).child(formatShortcut(k, mac))),
          ),
      );
    });
    const body = this.keys
      .popup(v_flex().id("palette"), {
        list: {
          count: rows.length,
          index: () => this.at,
          select: (at: number) => {
            this.at = at;
          },
          page: SHOWN,
        },
        activate: (at: number) => this.choose(at),
        cancel: () => this.close(),
      })
      .w_full()
      .min_h(0)
      .p(18)
      .gap(10)
      .bg(t.popover)
      .child(
        h_flex()
          .h(36)
          .flex_none()
          .px(10)
          .gap(10)
          .items_center()
          .rounded(9)
          .border_1()
          .border_color(t.accent)
          .bg(t.background)
          .child(
            svg(win()?.platform === "macos" ? "frame/palette/command.svg" : "mods/workspace-chrome/search.svg")
              .size(16)
              .text_color(t.dim),
          )
          .child(Input.new(this.input).flex_1().h_full().text_size(12.8).text_color(t.foreground))
          .when(this.keys.typing || !sel, (el) => dialogOutline(el, this.keys.typing)),
      )
      .child(
        rows.length
          ? div()
              .id("palette-rows")
              .relative()
              .mb(6)
              .when(fixed, (el) => el.h(LIST_H).overflow_hidden())
              .on_scroll_wheel((e, cx) => {
                // The event bridge converts both wheel and touchpad deltas to pixels.
                this.scroll = Math.max(0, Math.min(this.scroll - e.delta.y, this.maxScroll));
                // The selection stays on screen, so the next frame doesn't scroll back to it.
                // A row that opens a group is shown with its title, so the title counts.
                if (this.at < 0) this.at = 0;
                while (
                  this.at < rows.length - 1 &&
                  (tops[this.at].head ? tops[this.at].title : tops[this.at].row) < this.scroll
                )
                  this.at++;
                while (this.at > 0 && tops[this.at].row + ROW_H > this.scroll + LIST_H) this.at--;
                cx.notify();
              })
              .children(fixed ? list : [v_flex().children(list)])
          : div()
              .px(16)
              .py(14)
              .text_size(13)
              .text_color(t.dim)
              .child(`Nothing matches "${this.query}". Places are in the picker.`),
      );
    return this.keys.frame(body);
  }
}
