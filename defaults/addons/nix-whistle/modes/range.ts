import type { Config, Model, Step, World } from "../model.js";
import type { Stroke } from "../bindings/sequences.js";
import { sequenceEnd } from "../bindings/sequences.js";
import { fieldAt } from "../focus/fields.js";
import { rangeRows, selectedPane, targetKind } from "../focus/targets.js";
import { selectedRows, toggleSkipped } from "../shared/input/visual-lines.js";
import { blockFor, visualBlocks } from "./blocks.js";
import type { RangeStart } from "./blocks.js";

type Selection = NonNullable<Model["visual"]>;

export function startRange(model: Model, world: World, { kind, id, project }: RangeStart): Step {
  const rows = rangeRows(world, kind, project);
  const anchor = project ? 0 : rows.indexOf(id);
  if (anchor < 0 || !rows.length) {
    return { model, effects: [], handled: true };
  }
  const visual = {
    kind,
    anchor,
    cursor: anchor,
    rows,
    project,
    focused: world.focused?.space,
    tab: world.focused?.tab,
  };
  return { model: { ...model, visual, resize: null }, effects: [], handled: true };
}

// IDs alone cannot prove ownership. A block can lose its keynav registration
// or be replaced while its last row snapshot is still published.
export function currentRange(model: Model, visual: Selection, world: World) {
  const { rows, kind, project, focused, tab, anchor } = visual;
  const block = visualBlocks[kind];
  const field = fieldAt(world.layout, model.field, model.recent, world.shared);
  if (model.field !== block.block || blockFor(targetKind(field)) !== block || world.focused?.space !== focused) {
    return false;
  }
  if (
    (kind === "session" && (world.project ?? undefined) !== project) ||
    ((kind === "tab" || kind === "pane") && world.focused?.tab !== tab) ||
    (kind === "pane" && selectedPane(world)?.pane !== rows[anchor]) ||
    (kind === "agent" && world.selectedAgent !== rows[anchor])
  ) {
    return false;
  }
  const current = rangeRows(world, kind, project);
  return current.length === rows.length && current.every((id, i) => id === rows[i]);
}

export function extendSelection(model: Model, visual: Selection, cursor: number): Step {
  const at = Math.max(0, Math.min(cursor, visual.rows.length - 1));
  return { model: { ...model, visual: { ...visual, cursor: at }, resize: null }, effects: [], handled: true };
}

export function rangeKey(
  model: Model & { config: Config },
  visual: Selection,
  name: string,
  { act, sequence, action }: Stroke,
): Step | undefined {
  const { motion, close } = visualBlocks[visual.kind];
  const done = { effects: [], handled: true };
  if (model.config.own[name] === "cancel" || action === "visual") {
    return { ...done, model: { ...sequenceEnd(model), visual: undefined } };
  }
  if (action === "skip") {
    return { ...done, model: { ...model, visual: toggleSkipped(visual), resize: null } };
  }
  if (act?.own && motion[act.own]) {
    return extendSelection(model, visual, visual.cursor + motion[act.own]);
  }
  if (action === "close" && selectedRows(visual).length) {
    return { model: { ...sequenceEnd(model), visual: undefined }, effects: [close(visual)], handled: true };
  }
  // Only list edges may continue into the ordinary sequence handler.
  if (
    (sequence && model.config.bindings.normal.first.includes(sequence[0])) ||
    act?.run?.run === "whistle.first" ||
    act?.run?.run === "whistle.last"
  ) {
    return;
  }
  return { ...done, model: sequenceEnd(model) };
}
