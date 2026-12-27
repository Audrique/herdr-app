import type { WhistleState } from "../../types/whistle.js";
import type { JsonObject } from "./shared/json.js";
import { isObject } from "./shared/json.js";
import { strings } from "./shared/desktop/options.js";
import { spaces, panes, machines, terminals } from "herdr";
import { selectedRows } from "./shared/input/visual-lines.js";

export type Selection = NonNullable<WhistleState["visual"]>;
export type Review = {
  commands: Array<{ name: string; args: JsonObject }>;
  rows: Array<{ id: string; name: string; machine?: string | null; tabs?: number; panes?: number; terminals: number }>;
  total: number;
  closesSession?: boolean;
  closesTab?: boolean;
};

// QuickJS sends absent optional properties through the host as null. Read
// only the identifiers needed to recheck this particular close scope.
export function closeSelection(value: unknown): Selection | undefined {
  if (!isObject(value)) {
    return;
  }
  const { kind, anchor, cursor, rows, skipped, focused, tab } = value;
  if (
    (kind !== "session" && kind !== "agent" && kind !== "tab" && kind !== "pane") ||
    !strings(rows) ||
    typeof anchor !== "number" ||
    !Number.isSafeInteger(anchor) ||
    anchor < 0 ||
    anchor >= rows.length ||
    typeof cursor !== "number" ||
    !Number.isSafeInteger(cursor) ||
    cursor < 0 ||
    cursor >= rows.length ||
    (skipped !== undefined && skipped !== null && !strings(skipped))
  ) {
    return;
  }
  const scope = { anchor, cursor, rows, skipped: skipped ?? undefined };
  if (kind === "session" || kind === "agent") {
    return { ...scope, kind };
  }
  if (typeof focused !== "string") {
    return;
  }
  if (kind === "tab") {
    return { ...scope, kind, focused };
  }
  if (typeof tab === "string") {
    return { ...scope, kind, focused, tab };
  }
}

// Match kill_tree(include_placed=true). A child selected alongside a parent
// belongs to that parent's native review scope, never a second kill request.
function reviewAgents(ids: Array<string>, skipped: Array<string> = []): Review | undefined {
  const live = new Map(
    terminals()
      .filter((t) => t.state === "live")
      .map((t) => [t.address, t]),
  );
  const children = new Map<string, Array<string>>();
  for (const t of live.values()) {
    if (!t.parent) {
      continue;
    }
    const group = children.get(t.parent) ?? [];
    group.push(t.address);
    children.set(t.parent, group);
  }
  const selected = new Set(ids);
  const review: Review = { commands: [], rows: [], total: 0 };
  for (const id of ids) {
    const terminal = live.get(id);
    if (!terminal) {
      return;
    }
    const ancestors = new Set<string>();
    let parent = terminal.parent;
    while (parent && live.has(parent)) {
      if (ancestors.has(parent)) {
        return;
      }
      ancestors.add(parent);
      parent = live.get(parent)?.parent;
    }
    if ([...ancestors].some((a) => selected.has(a))) {
      continue;
    }
    const tree = [id];
    for (const address of tree) {
      tree.push(...(children.get(address) ?? []));
    }
    if (tree.some((address) => skipped.includes(address))) {
      return;
    }
    review.commands.push({
      name: "terminal.kill",
      args: { terminal: id, include_placed: true, confirmed: [id, true, tree.sort()] },
    });
    review.rows.push({
      id,
      name: terminal.labels?.["herdr.agent_name"] || terminal.name || terminal.program?.name || id,
      terminals: tree.length,
    });
    review.total += tree.length;
  }
  return review;
}

// Match AppWindow::ask_close. Keep native scope checks and Recently Closed.
export function reviewSelection(selection: Selection): Review | undefined {
  const ids = selectedRows(selection);
  if (!ids.length || new Set(ids).size !== ids.length) {
    return;
  }
  if (selection.kind === "agent") {
    return reviewAgents(ids, selection.skipped);
  }
  const tabRange = selection.kind === "tab";
  const live = new Map(spaces().map((s) => [s.id, s]));
  const ready = new Set(
    machines()
      .filter((m) => m.layout === "ready")
      .map((m) => m.name),
  );
  const all = panes();
  const commands: Review["commands"] = [];
  const rows: Review["rows"] = [];
  let total = 0;
  if (selection.kind === "pane") {
    if (!selection.focused) {
      return;
    }
    const space = live.get(selection.focused);
    const tab = space?.tabs.find((t) => t.id === selection.tab && t.active && !t.settled);
    if (!space?.active || !ready.has(space.machine) || !tab) {
      return;
    }
    const members = all.filter((p) => p.tab === tab.id);
    const visible = members.filter((p) => !tab.zoomed || p.zoomed);
    if (
      members.length !== tab.panes ||
      visible.length !== selection.rows.length ||
      visible.some((p, i) => p.pane !== selection.rows[i])
    ) {
      return;
    }
    for (const p of visible) {
      if (!ids.includes(p.pane)) {
        continue;
      }
      const name = p.name ?? p.terminal ?? "mod pane";
      const terminals = p.terminal === null ? 0 : 1;
      const detail = `${space.name} · tab ${tab.name} · ${name}\nPanes: 1 · Terminals to end: ${terminals}`;
      const confirmed = ["pane.close", p.pane, space.id, detail, [[tab.id, p.pane, p.terminal]]];
      commands.push({ name: "pane.close", args: { pane: p.pane, confirmed } });
      rows.push({ id: p.pane, name, machine: space.machine, terminals });
      total += terminals;
    }
    if (ids.length === tab.panes) {
      const whole = reviewSelection({ kind: "tab", focused: space.id, rows: [tab.id], anchor: 0, cursor: 0 });
      return whole && { ...whole, rows, closesTab: true };
    }
    // The first terminal can supply the session name in every native scope.
    return { commands: commands.reverse(), rows, total };
  }
  const focused = selection.focused ? live.get(selection.focused) : undefined;
  for (const id of ids) {
    const space = tabRange ? focused : live.get(id);
    if (!space || !ready.has(space.machine)) {
      return;
    }
    const tab = tabRange ? space.tabs.find((t) => t.id === id && !t.settled) : undefined;
    if (tabRange && (!tab || !space.active)) {
      return;
    }
    const scope = tab ? [tab] : space.tabs;
    const tabs = new Set(scope.map((t) => t.id));
    const affected = all.filter((p) => tabs.has(p.tab)).map((p) => [p.tab, p.pane, p.terminal]);
    if (!tabs.size || affected.length !== scope.reduce((n, t) => n + t.panes, 0)) {
      return;
    }
    const terminals = affected.filter(([, , address]) => address !== null).length;
    const label = tab ? `tab ${tab.name}` : `tabs: ${tabs.size}`;
    const detail = `${space.name} · ${label}\nPanes: ${affected.length} · Terminals to end: ${terminals}`;
    const name = tab ? "tab.close" : "space.close";
    commands.push({ name, args: { id, confirmed: [name, id, space.id, detail, affected] } });
    rows.push({
      id,
      name: tab?.name ?? space.name,
      machine: space.machine,
      tabs: tabs.size,
      panes: affected.length,
      terminals,
    });
    total += terminals;
  }
  if (tabRange && focused) {
    const space = focused;
    if (space.tabs.length === ids.length) {
      // Closing the last tab is a session close. Review that exact scope once.
      const whole = reviewSelection({ kind: "session", rows: [space.id], anchor: 0, cursor: 0 });
      return whole && { ...whole, rows, closesSession: true };
    }
    // Unnamed tabs use their one-based position in the native scope.
    const order = space.tabs.filter((t) => ids.includes(t.id)).map((t) => t.id);
    if (order.some((id, i) => ids[i] !== id)) {
      return;
    }
    commands.reverse();
  }
  return { commands, rows, total };
}
