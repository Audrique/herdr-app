import type { Element, Context, AsyncContext } from "gpui-kit";
import { View, div, svg, image } from "gpui-kit";
import { DialogKeys, dialogLabel, dialogOutline, dialogShortcut } from "./dialog-keys.js";
import { h_flex, v_flex, ScrollHandle } from "gpui-base";
import {
  theme,
  spaces,
  panes,
  knownAgents,
  run,
  openOverlay,
  closeOverlay,
  props,
  window,
  keys,
  shared,
  setShared,
} from "herdr";

type Agent = Awaited<ReturnType<typeof knownAgents>>[number];

// The last agents each machine reported, shown at once while knownAgents() checks again.
const KNOWN = "new-menu.agents";
const agentId = (agent: Agent) => JSON.stringify([agent.key, agent.run]);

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

function shortcut(name: string) {
  const k = keys().find((b) => b.section === "global" && b.action === name);
  return formatShortcut(k?.keys, window()?.platform === "macos");
}

export default class NewMenu extends View {
  declare space?: string;
  declare machine?: string | null;
  declare agents: Array<Agent>;
  declare keys: DialogKeys<string | null>;
  declare scroll: ScrollHandle;
  declare failed: boolean;
  declare actions: Map<string, () => void>;

  init(_props: unknown, cx: AsyncContext) {
    const space = spaces().find((s) => s.active);
    this.space = space?.id;
    this.machine = space?.machine;
    const where = this.machine ?? "";
    this.agents = shared(KNOWN)?.[where] ?? [];
    this.keys = new DialogKeys(cx, "terminal");
    this.scroll = ScrollHandle.new();
    cx.spawn(async (cx) => {
      try {
        this.agents = await knownAgents({ on: this.machine });
        setShared(KNOWN, { ...shared(KNOWN), [where]: this.agents });
      } catch {
        this.failed = true;
      }
      cx.notify();
    });
  }
  // Discovery belongs to the machine and session that opened the popup.
  checkOwner() {
    const space = spaces().find((s) => s.active);
    if (space?.id === this.space && space?.machine === this.machine) {
      return true;
    }
    closeOverlay(props().overlay);
    return false;
  }
  row(id: string, icon: Element, name: string, action: () => void, hint = "", enabled = true, agent?: Agent) {
    const t = theme();
    const field = agent ? agentId(agent) : id;
    const choose = () => {
      if (!enabled || !this.checkOwner()) {
        return;
      }
      if (agent && !this.agents.some((a) => a.installed && agentId(a) === field)) {
        return;
      }
      closeOverlay(props().overlay);
      action();
    };
    if (enabled) {
      this.actions.set(field, choose);
    }
    return h_flex()
      .id(id)
      .h(31)
      .px(9)
      .gap(10)
      .rounded(7)
      .items_center()
      .flex_none()
      .text_color(enabled ? t.foreground : t.dim)
      .when(enabled, (el) => el.hover((s) => s.bg(t.selected)))
      .when(enabled && this.keys.field === field, (el) => dialogOutline(el.bg(t.selected)))
      .on_click(choose)
      .child(icon)
      .child(div().flex_1().child(name))
      .child(div().text_size(11).text_color(t.dim).child(hint));
  }
  render() {
    if (!this.checkOwner()) {
      return div();
    }
    const t = theme();
    const space = this.space;
    const startAgent = (agent: Agent) => run("tab.new", { space, argv: agent.run });
    const installed = this.agents.filter((a) => a.installed);
    const choices = this.failed ? installed : [...installed, ...this.agents.filter((a) => !a.installed).slice(0, 2)];
    // row() registers only enabled actions while building this tree.
    const actions = new Map<string, () => void>();
    this.actions = actions;
    const root = this.keys
      .popup(v_flex().id("new-menu"), {
        list: {
          get count() {
            return actions.size;
          },
          index: () => [...actions.keys()].indexOf(this.keys.field!),
          select: (at: number, cx: Context) => {
            if (at > 0 && at <= installed.length) {
              this.scroll.scroll_to_item(at - 1);
            }
            this.keys.move([...actions.keys()][at], cx);
          },
        },
        activate: () => actions.get(this.keys.field!)?.(),
        cancel: () => closeOverlay(props().overlay),
        shortcut: (e) => {
          const at = installed.findIndex((_agent, i) => i < 9 && dialogShortcut(e, "agent-" + (i + 1), String(i + 1)));
          if (at < 0) {
            return false;
          }
          const agent = installed[at];
          if (agent && !e.is_held) {
            actions.get(agentId(agent))?.();
          }
          return true;
        },
      })
      .min_h(0)
      .w_full()
      .h(Math.min(488, 167 + Math.max(1, choices.length + (this.failed ? 1 : 0)) * 31))
      .bg(t.popover)
      .p(5)
      .text_size(12.8)
      .child(
        this.row(
          "terminal",
          svg("icons/shell.svg").size(14),
          "Terminal",
          () => run("tab.new", { space }),
          shortcut("tab.new"),
        ),
      )
      .child(
        h_flex()
          .px(9)
          .pt(6)
          .pb(3)
          .items_center()
          .justify_between()
          .text_size(11)
          .text_color(t.dim)
          .child("Start an agent"),
      )
      .child(
        v_flex()
          .flex_1()
          .min_h(0)
          .overflow_y_scrollbar()
          .track_scroll(this.scroll)
          .children(
            choices.map((a, i) =>
              this.row(
                a.key,
                a.tint ? svg(a.icon!).size(14).text_color(t.foreground) : image(a.icon!).size(14),
                a.name,
                () => startAgent(a),
                a.installed ? (i < 9 ? dialogLabel("agent-" + (i + 1)) : "") : "not installed",
                a.installed,
                a,
              ),
            ),
          )
          .when(this.failed || this.agents.length === 0, (el) =>
            el.child(
              div()
                .px(9)
                .py(6)
                .text_color(t.dim)
                .child(this.failed ? "Could not check installed agents" : "Checking installed agents…"),
            ),
          ),
      )
      .child(div().h(1).mx(4).my(5).bg(t.border))
      .child(this.row("space", div().w(14).child("+"), "New session", () => run("space.new"), shortcut("space.new")))
      .child(
        this.row(
          "worktree",
          svg("mods/workspace-chrome/branch.svg").size(14),
          "New worktree…",
          () =>
            openOverlay({
              mod: "worktree",
              kind: "dialog",
              width: 460,
              height: 280,
              props: { space, folder: panes().find((p) => p.focused)?.cwd, action: "new" },
            }),
          "",
          Boolean(space),
        ),
      )
      .child(
        this.row(
          "worktree-open",
          svg("mods/workspace-chrome/branch.svg").size(14),
          "Open worktree\u2026",
          () =>
            openOverlay({
              mod: "worktree",
              kind: "dialog",
              width: 560,
              height: 480,
              props: { space, folder: panes().find((p) => p.focused)?.cwd, action: "open" },
            }),
          "",
          Boolean(space),
        ),
      );
    // A cached agent can disappear or get a new launch command. Leave the
    // cursor empty until the user moves again, as in the other dynamic lists.
    if (!actions.has(this.keys.field!)) {
      this.keys.field = null;
    }
    return this.keys.frame(root, {
      label: [
        ["vertical", "Move"],
        ["pick", "Select"],
      ],
    });
  }
}
