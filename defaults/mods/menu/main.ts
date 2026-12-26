import { blockOptions, dismiss } from "./shared/desktop/host-options.js";
import { formatShortcut } from "./shared/input/shortcut.js";
import { isObject } from "./shared/json.js";
import type { JsonObject } from "./shared/json.js";
import type { AsyncContext } from "gpui-kit";
import { DialogKeys } from "./shared/input/dialog-keys.js";
import type { MenuItem } from "./shared/input/popup-menu.js";
import { popupMenu } from "./shared/input/popup-menu.js";
import { View } from "gpui-kit";
import { v_flex } from "gpui-base";
import { run, theme, keys, window, terminals, panes } from "herdr";

function menuProps() {
  const { tab, target } = blockOptions();
  return { tab, target: isObject(target) ? target : {} };
}
type Item = [string, string, JsonObject];

function items(): Array<Item> {
  const { tab, target: tg } = menuProps();
  switch (tab) {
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
      const actions: Array<Item> = [];
      if (inTab) {
        actions.push(
          ["Rename", "pane.rename", { pane: tg.pane }],
          ["Split right", "pane.split", { direction: "right", pane: tg.pane }],
          ["Split down", "pane.split", { direction: "down", pane: tg.pane }],
          ["Zoom", "pane.zoom", { pane: tg.pane }],
        );
      }
      if (term) {
        actions.push(
          toProgram
            ? ["Use Herdr right-click menu", "terminal.right_click", { terminal: term.address, to: "menu" }]
            : ["Send right-clicks to pane", "terminal.right_click", { terminal: term.address, to: "program" }],
        );
        if (parent) {
          actions.push([`Send back to ${parent.name || parent.address}`, "terminal.park", { terminal: term.address }]);
        }
      }
      if (inTab) {
        actions.push(["Close pane", "pane.close", { pane: tg.pane }]);
      }
      return actions;
    }
    case "tab":
      return [
        ["Rename", "tab.rename", { id: tg.id }],
        ["New tab", "tab.new", { space: tg.space }],
        ["Close", "tab.close", { id: tg.id }],
      ];
    default:
      return [
        ["New session", "space.new", {}],
        ["Keybinds", "app.help", {}],
      ];
  }
}

function menuIcon(command: string, args: JsonObject) {
  const name = command.endsWith(".close")
    ? "x"
    : command.endsWith(".rename")
      ? "square-pen"
      : command.endsWith(".new")
        ? "plus"
        : command === "app.help"
          ? "terminal"
          : command === "pane.split"
            ? args?.direction === "down"
              ? "panel-bottom"
              : "panel-right"
            : command === "pane.zoom"
              ? "square"
              : "terminal";
  return name;
}

// The key bound to a command, for the hint on the right.
function shortcut(name: string, args: JsonObject) {
  // `pane.split:right` binds pane.split with { direction: "right" }.
  const value = args && Object.values(args)[0];
  const k = keys().find((b) => b.section === "global" && (b.action === name || b.action === `${name}:${value}`));
  return formatShortcut(k?.keys, window()?.platform === "macos");
}

function actions(): Array<MenuItem> {
  return items().map(([label, command, args], index) => ({
    id: JSON.stringify([command, args]),
    icon: menuIcon(command, args),
    label,
    separated: index > 0 && (command.endsWith(".close") || command === "app.help"),
    hint: shortcut(command, args),
    action() {
      dismiss();
      run(command, args);
    },
  }));
}

export default class Menu extends View {
  declare at: number;
  declare keys: DialogKeys<string, MenuItem>;

  init(_props: unknown, cx: AsyncContext) {
    this.at = 0;
    this.keys = new DialogKeys(cx, "menu");
  }

  render() {
    return popupMenu(this, v_flex().id("menu"), theme(), actions);
  }
}
