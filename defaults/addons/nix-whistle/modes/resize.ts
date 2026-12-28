import type { Model, Config, World, Step } from "../model.js";
import { fieldAt, within } from "../focus/fields.js";
import { selectedPane, targetKind } from "../focus/targets.js";
import { actionFor } from "../bindings/preferences.js";
import { blockFor, resizeDirections } from "./blocks.js";

export function resizeTarget(model: Model, world: World) {
  const field = fieldAt(world.layout, model.field, model.recent, world.shared);
  const target = targetKind(field);
  const kind = blockFor(target)?.modes.divider;
  if (kind === "panel" && target?.id && within(world.layout, "panel", target.id)) {
    return { kind, id: target.id, space: world.focused?.space ?? undefined } as const;
  }
  if (kind === "pane") {
    const pane = selectedPane(world);
    return pane && !pane.zoomed ? ({ kind, id: pane.pane, tab: pane.tab } as const) : null;
  }
  if (kind !== "sidebar" || !field || !within(world.layout, "sidebar", field.block)) {
    return null;
  }
  const sidebar = world.layout?.children?.find((n) => n.id === "sidebar" && !n.hidden);
  const width = sidebar?.size?.px;
  return sidebar && width !== undefined && Number.isFinite(width)
    ? { kind: "sidebar" as const, id: sidebar.id, width, min: sidebar.min, max: sidebar.max }
    : null;
}

export function resizeKey(model: Model & { config: Config }, world: World, key: string): Step {
  const done = { model, effects: [], handled: true };
  const direction = actionFor(model.config.bindings.resize, key);
  const resize = model.resize;
  if (!direction || !resize || !resizeDirections[resize.kind].includes(direction)) {
    return done;
  }
  const target = resizeTarget(model, world);
  if (target?.kind === "panel") {
    return { ...done, effects: [{ run: "layout.resize-panel", args: { id: target.id, direction, px: resize.px } }] };
  }
  if (target?.kind === "pane") {
    return { ...done, effects: [{ run: "pane.resize", args: { pane: target.id, direction, px: resize.px } }] };
  }
  if (target?.kind !== "sidebar") {
    return done;
  }
  const width = target.width + (direction === "left" ? -resize.px : resize.px);
  const px = Math.max(target.min ?? 0, Math.min(target.max ?? Infinity, width));
  return px === target.width ? done : { ...done, effects: [{ run: "layout.resize", args: { id: target.id, px } }] };
}
