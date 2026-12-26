import type { Context } from "gpui-kit";
import type { Theme } from "../../frontend.js";
import type { SpaceInfo } from "herdr";
import { div, svg } from "gpui-kit";
import { DialogKeys, dialogOutline, listIndex, listMotion } from "./dialog-keys.js";
import { h_flex, v_flex, ScrollHandle } from "gpui-base";
import { closeOverlay, exec, keys, machines, openOverlay, panes, props, run, shared, spaces, window } from "herdr";
import { coreMachines, place } from "./spaces.js";

interface Options {
  menu: string;
  space: string;
}
interface MenuItem {
  id: string;
  label: string;
  icon: string;
  hint?: string;
  checked?: boolean;
  separated?: boolean;
  action(): void;
}

export function formatShortcut(keys: string | undefined, mac: boolean) {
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
      const held = new Set<string>();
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

export function icon(name: string, size: number) {
  return svg(`mods/workspace-chrome/${name}.svg`).size(size).flex_none();
}

const herdEnabled = () => Boolean(shared("herd.enabled"));

export class SidebarMenu {
  declare options: Options;
  declare at: number;
  declare keys: DialogKeys<string, MenuItem>;
  declare scroll: ScrollHandle;
  declare coreMachines?: Array<{ name: string }>;
  declare git?: string;

  constructor(options: Options, cx: Context) {
    this.options = options;
    this.at = 0;
    this.keys = new DialogKeys(cx, "menu");
    if (options.menu !== "space") {
      this.scroll = ScrollHandle.new();
      cx.spawn(async (cx) => {
        await coreMachines()
          .then((list) => {
            this.coreMachines = list;
          })
          .catch(() => null);
        cx.notify();
      });
      return;
    }
    const space = spaces().find((s) => s.id === options.space);
    const cwd = space && place(space, panes());
    if (!cwd) {
      return;
    }
    cx.spawn(async (cx) => {
      try {
        const on = space.machine;
        const [top, common] = await Promise.all([
          exec("git", ["rev-parse", "--path-format=absolute", "--show-toplevel"], { cwd, on }),
          exec("git", ["rev-parse", "--path-format=absolute", "--git-common-dir"], { cwd, on }),
        ]);
        if (top.code === 0 && common.code === 0) {
          this.git = common.stdout.replace(/\n$/, "") === `${top.stdout.replace(/\n$/, "")}/.git` ? "main" : "linked";
          cx.notify();
        }
      } catch {}
    });
  }

  machines(): Array<MenuItem> {
    const close = () => closeOverlay(props().overlay);
    const active = spaces().find((s) => s.active)?.machine ?? null;
    const next = machinesFromSpaces();
    const names = new Set([...machines(), ...(this.coreMachines ?? [])].map((m) => m.name).filter(Boolean));
    for (const remote of [...names].sort()) {
      if (!next.has(remote)) {
        next.set(remote, null);
      }
    }
    return [
      ...[...next].map(([name, space]) => ({
        id: JSON.stringify(["machine", name, space?.id]),
        label: name ?? "This computer",
        icon: name ? "server" : "monitor",
        checked: name === active,
        action: () => {
          close();
          if (space) {
            run("space.select", { id: space.id });
          } else {
            run("space.new", { machine: name ?? "" });
          }
        },
      })),
      ...(herdEnabled()
        ? [
            {
              id: "herd-add",
              label: "Add a machine…",
              icon: "plus",
              separated: true,
              action: () => {
                close();
                openOverlay({ mod: "machine-add", kind: "dialog", width: 620, modal: true, props: { tab: "herd" } });
              },
            },
            {
              id: "herd-settings",
              label: "Your herd settings",
              icon: "settings",
              action: () => {
                close();
                run("app.settings", { section: "machines" });
              },
            },
          ]
        : [
            {
              id: "machine-add",
              label: "Add a machine",
              icon: "plus",
              separated: true,
              action: () => {
                close();
                run("mod.open", { name: "machine-add" });
              },
            },
            {
              id: "machine-settings",
              label: "Manage machines",
              icon: "settings",
              action: () => {
                close();
                run("app.settings", { section: "machines" });
              },
            },
          ]),
    ];
  }

  spaceItems(): Array<MenuItem> {
    const { space: id } = this.options;
    const command = (label: string, icon: string, name: string) => ({
      id: name,
      label,
      icon,
      hint: formatShortcut(
        keys().find((b) => b.section === "global" && (b.action === name || b.action === `${name}:${id}`))?.keys,
        window()?.platform === "macos",
      ),
      action: () => {
        closeOverlay(props().overlay);
        run(name, { id });
      },
    });
    const worktree = (label: string, action: string) => ({
      id: `worktree-${action}`,
      label,
      icon: "git-branch",
      action: () => {
        closeOverlay(props().overlay);
        openOverlay({
          mod: "worktree",
          kind: "dialog",
          ...(action === "open" ? { width: 560, height: 480 } : { width: 440, height: 260 }),
          props: { space: id, action },
        });
      },
    });
    return [
      command("Rename", "square-pen", "space.rename"),
      ...(this.git ? [worktree("New worktree", "new"), worktree("Open worktree", "open")] : []),
      ...(this.git === "linked" ? [worktree("Remove worktree", "remove")] : []),
      { ...command("Close", "x", "space.close"), separated: true },
    ];
  }

  render(t: Theme) {
    const items = () => (this.options.menu === "space" ? this.spaceItems() : this.machines());
    const menu = items();
    const at = this.keys.reconcile(menu, this.at, (item) => item.id);
    if (at >= 0 && at !== this.at) {
      this.scroll?.scroll_to_item(at);
    }
    this.at = at;
    const choose = (i: number) => this.keys.chosen(items(), i)?.action();
    const cancel = () => closeOverlay(props().overlay);
    const root = v_flex().id("sheet-side-menu").on_action("overlay.close", cancel);
    const body = this.keys
      .bind(root, (key, cx) => {
        if (key === "escape") {
          cancel();
        } else if (listMotion(key)) {
          this.at = listIndex(this.at, key, menu.length);
          this.scroll?.scroll_to_item(this.at);
        } else if (key === "enter") {
          choose(this.at);
        } else {
          return;
        }
        cx.stop_propagation();
        cx.notify();
      })
      .w_full()
      .min_h(0)
      .p(5)
      .bg(t.popover)
      .text_size(12.8)
      .child(
        v_flex()
          .min_h(0)
          .when(Boolean(this.scroll) && menu.length > 9, (el) =>
            el.h(280).overflow_y_scrollbar().mode("hover").track_scroll(this.scroll),
          )
          .children(
            menu.flatMap((item, i) => {
              const row = h_flex()
                .id(`menu-item-${item.id}`)
                .h(31)
                .px(8)
                .gap(9)
                .rounded(7)
                .items_center()
                .flex_none()
                .text_color(t.foreground)
                .when(i === this.at, (el) => dialogOutline(el.bg(t.selected)))
                .hover((s) => s.bg(t.hover))
                .cursor_pointer()
                .on_click((_e, cx) => {
                  this.at = i;
                  choose(i);
                  cx.notify();
                })
                .child(icon(item.icon, 14).text_color(t.muted))
                .child(div().flex_1().truncate().child(item.label))
                .when(Boolean(item.hint), (el) =>
                  el.child(div().flex_none().text_size(11).text_color(t.dim).child(item.hint!)),
                )
                .when(!!item.checked, (el) => el.child(icon("check", 14)));
              if (item.separated) {
                return [v_flex().flex_none().child(div().mx(7).my(4).h(1).bg(t.border)).child(row)];
              }
              return [row];
            }),
          ),
      );
    return this.keys.frame(body);
  }
}

function machinesFromSpaces() {
  const result = new Map<string | null, SpaceInfo | null>([[null, null]]);
  for (const space of spaces()) {
    const name = space.machine ?? null;
    if (!result.get(name) || space.active) {
      result.set(name, space);
    }
  }
  return result;
}
