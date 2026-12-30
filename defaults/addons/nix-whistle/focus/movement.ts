import { lineTarget } from "../shared/input/focus.js";
import type { Effect, Step, Field, Model, World } from "../model.js";
import { fieldAt, terminal, neighbour, TERMINAL, STOCK, KEYNAV, PANEL } from "./fields.js";
import { blockFor, recipe, STOCK_FIELDS } from "../modes/blocks.js";
import type { Recipe } from "../modes/blocks.js";
import { headerKey } from "../shared/projects/selection.js";
import { extendSelection, startRange } from "../modes/range.js";
import { ACTIONS } from "../bindings/composition.js";
import { entryPane, listStep, visibleSpaces, listTarget, managedTarget, nativeBrowser, targetKind } from "./targets.js";
import { select, selectField, onTerminalPane, type, held, requestInput, runExternal, toField } from "./keyboard.js";

function paneMove(model: Model, world: World, direction: string): Step {
  const from = model.pane ?? world.focused?.pane;
  return held({ ...model, pane: from ?? null }, world, [
    ...(from && !(world.sticky && world.focused?.shown) ? [{ run: "pane.focus", args: { pane: from } }] : []),
    { run: "pane.go", args: { direction } },
  ]);
}

function stockMove(model: Model, world: World, field: Field & { kind: "stock" }, dir: string): Step {
  if (dir === "right" && STOCK_FIELDS[field.stock].pick === "terminal") {
    return toTerminal(model, world);
  }
  const command = STOCK_FIELDS[field.stock][dir];
  if (!command) {
    return { model, effects: [], handled: true };
  }
  return held(model, world, [{ run: command, args: {} }]);
}

const toTerminal = (model: Model, world: World) => ({
  model: onTerminalPane(model, world),
  effects: [],
  handled: true,
});

export function perform(model: Model, world: World, field: Field | null, action: Recipe | undefined): Step {
  if (!action) {
    return held(model, world, []);
  }
  if ("range" in action) {
    return startRange(model, world, action.range);
  }
  if ("fullscreen" in action) {
    return held({ ...model, fullscreen: model.fullscreen ? undefined : action.fullscreen }, world, []);
  }
  if ("keynav" in action) {
    return field ? toField(model, world, field, action.keynav) : held(model, world, []);
  }
  if ("terminal" in action) {
    return toTerminal(model, world);
  }
  if ("focus" in action) {
    if (action.focus === "main") {
      return enterPane(model, world);
    }
    const selected = action.focus && select(model, world, action.focus);
    return held(selected || model, world, []);
  }
  if ("session" in action) {
    const picked = selectListItem(model, world, "spaces", action.session);
    return { ...picked, model: onTerminalPane(picked.model, world) };
  }
  if ("overlay" in action || "setShared" in action) {
    return held(model, world, [action]);
  }
  return runExternal(model, world, action);
}

export function selectListItem(model: Model, world: World, block: string, id: string | undefined): Step {
  const target = id && select(model, world, block);
  if (!target) {
    return held(model, world, []);
  }
  if (block === "tabs") {
    return held(target, world, [{ run: "tab.select", args: { id } }]);
  }
  const header = world.spaceGroups?.some((g) => headerKey(g) === id);
  const effects: Array<Effect> = [{ setShared: "nix-whistle.project", value: header ? id : null }];
  if (!header) {
    effects.push({ run: "space.select", args: { id } });
  }
  return held(target, world, effects);
}

export function enterList(model: Model, world: World, block: string): Step {
  const { id, items } = listTarget(world, block);
  if (!id) {
    return selectListItem(model, world, block, items[0]);
  }
  return held(select(model, world, block) ?? model, world, []);
}

function enterPane(model: Model, world: World, pane: string | null | undefined = entryPane(world)): Step {
  const target = pane && select(model, world, "main");
  const effects = target && pane !== world.focused?.pane ? [{ run: "pane.focus", args: { pane } }] : [];
  return held(target ? { ...target, pane } : model, world, effects);
}

export function jumpToEdge(model: Model, world: World, edge: string): Step {
  if (edge === "row-start" || edge === "row-end") {
    const field = fieldAt(world.layout, model.field, model.recent, world.shared);
    return !model.visual && field?.kind === KEYNAV && blockFor(managedTarget(field, world))?.move === "grid"
      ? toField(model, world, field, edge)
      : held(model, world, []);
  }
  if (model.visual) {
    return extendSelection(model, model.visual, edge === "first" ? 0 : model.visual.rows.length - 1);
  }
  const field = fieldAt(world.layout, model.field, model.recent, world.shared);
  const target = managedTarget(field, world);
  if (target?.items && field) {
    return selectListItem(model, world, field.block, lineTarget(target.items, target.index ?? -1, edge));
  }
  if (field?.kind === KEYNAV && blockFor(target)?.move) {
    return toField(model, world, field, edge);
  }
  return held(model, world, []);
}

function managedMove(model: Model, world: World, field: Field | null, dir: string): Step | null {
  const cursor = managedTarget(field, world);
  const panel = world.paneNavigation?.panel;
  if (cursor?.kind === "pane" && panel?.adjacent && dir === panel.direction) {
    const target = select(model, world, "panel");
    if (target?.field === "panel") {
      return held(target, world, []);
    }
  }
  if (field?.kind === PANEL || nativeBrowser(cursor, world)) {
    const stacked = panel?.direction === "down";
    if (dir === "up" && !stacked) {
      const strip = fieldAt(world.layout, "utilities", model.recent, world.shared);
      if (strip) {
        return toField(selectField(model, world, strip), world, strip, "current");
      }
    }
    if (dir === "left" || (stacked && dir === "up")) {
      if ((stacked && dir === "left") || !entryPane(world)) {
        return enterList(model, world, "spaces");
      }
      return enterPane(model, world);
    }
    return held(model, world, []);
  }
  if (cursor?.kind === "pane" && (dir === "left" || dir === "up") && world.paneNavigation?.edges?.[dir]) {
    if (dir !== "left") {
      return enterList(model, world, "tabs");
    }
    // Crossing from a pane follows its session, not a header left behind by
    // browsing. A folded session is represented by its own Space header.
    const active = world.focused?.space;
    const group = active ? world.spaceGroups?.find((g) => g.sessions.includes(active)) : undefined;
    const key = group && headerKey(group);
    const project = key && world.foldedProjects?.includes(key) ? key : null;
    if (active && visibleSpaces(world).includes(project ?? active)) {
      return held(select(model, world, "spaces") ?? model, world, [
        { setShared: "nix-whistle.project", value: project },
      ]);
    }
    return enterList(model, world, "spaces");
  }
  if (field && cursor?.items) {
    const tabs = cursor.kind === "tab";
    if (dir === (tabs ? "down" : "right")) {
      return enterPane(model, world);
    }
    const next = listStep(cursor, dir);
    if (!next) {
      return null;
    }
    if (next.exit && (tabs || world.agentRows)) {
      const block = tabs ? "utilities" : "agents";
      const target = fieldAt(world.layout, block, model.recent, world.shared);
      if (target && targetKind(target)?.kind === block) {
        return toField(selectField(model, world, target), world, target, `enter-from-${field.block}`);
      }
    }
    return selectListItem(model, world, field.block, next.id);
  }
  if (cursor?.kind === "utilities" && dir === "down") {
    const target = select(model, world, "panel");
    return target?.field === "panel"
      ? held(target, world, [])
      : enterPane(model, world, world.paneNavigation?.topRight);
  }
  if (cursor?.kind === "agents" && dir === "right") {
    return enterPane(model, world);
  }
  return null;
}

export function ownKey(model: Model, world: World, action: string): Step {
  const own = ACTIONS[action];
  const done = { model, effects: [], handled: true };
  const field = fieldAt(world.layout, model.field, model.recent, world.shared);
  if (own.kind === "type") {
    return requestInput(model, world, field);
  }
  if (own.kind === "field") {
    if (!model.field) {
      return done;
    }
    const next = neighbour(world.layout, model.field, own.dir, model.recent, world.shared, model.config?.nav);
    if (world.sticky && !model.config?.nav?.[model.field]?.[own.dir]) {
      const panel = world.paneNavigation?.panel;
      if (field?.kind === TERMINAL && panel?.direction === own.dir) {
        const frame = select(model, world, "panel");
        if (frame?.field === "panel") {
          return held(frame, world, []);
        }
      }
      if (field?.kind === PANEL || field?.utility) {
        const frame = fieldAt(world.layout, "panel", model.recent, world.shared);
        if (frame?.kind === PANEL) {
          return managedMove(model, world, frame, own.dir) ?? done;
        }
      }
      if (next?.utility) {
        return panel?.direction === "down" && own.dir === "right"
          ? done
          : held(select(model, world, "panel") ?? model, world, []);
      }
    }
    return { ...done, model: (next && select(model, world, next.block)) || model };
  }
  if (world.sticky && (own.kind === "pick" || own.kind === "cancel")) {
    const target = managedTarget(field, world);
    if (target) {
      return perform(model, world, field, recipe(target, own.kind, world));
    }
  }
  if (world.sticky && own.kind === "move") {
    const motion = managedMove(model, world, field, own.dir);
    if (motion) {
      return motion;
    }
  }
  if (field?.kind === KEYNAV && (own.kind === "pick" || own.kind === "move")) {
    return toField(model, world, field, own.dir ?? "pick");
  }
  if (own.kind === "pick") {
    if (!field || field.kind === TERMINAL) {
      return world.sticky ? done : { ...type(model, world), handled: true };
    }
    return field.kind === STOCK && STOCK_FIELDS[field.stock].pick === "terminal" ? toTerminal(model, world) : done;
  }
  if (own.kind !== "move") {
    return done;
  } // cancel: nothing pending
  // A move acts inside the field; with none selected, the terminal stands in.
  const t = field ? null : terminal(world.layout, model.recent);
  if (field?.kind === TERMINAL) {
    return paneMove(model, world, own.dir);
  }
  if (field?.kind === STOCK) {
    return stockMove(model, world, field, own.dir);
  }
  if (t) {
    return paneMove(selectField(model, world, t), world, own.dir);
  }
  return { model, effects: [], handled: false };
}
