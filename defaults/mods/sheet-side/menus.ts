import { dismiss } from "./host-options.js";
import { formatShortcut } from "./shortcut.js";
import type { Context } from "gpui-kit";
import type { Theme } from "../../frontend.js";
import type { SpaceInfo } from "herdr";
import { DialogKeys } from "./dialog-keys.js";
import type { MenuItem } from "./popup-menu.js";
import { popupMenu } from "./popup-menu.js";
import { v_flex, ScrollHandle } from "gpui-base";
import { exec, keys, machines, openOverlay, panes, run, shared, setShared, spaces, window } from "herdr";
import { coreMachines } from "./spaces.js";
import { place } from "./checkouts.js";

interface Options {
  menu: "sort" | "space" | "machines";
  space: string;
}
const herdEnabled = () => Boolean(shared("herd.enabled"));

export class SidebarMenu {
  declare options: Options;
  declare at: number;
  declare keys: DialogKeys<string, MenuItem>;
  declare scroll?: ScrollHandle;
  declare coreMachines?: Array<{ name: string }>;
  declare git?: string;

  constructor(options: Options, cx: Context) {
    this.options = options;
    this.at = 0;
    this.keys = new DialogKeys(cx, "menu");
    if (options.menu === "sort") {
      this.at = shared("agents.sort") === "grouped" ? 1 : 0;
      return;
    }
    if (options.menu === "machines") {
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
      } catch {
        // Missing Git or an offline machine leaves Rename and Close available.
        return;
      }
    });
  }

  machines(): Array<MenuItem> {
    const active = spaces().find((s) => s.active)?.machine ?? null;
    const next = machinesFromSpaces();
    const names = new Set([...machines(), ...(this.coreMachines ?? [])].flatMap((m) => (m.name ? [m.name] : [])));
    for (const remote of [...names].sort((a, b) => a.localeCompare(b))) {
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
          dismiss();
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
                dismiss();
                openOverlay({ mod: "machine-add", kind: "dialog", width: 620, modal: true, props: { tab: "herd" } });
              },
            },
            {
              id: "herd-settings",
              label: "Your herd settings",
              icon: "settings",
              action: () => {
                dismiss();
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
                dismiss();
                run("mod.open", { name: "machine-add" });
              },
            },
            {
              id: "machine-settings",
              label: "Manage machines",
              icon: "settings",
              action: () => {
                dismiss();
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
        dismiss();
        run(name, { id });
      },
    });
    const worktree = (label: string, action: string) => ({
      id: `worktree-${action}`,
      label,
      icon: "git-branch",
      action: () => {
        dismiss();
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

  items(): Array<MenuItem> {
    switch (this.options.menu) {
      case "space":
        return this.spaceItems();
      case "machines":
        return this.machines();
      case "sort": {
        const grouped = shared("agents.sort") === "grouped";
        return [
          { id: "priority", label: "Priority", icon: "clock", checked: !grouped },
          { id: "grouped", label: "Grouped by space", icon: "layers", checked: grouped },
        ].map((item) => ({
          ...item,
          action() {
            setShared("agents.sort", item.id);
            dismiss();
          },
        }));
      }
    }
  }

  render(t: Theme) {
    const root = v_flex().id("sheet-side-menu").on_action("overlay.close", dismiss);
    return popupMenu(this, root, t, () => this.items(), this.options.menu === "sort" ? "Sort agents" : undefined);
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
