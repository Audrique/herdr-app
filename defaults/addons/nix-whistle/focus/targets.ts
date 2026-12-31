import { lineTarget } from "../shared/input/focus.js";
// Resolve targets from a single layout snapshot. Navigation follows the outline,
// while actions may follow a newer hover in the same field.
import type { Field, Model, Target, World } from "../model.js";
import { fieldAt, TERMINAL, STOCK, KEYNAV, PANEL } from "./fields.js";
import { headerKey } from "../shared/projects/selection.js";
import { blockFor } from "../modes/blocks.js";
import type { ListKind } from "../modes/blocks.js";

// Only synchronous keys get geometry. Ticks and explicit key-* bindings
// still have the native snapshot of the active tab and selected pane.
export function selectedPane(world: World) {
  const focus = world.focused;
  const id = focus?.pane;
  const nav = world.paneNavigation;
  if (!id || (nav && (nav.pane !== id || (nav.visible && !nav.visible.includes(id))))) {
    return;
  }
  return world.panes?.find((p) => p.pane === id && p.tab === focus.tab);
}

export const entryPane = (world: World) => world.paneNavigation?.pane ?? selectedPane(world)?.pane;

// Keep the same view through TYPE and through Enter on its utility frame.
// Changing tabs, switching tools or losing the selected block restores the sheet.
export function stillFullscreen(model: Model, world: World) {
  const pin = model.fullscreen;
  if (!pin || !world.sticky || model.config?.enabled === false || model.resize || model.visual) {
    return false;
  }
  const field = fieldAt(world.layout, model.field, model.recent, world.shared);
  const target = managedTarget(field, world);
  if (pin.kind === "pane") {
    return target?.kind === "pane" && target.id === pin.id && world.focused?.tab === pin.tab;
  }
  return (
    (model.mode === "whistle" || model.utilityInput === pin.id) &&
    (target?.kind === "frame" || target?.kind === "utility") &&
    target.id === pin.id &&
    (world.focused?.space ?? null) === pin.space
  );
}

export function visibleSpaces(world: World) {
  const open = new Set(world.spaces?.flatMap((space) => (space.tabs.length ? [space.id] : [])));
  const rows = Array.isArray(world.spaceRows) ? world.spaceRows.filter((id) => open.has(id)) : [];
  if (!world.spaceGroups?.length) {
    return rows;
  }
  const visible = new Set(rows);
  // A motion can arrive after Tab but before the sidebar redraws.
  const folded = new Set(world.foldedProjects);
  const grouped = [];
  for (const g of world.spaceGroups) {
    const key = headerKey(g);
    grouped.push(key);
    if (!g.path) {
      // Preserve the sidebar's machine order and don't resurrect machine-folded rows.
      if (folded.has(key)) {
        return grouped;
      }
      if (g.folded && !world.spaces?.some((space) => space.machine)) {
        return [...grouped, ...g.sessions.filter((id) => open.has(id))];
      }
      break;
    }
    const sessions = g.sessions.filter((id) => visible.delete(id) || (g.folded && open.has(id)));
    if (!folded.has(key)) {
      grouped.push(...sessions);
    }
  }
  return [...grouped, ...visible];
}

// Visual Line moves its own cursor. Never select a different terminal just to
// extend a range, or include saved Space headers and their hidden sessions.
function visibleSessions(world: World, project?: string) {
  const live = new Set(world.spaces?.map((space) => space.id));
  const members = project && new Set(world.spaceGroups?.find((g) => headerKey(g) === project)?.sessions);
  return visibleSpaces(world).filter((id) => live.has(id) && (!members || members.has(id)));
}

export function rangeRows(world: World, kind: ListKind, project?: string) {
  switch (kind) {
    case "session":
      return visibleSessions(world, project);
    case "tab":
      return openTabs(world);
    case "pane": {
      // Ticks don't have paneNavigation. panes() follows the same split order.
      if (world.paneNavigation?.visible) {
        return world.paneNavigation.visible;
      }
      const panes = world.panes.filter((p) => p.tab === world.focused?.tab);
      const zoomed = panes.find((p) => p.zoomed);
      return zoomed ? [zoomed.pane] : panes.map((p) => p.pane);
    }
    case "agent":
      return world.visibleAgents ?? [];
  }
}

// The shipped tab bar renders in model order. Normal, like tab.next/prev,
// skips settled tabs, but does not wrap at either end of the bar.
export function openTabs(world: World) {
  return (
    world.spaces
      ?.find((space) => space.id === world.focused?.space)
      ?.tabs.flatMap((tab) => (tab.settled ? [] : [tab.id])) ?? []
  );
}

// Navigation and actions share the same visible rows. An empty field can still
// offer creation, but never falls back to closing whatever has keyboard focus.
export function listTarget(world: World, block: string): Target & { items: Array<string>; index: number } {
  const tabs = block === "tabs";
  const items = tabs ? openTabs(world) : visibleSpaces(world);
  const selected = tabs ? world.focused?.tab : (world.project ?? world.focused?.space);
  const index = selected ? items.indexOf(selected) : -1;
  const id = items[index];
  if (tabs) {
    return { kind: "tab", id, items, index };
  }
  const group = id ? world.spaceGroups?.find((g) => headerKey(g) === id) : undefined;
  const firstSession = group?.sessions.find((s) => world.spaces?.some((space) => space.id === s && space.tabs.length));
  return { kind: group ? "project" : "session", id, items, index, firstSession };
}

export function nativeBrowser(target: Target | null, world: World) {
  return (
    (target?.kind === "frame" || target?.kind === "utility") &&
    target.id === "browser" &&
    world.paneNavigation?.panel?.nativeBrowser
  );
}

export function managedTarget(field: Field | null, world: World): Target | null {
  const target = targetKind(field);
  if (!target || !field) {
    return null;
  }
  if (field.kind === STOCK) {
    return listTarget(world, field.block);
  }
  if (target.kind === "agents") {
    return { ...target, id: world.selectedAgent, row: world.selectedAgentRow };
  }
  if (target.kind === "utilities") {
    const open = fieldAt(world.layout, "panel", [], world.shared)?.child;
    return { ...target, id: world.selectedUtility, open, space: world.focused?.space };
  }
  if (target.kind === "pane") {
    return { ...target, id: selectedPane(world)?.pane };
  }
  return target;
}

// Motion always starts at the outline. Actions can use a newer pointer target
// in the same field, but never substitute the selection for a vanished row.
export function actionTarget(field: Field | null, world: World): Target | null {
  const cursor = managedTarget(field, world);
  if (!cursor) {
    return null;
  }
  if (cursor.kind === "pane") {
    const hover = world.paneNavigation?.hover;
    if (hover && !world.paneNavigation?.visible?.includes(hover)) {
      return { kind: "stale" };
    }
    return { kind: "pane", id: hover ?? cursor.id };
  }
  if (cursor.kind === "utility" || cursor.kind === "frame") {
    return { ...cursor, space: world.focused?.space };
  }
  if (!cursor.items) {
    return cursor;
  }
  const tab = cursor.kind === "tab";
  const hover = tab ? world.tabHover : world.spaceHover;
  const id = hover ?? cursor.id;
  if (hover && !cursor.items.includes(hover)) {
    return { kind: "stale" };
  }
  if (tab) {
    return { kind: "tab", id, space: world.focused?.space };
  }
  const group = id ? world.spaceGroups?.find((g) => headerKey(g) === id || g.sessions.includes(id)) : undefined;
  const kind = group && headerKey(group) === id ? "project" : "session";
  // Remote sessions keep their own machine's native New session behavior.
  const standalone = group?.path === null && !world.spaces?.find((space) => space.id === id)?.machine;
  return { kind, id, path: group?.path, standalone, hover };
}

export function targetKind(field: Field | null): Target | null {
  if (field?.kind === TERMINAL && field.block === "main") {
    return { kind: "pane" };
  }
  if (field?.kind === PANEL) {
    return { kind: "frame", id: field.child };
  }
  if (field?.kind === STOCK && field.block === field.stock) {
    if (field.block === "tabs") {
      return { kind: "tab" };
    }
    if (field.block === "spaces") {
      return { kind: "session" };
    }
  }
  if (field?.kind === KEYNAV) {
    if (field.utility) {
      return { kind: "utility", id: field.block };
    }
    if (field.block === "agents" && field.mod === "sheet-side") {
      return { kind: "agents" };
    }
    if (field.block === "utilities" && field.mod === "sheet-tabs") {
      return { kind: "utilities" };
    }
  }
  return null;
}

// Global menus can be opened from another field. Pin their own destination,
// never whatever happens to be focused on the second stroke.
export function menuTarget(prefix: string, field: Field | null, world: World): Target | null {
  const space = world.focused?.space;
  if (prefix === "menu-utilities") {
    return { kind: "utilities", space };
  }
  const target = actionTarget(field, world);
  if (prefix === "menu-spaces" && field?.block !== "spaces") {
    return { kind: "workspace", space, project: world.project };
  }
  if (prefix === "menu-panes" && field?.kind !== TERMINAL) {
    return { kind: "pane", id: selectedPane(world)?.pane };
  }
  if (prefix === "menu-tabs" && field?.block !== "tabs") {
    return { kind: "tab", id: world.focused?.tab, space };
  }
  if (prefix === "menu-agents") {
    return { kind: "agents", id: target?.kind === "agents" ? target.id : null, space };
  }
  return target;
}
// Undefined means perpendicular motion. A missing item is a boundary, not
// permission to wrap. Only the layout router knows the next adjacent field.
export function listStep(target: Target, direction: string) {
  const delta = blockFor(target)?.motion[direction];
  const { items, index } = target;
  if (!delta || !items || index === undefined) {
    return;
  }
  const forward = delta > 0;
  const id = lineTarget(items, index, direction, target.kind === "tab");
  return { id, exit: forward && index >= 0 && !id };
}
