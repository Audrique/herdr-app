import type { Run, Effect, Step, Field, Model, World } from "../model.js";
import { fieldAt, fields, terminal, declaredKeys, requestKey, requestOf, TERMINAL, KEYNAV } from "./fields.js";
import { blockFor } from "../modes/blocks.js";
import { sequenceEnd } from "../bindings/sequences.js";
import { raised } from "../model.js";
import { nativeBrowser, selectedPane, targetKind } from "./targets.js";

export function select(model: Model, world: World, block: string) {
  const f = fieldAt(world.layout, block, model.recent, world.shared);
  return f ? selectField(model, world, f) : null;
}

export function selectField(model: Model, world: World, f: Field) {
  return {
    ...model,
    field: f.block,
    visual: undefined,
    utilityInput: null,
    recent: [f.block, ...model.recent.filter((b) => b !== f.block)].slice(0, 20),
    resize: f.block === model.field ? model.resize : null,
    pane: world.sticky && f.kind === TERMINAL ? (world.focused?.pane ?? null) : model.pane,
    // A field's requests count from when it was selected (keynav's request slot).
    requestAt: f.block === model.field ? model.requestAt : world.now,
  };
}

export function onTerminalPane(model: Model, world: World) {
  const t = terminal(world.layout, model.recent);
  const m = (t && select(model, world, t.block)) ?? model;
  return { ...m, pane: world.focused?.pane ?? m.pane };
}

// WHISTLE on the terminal, its pane the one the keyboard just left.
export const whistle = (model: Model, world: World): Step => ({
  model: { ...onTerminalPane(model, world), mode: "whistle" },
  effects: [{ focusAnchor: true }],
});

export const onTerminal = (model: Model, world: World) =>
  fieldAt(world.layout, model.field, model.recent, world.shared)?.kind === TERMINAL;

// Back to TYPE, the keyboard to the terminal's selected pane (else the focused one).
export function type(model: Model, world: World): Step {
  const pane = (onTerminal(model, world) && model.pane) || world.focused?.pane;
  const m = world.sticky ? sequenceEnd(model) : model;
  return {
    model: { ...m, pane: pane ?? null, mode: "type", resize: null, visual: undefined, holdUntil: 0 },
    // Refocusing the underlying pane removes a terminal.show swap.
    effects:
      pane && !(world.sticky && world.focused?.shown && pane === world.focused.pane)
        ? [{ run: "pane.focus", args: { pane } }]
        : [],
  };
}

// How long whistle holds the keyboard after moving it away (ms): Herdr can hand it back to a
// pane late, so until then the anchor takes it back instead of leaving WHISTLE.
const HOLD_MS = 600;

// The effects, then the anchor holds the keyboard for HOLD_MS (modeTick takes it back).
export const held = (model: Model, world: World, effects: Array<Effect>): Step =>
  world.sticky
    ? { model, effects, handled: true }
    : {
        model: { ...model, holdUntil: world.now + HOLD_MS },
        effects: [...effects, { focusAnchor: true }],
        handled: true,
      };

export function requestInput(model: Model, world: World, field: Field | null): Step {
  if (!world.sticky) {
    return { ...type(model, world), handled: true };
  }
  const target = targetKind(field);
  const input = blockFor(target)?.modes.input;
  const ready = sequenceEnd(model);
  if (nativeBrowser(target, world)) {
    return held(ready, world, [{ run: "browser.open", args: {} }]);
  }
  if (input === "owner" && field) {
    return toField(ready, world, field, "type");
  }
  // Preserve the main lists' shortcut back to the current terminal. A
  // noneditable inspector is not a request to type behind that inspector.
  const pane = selectedPane(world);
  if ((target && input !== "terminal") || !pane || (!pane.terminal && !world.focused?.shown)) {
    return held(ready, world, []);
  }
  return { ...type({ ...ready, pane: pane.pane }, world), handled: true };
}

// Commands that take the keyboard themselves (a dialog, a prompt): whistle doesn't hold it.
const takesKeyboard = (name: string) => /^(mod\.open|app\.)/.test(name) || /rename/.test(name);

export function runExternal(model: Model, world: World, e: Run, announce = true): Step {
  if (announce) {
    model = raised(model, { kind: "command-ran", command: e.run, text: `ran ${e.run}` });
  }
  const effects: Array<Effect> = [];
  const pane = onTerminal(model, world) && model.pane;
  if (
    /^(pane|terminal)\./.test(e.run) &&
    pane &&
    (!e.args?.pane || e.args.pane === pane) &&
    !(world.sticky && world.focused?.shown && (e.args?.pane || e.run === "terminal.scroll"))
  ) {
    effects.push({ run: "pane.focus", args: { pane } });
  }
  effects.push({ run: e.run, args: e.args });
  if (e.after === "type") {
    return { model: { ...model, mode: "type", holdUntil: world.now + HOLD_MS }, effects, handled: true };
  }
  if (takesKeyboard(e.run)) {
    return { model, effects, handled: true };
  }
  return held(model, world, effects);
}

export const toField = (model: Model, world: World, field: Field, what: string): Step =>
  runExternal(model, world, { run: `${field.mod}.keynav-${what}`, args: {} }, what.startsWith("key-"));

export function fieldsChecked(model: Model, world: World) {
  if (!world.shared && !model.fieldProblems?.length) {
    return model;
  } // no keynav state: nothing to check
  const out = [];
  for (const f of fields(world.layout, world.shared)) {
    if (f.kind !== KEYNAV) {
      continue;
    }
    for (const detail of declaredKeys(f, model.config?.own, world.platform).problems) {
      out.push({ source: "keynav", detail });
    }
  }
  return JSON.stringify(out) === JSON.stringify(model.fieldProblems ?? []) ? model : { ...model, fieldProblems: out };
}

// The shell's timer: the anchor losing or taking the keyboard.
function modeTick(model: Model, world: World): Step {
  const none = { model, effects: [] };
  if (world.sticky) {
    return none;
  }
  // After a mapping that ends in TYPE: the keyboard to the pane Herdr focused, not WHISTLE.
  if (model.mode === "type" && world.now < model.holdUntil) {
    const pane = world.anchorFocused && world.focused?.pane;
    return pane ? { model, effects: [{ run: "pane.focus", args: { pane } }] } : none;
  }
  if (model.mode === "whistle" && world.now < model.holdUntil) {
    const m = onTerminal(model, world) && world.focused?.pane ? { ...model, pane: world.focused.pane } : model;
    return { model: m, effects: world.anchorFocused ? [] : [{ focusAnchor: true }] };
  }
  if (model.mode === "whistle" && !world.anchorFocused) {
    return { model: { ...model, mode: "type", holdUntil: 0 }, effects: [] };
  }
  if (model.mode === "type" && world.anchorFocused) {
    return { ...whistle(model, world), effects: [] };
  }
  return none;
}

// A selected field that left (its block gone, or its keynav entry): the terminal instead.
export function stillThere(model: Model, world: World) {
  if (model.mode !== "whistle" || !model.field || fieldAt(world.layout, model.field, model.recent, world.shared)) {
    return model;
  }
  const t = terminal(world.layout, model.recent);
  return (t && select(model, world, t.block)) ?? { ...model, field: null };
}

function requests(model: Model, world: World) {
  if (model.mode !== "whistle" || !world.shared) {
    return model;
  }
  const f = fieldAt(world.layout, model.field, model.recent, world.shared);
  if (f?.kind !== KEYNAV) {
    return model;
  }
  const request = requestOf(world.shared[requestKey(f.key)]);
  if (!request || request.at <= (model.requestAt ?? 0)) {
    return model;
  }
  const m = { ...model, requestAt: request.at, holdUntil: world.sticky ? 0 : world.now + HOLD_MS };
  return request.after === "terminal" && terminal(world.layout, m.recent) ? onTerminalPane(m, world) : m;
}

// whistle.focus waiting for the block it showed: selected once it shows, given up at the deadline.
function waitTick(model: Model, world: World) {
  const w = model.waitFor;
  if (!w) {
    return model;
  }
  if (model.mode !== "whistle" || world.now > w.until) {
    return { ...model, waitFor: null };
  }
  const m = select(model, world, w.block);
  return m ? { ...m, waitFor: null } : model;
}

export function tick(model: Model, world: World): Step {
  const current = requests(stillThere(model, world), world);
  return modeTick(waitTick(fieldsChecked(current, world), world), world);
}
