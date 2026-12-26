import { formatShortcut } from "./shortcut.js";
// Context menus (Herdr's items). Opened as a popup with
// props { tab: "pane" | "tab" | "space" | "global", target }.
// ↑/↓ move, Enter runs, Esc closes. An item is [label, command, args];
// a command "worktree" opens the worktree dialog instead.

import type { AsyncContext } from "gpui-kit";
import type { SpaceInfo } from "herdr";
import { DialogKeys, dialogOutline } from "./dialog-keys.js";
import { View, div, svg } from "gpui-kit";
import { v_flex, h_flex } from "gpui-base";
import { run, props, closeOverlay, openOverlay, theme, keys, window, terminals, spaces, panes, exec } from "herdr";

interface MenuProps {
  tab?: string;
  target?: { id?: string; space?: string; terminal?: string; pane?: string };
}
type Item = [string, string, Record<string, unknown>];

// Where a space is now: its first terminal's live folder, else where it was made.
function place(s: SpaceInfo) {
  const tabs = new Set((s.tabs ?? []).map((c) => c.id));
  return panes().find((p) => tabs.has(p.tab) && p.cwd)?.cwd || s.folder;
}

// A space's checkout: "main" (a repo's own), "linked" (a worktree), or null.
async function checkout(folder: string, on: string | null) {
  const top = await exec("git", ["rev-parse", "--show-toplevel"], { cwd: folder, on });
  const common = await exec("git", ["rev-parse", "--path-format=absolute", "--git-common-dir"], { cwd: folder, on });
  if (top.code !== 0 || common.code !== 0) {
    return null;
  }
  return common.stdout.trim() === `${top.stdout.trim()}/.git` ? "main" : "linked";
}

function items(p: MenuProps, git: string | null): Array<Item> {
  p = p ?? {};
  const tg = p.target ?? {};
  switch (p.tab) {
    case "pane": {
      // A kept sub-agent can go back under its parent, still running.
      const all = terminals();
      const term = all.find((t) => t.address === tg.terminal);
      const parent = term?.parent && all.find((t) => t.address === term.parent);
      // Once they go to the program, Shift+right-click still opens this menu.
      const toProgram = term?.labels?.["herdr.right-click"] === "program";
      // A terminal shown outside a tab (a layout terminal block, a window) has
      // no pane to split, zoom or close: its pane is the block's id.
      const inTab = panes().some((pane) => pane.pane === tg.pane);
      return [
        ...(inTab
          ? [
              ["Rename", "pane.rename", { pane: tg.pane }],
              ["Split right", "pane.split", { direction: "right", pane: tg.pane }],
              ["Split down", "pane.split", { direction: "down", pane: tg.pane }],
              ["Zoom", "pane.zoom", { pane: tg.pane }],
            ]
          : []),
        ...(term
          ? [
              toProgram
                ? ["Use Herdr right-click menu", "terminal.right_click", { terminal: term.address, to: "menu" }]
                : ["Send right-clicks to pane", "terminal.right_click", { terminal: term.address, to: "program" }],
            ]
          : []),
        ...(parent
          ? [[`Send back to ${parent.name || parent.address}`, "terminal.park", { terminal: term.address }]]
          : []),
        ...(inTab ? [["Close pane", "pane.close", { pane: tg.pane }]] : []),
      ] as Array<Item>;
    }
    case "tab":
      return [
        ["Rename", "tab.rename", { id: tg.id }],
        ["New tab", "tab.new", { space: tg.space }],
        ["Close", "tab.close", { id: tg.id }],
      ];
    case "space":
      return [
        ["Rename", "space.rename", { id: tg.id }],
        ...(git
          ? [
              ["New worktree", "worktree", { space: tg.id, action: "new" }],
              ["Open worktree", "worktree", { space: tg.id, action: "open" }],
            ]
          : []),
        ...(git === "linked" ? [["Remove worktree", "worktree", { space: tg.id, action: "remove" }]] : []),
        ["Close", "space.close", { id: tg.id }],
      ] as Array<Item>;
    default:
      return [
        ["New session", "space.new", {}],
        ["Keybinds", "app.help", {}],
      ];
  }
}

function menuIcon(command: string, args: Record<string, unknown>) {
  const name = command.endsWith(".close")
    ? "x"
    : command.endsWith(".rename")
      ? "square-pen"
      : command.endsWith(".new")
        ? "plus"
        : command === "worktree"
          ? "git-branch"
          : command === "app.help"
            ? "terminal"
            : command === "pane.split"
              ? args?.direction === "down"
                ? "panel-bottom"
                : "panel-right"
              : command === "pane.zoom"
                ? "square"
                : "terminal";
  return `mods/workspace-chrome/${name}.svg`;
}

// The key bound to a command, for the hint on the right.
function shortcut(name: string, args: Record<string, unknown>) {
  // `pane.split:right` binds pane.split with { direction: "right" }.
  const value = args && Object.values(args)[0];
  const k = keys().find((b) => b.section === "global" && (b.action === name || b.action === `${name}:${value}`));
  return formatShortcut(k?.keys, window()?.platform === "macos");
}

export default class Menu extends View {
  declare at: number;
  declare git: string | null;
  declare keys: DialogKeys<string, Item>;

  init(_props: unknown, cx: AsyncContext) {
    this.at = 0;
    this.git = null;
    this.keys = new DialogKeys(cx, "menu");
    const p = props();
    const space = p?.tab === "space" && spaces().find((s) => s.id === p.target?.id);
    const folder = space && place(space);
    if (folder) {
      cx.spawn(async (cx) => {
        this.git = await checkout(folder, space.machine).catch(() => null);
        cx.notify();
      });
    }
  }

  choose(i: number) {
    const it = this.keys.chosen(items(props(), this.git), i);
    if (!it) {
      return;
    }
    closeOverlay(props()?.overlay);
    if (it[1] === "worktree") {
      openOverlay({
        mod: "worktree",
        kind: "dialog",
        ...(it[2].action === "open" ? { width: 560, height: 480 } : { width: 440, height: 260 }),
        props: it[2],
      });
    } else {
      run(it[1], it[2]);
    }
  }

  render() {
    const t = theme();
    const list = items(props(), this.git);
    this.at = this.keys.reconcile(list, this.at, JSON.stringify);
    const body = this.keys
      .popup(v_flex().id("menu"), {
        list: {
          count: list.length,
          index: () => this.at,
          select: (at: number) => {
            this.at = at;
          },
        },
        activate: (at: number) => this.choose(at),
        cancel: () => closeOverlay(props()?.overlay),
      })
      .w_full()
      .min_h(0)
      .p(5)
      .bg(t.popover)
      .text_size(12.8)
      .children(
        list.map((it, i) =>
          v_flex()
            .when(i > 0 && (it[1].endsWith(".close") || it[1] === "app.help"), (el) =>
              el.child(div().mx(7).my(4).h(1).bg(t.border)),
            )
            .child(
              h_flex()
                .id(`mi-${i}`)
                .h(31)
                .px(8)
                .gap(9)
                .rounded(7)
                .items_center()
                .justify_between()
                .text_color(t.foreground)
                .when(i === this.at, (el) => dialogOutline(el.bg(t.selected)))
                .hover((s) => s.bg(t.hover))
                .on_click(() => this.choose(i))
                .child(svg(menuIcon(it[1], it[2])).size(14).flex_none().text_color(t.muted))
                .child(div().flex_1().child(it[0]))
                .child(div().text_size(11).text_color(t.dim).child(shortcut(it[1], it[2]))),
            ),
        ),
      );
    return this.keys.frame(body, {
      label: [
        ["vertical", "Move"],
        ["pick", "Select"],
      ],
    });
  }
}
