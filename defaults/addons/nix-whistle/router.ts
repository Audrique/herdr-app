// One input produces the next model and ordered effects. Only main.ts may run them.
import type { Notice, Filter, Subscriptions } from "../../types/whistle.js";
import type { Run, Step, Input, UserConfig, Model, World } from "./model.js";
import {
  fieldAt,
  forInput,
  TERMINAL,
  has,
  showing,
  reveal,
  hideTarget,
  within,
  terminalOutside,
} from "./focus/fields.js";
import { canonicalKey } from "./shared/whistle/keys.js";
import { recipe, reviewsPulls } from "./modes/blocks.js";
import { currentRange, rangeKey } from "./modes/range.js";
import { resizeKey, resizeTarget } from "./modes/resize.js";
import {
  readFile,
  groupAt,
  DEFAULTS,
  USER,
  BLOCK_VERBS,
  JUMP_VERBS,
  KEEP_MODE,
  verbAndBlock,
  runsAs,
  switchMod,
  keepMapping,
} from "./bindings/composition.js";
import { parseCommand, KEPT_INERT } from "./bindings/commands.js";
import { fieldKeys, sequenceEnd, sequenceStarted } from "./bindings/sequences.js";
import { actionFor } from "./bindings/preferences.js";
import { openGuide } from "./publication/guide.js";
import { anchor, WHISTLE } from "./focus/anchors.js";
import { offered } from "./publication/hints.js";
import { raised } from "./model.js";
import { filterOf } from "./publication/events.js";
import { openTabs, managedTarget, actionTarget, targetKind, menuTarget, stillFullscreen } from "./focus/targets.js";
import { configured } from "./bindings/profile.js";
import {
  subscribersOf,
  told,
  statePublished,
  publish,
  inertPublished,
  publishKeynav,
  SUBSCRIBERS,
  state,
} from "./publication/state.js";
import {
  select,
  selectField,
  onTerminalPane,
  whistle,
  onTerminal,
  type,
  held,
  requestInput,
  runExternal,
  toField,
  fieldsChecked,
  stillThere,
  tick,
} from "./focus/keyboard.js";
import { perform, selectListItem, enterList, jumpToEdge, ownKey } from "./focus/movement.js";
import { menuAction } from "./bindings/menu.js";

const WAIT_MS = 1500;

function runMapping(model: Model, world: World, action: Run): Step {
  return action.run.startsWith("whistle.")
    ? whistleMapping(model, world, action.run.slice(8), action.args?.block)
    : runExternal(model, world, action);
}

// A key or mapping that raised an event and did nothing else.
const raising = (model: Model, event: Notice): Step => ({ model: raised(model, event), effects: [], handled: true });
const revealing = (world: World, block: string) =>
  reveal(world.layout, block).map((r) =>
    r.show
      ? { run: "layout.show", args: { id: r.show } }
      : { run: "layout.select", args: { stack: r.stack, child: r.child } },
  );

function cantSelect(world: World, block: string) {
  const reason = !has(world.layout, block) ? "missing" : !showing(world.layout, block) ? "hidden" : "no-field";
  return { kind: "cant-select", block, reason, text: `${block} can't be selected now` };
}

// Why a verb can't run on block now, as the event to raise, or null when it can.
function cantRun(model: Model, world: World, v: string, block: string) {
  if (v === "field") {
    return select(model, world, block) ? null : cantSelect(world, block);
  }
  return has(world.layout, block)
    ? null
    : { kind: "verb-failed", block, reason: "missing", text: `No ${block} in this layout` };
}

// whistle.toggle on a block the layout has: hidden if it shows (a field selected in it moves to
// the terminal outside), else shown, without selecting it.
function toggled(model: Model, world: World, block: string): Step {
  if (!showing(world.layout, block)) {
    return { model, effects: revealing(world, block) };
  }
  const target = hideTarget(world.layout, block);
  if (!target) {
    return raising(model, cantSelect(world, block));
  }
  let m = model;
  if (model.field && within(world.layout, target, model.field)) {
    const t = terminalOutside(world.layout, target, model.recent);
    m = t ? selectField(model, world, t) : { ...model, field: null };
  }
  return { model: m, effects: [{ run: "layout.hide", args: { id: target } }] };
}

// A whistle.<verb> from a mapping (docs/contracts/commands.md), in WHISTLE.
function whistleMapping(model: Model, world: World, v: string, block?: string): Step {
  if (!BLOCK_VERBS.includes(v)) {
    return { ...command(model, world, v), handled: true };
  }
  if (!block) {
    return unknown(model, v);
  }
  if (v === "field") {
    const m = select(model, world, block);
    return m ? { model: m, effects: [], handled: true } : raising(model, cantSelect(world, block));
  }
  const why = cantRun(model, world, v, block);
  if (why) {
    return raising(model, why);
  }
  if (v === "toggle") {
    const t = toggled(model, world, block);
    return held(t.model, world, t.effects);
  }
  const m = select(model, world, block);
  if (m && world.sticky && block === "spaces" && !world.focused?.space) {
    return enterList(m, world, block);
  }
  return held(m ?? { ...model, waitFor: { block, until: world.now + WAIT_MS } }, world, revealing(world, block));
}

function jump(model: Model, world: World, { verb, block }: { verb: string; block: string }): Step {
  const v = runsAs(verb);
  if (model.mode === "whistle") {
    return whistleMapping(sequenceEnd(model), world, v, block);
  }
  const why = cantRun(model, world, v, block);
  if (why) {
    return { model: raised(model, why), effects: [] };
  }
  if (verb === KEEP_MODE) {
    return toggled(model, world, block);
  }
  const out = whistleMapping({ ...onTerminalPane(model, world), mode: "whistle" }, world, v, block);
  return held(
    out.model,
    world,
    out.effects.filter((e) => !("focusAnchor" in e)),
  );
}

// Edit a fresh draft, never the last good config: the file on disk may now be
// missing or broken. Keep its exact bytes as the write precondition.
function userWrite(model: Model, world: World, change: (draft: UserConfig) => string | void): Step {
  const expected = world.configFiles?.user;
  if (expected === undefined) {
    return { model: raised(model, { kind: "settings-unread", text: "whistle.json isn't read yet" }), effects: [] };
  }
  const { good, broken } = readFile(null, expected);
  const draft = good?.json ?? {};
  const detail = broken || change(draft);
  if (detail) {
    const text = broken ? `whistle.json ${detail}; fix it first` : detail;
    return { model: raised(model, { kind: "settings-broken", detail, text }), effects: [] };
  }
  return { model, effects: [{ write: USER, text: `${JSON.stringify(draft, null, 2)}\n`, expected }] };
}

const setEnabled = (model: Model, world: World, enabled: boolean): Step =>
  userWrite(model, world, (draft) => {
    draft.enabled = enabled;
  });

const failed = (model: Model, c: string, error: string): Step => ({
  model: raised(model, { kind: "command-failed", command: `${WHISTLE}.${c}`, error, text: error }),
  effects: [],
});

const unknown = (model: Model, c: string) => failed(model, c, `unknown whistle command ${WHISTLE}.${c}`);

function keepMod(
  model: Model,
  world: World,
  c: string,
  { mod, keys: written }: { mod: string; keys: Array<string> },
): Step {
  const keys = written.map((key) => canonicalKey(key, world.platform ?? null)).filter((key) => key !== null);
  const value = keys.length === written.length ? offered(world, mod, keys) : undefined;
  if (value === undefined) {
    return failed(model, c, `${mod} maps nothing at ${written.join(" ")}`);
  }
  return userWrite(model, world, (draft) => keepMapping(draft, keys, value));
}

// In WHISTLE, back to TYPE before out (whistle switches off).
function leaving(model: Model, world: World, out: (model: Model) => Step): Step {
  if (model.mode !== "whistle") {
    return out(model);
  }
  const t = type(model, world);
  const o = out(t.model);
  return { model: o.model, effects: [...t.effects, ...o.effects] };
}

// The subscriptions changed to next: the write of them, if they changed.
function subscribed(model: Model, world: World, next: Subscriptions): Step {
  if (JSON.stringify(next) === JSON.stringify(subscribersOf(world))) {
    return { model, effects: [] };
  }
  return { model, effects: [{ setShared: SUBSCRIBERS, value: next }] };
}

function subscribe(model: Model, world: World, arg: Filter & { mod: string }): Step {
  return subscribed(model, world, { ...subscribersOf(world), [arg.mod]: filterOf(arg) });
}

// whistle.unsubscribe:<mod>: the mod's filter removed.
function unsubscribe(model: Model, world: World, mod: string): Step {
  const { [mod]: _gone, ...rest } = subscribersOf(world);
  return subscribed(model, world, rest);
}

function command(model: Model, world: World, c: string, p = parseCommand(c)): Step {
  const none = { model, effects: [] };
  const inWhistle = model.mode === "whistle";
  const normal =
    model.resize || model.visual
      ? { model: { ...sequenceEnd(model), resize: null, visual: undefined }, effects: [] }
      : none;
  if (
    model.utilityInput &&
    p &&
    ["mode", "switch-mode", "resize", "first", "last", "row-start", "row-end"].includes(p.name)
  ) {
    return none;
  }
  switch (p?.name) {
    case "on":
      return setEnabled(model, world, true);
    case "off":
      return leaving(model, world, (m) => setEnabled(m, world, false));
    case "switch-mode":
      return model.resize || model.visual ? normal : inWhistle ? type(model, world) : whistle(model, world);
    case "mode":
      return p.arg === "type" ? (inWhistle ? type(model, world) : none) : inWhistle ? normal : whistle(model, world);
    case "shortcuts":
      // Recheck the live mode and binding. A delayed click must never
      // execute a remapped question mark or type into an editor.
      return (
        (inWhistle && openGuide(model, world, fieldAt(world.layout, model.field, model.recent, world.shared))) || none
      );
    case "resize": {
      const target = world.sticky && inWhistle && resizeTarget(model, world);
      if (!target || model.visual) {
        return none;
      }
      const { kind, id, tab, space } = target;
      return {
        model: { ...sequenceEnd(model), visual: undefined, resize: { kind, id, tab, space, px: p.arg } },
        effects: [],
      };
    }
    case "row-start":
    case "row-end":
    case "first":
    case "last":
      return world.sticky && inWhistle && !model.resize ? jumpToEdge(sequenceEnd(model), world, p.name) : none;
    case "agents-up":
      return world.sticky && inWhistle && !model.resize && model.field === "agents"
        ? enterList(model, world, "spaces")
        : none;
    case "utility-input": {
      // A focused editor takes native input, while the terminal guard keeps
      // its prior mode. Don't run type(): that would focus the PTY.
      const field = fieldAt(world.layout, p.arg, model.recent, world.shared);
      if (!world.sticky || !field?.utility) {
        return none;
      }
      const target = selectField(sequenceEnd(model), world, field);
      return { model: { ...target, resize: null, utilityInput: p.arg }, effects: [] };
    }
    case "utility-blur":
    case "utility-release": {
      // The leave shortcut always returns to navigation, including when
      // Browser was opened with the mouse from a typing terminal.
      const mode = p.name === "utility-release" ? "whistle" : model.mode;
      return model.utilityInput === p.arg ? { model: { ...model, mode, utilityInput: null }, effects: [] } : none;
    }
    case "utilities-left":
      return world.sticky && inWhistle && !model.resize && model.field === "utilities"
        ? selectListItem(model, world, "tabs", openTabs(world).at(-1))
        : none;
    case "mappings-on":
    case "mappings-off":
      return userWrite(model, world, (draft) => switchMod(draft, p.arg, p.name === "mappings-on"));
    case "keep-mapping":
      return keepMod(model, world, c, p.arg);
    case "subscribe":
      return subscribe(model, world, p.arg);
    case "unsubscribe":
      return unsubscribe(model, world, p.arg);
    default:
      return unknown(model, c);
  }
}

// A key pressed in WHISTLE.
function key(model: Model, world: World, name: string, repeat?: boolean): Step {
  const checked = fieldsChecked(model, world);
  if (!checked.config) {
    return { model: checked, effects: [], handled: false };
  }
  const ready = { ...checked, config: checked.config };
  const field = fieldAt(world.layout, ready.field, ready.recent, world.shared);
  const stroke = fieldKeys(ready.config, field, world.platform).press(name, ready.sequence);
  const { act, sequence, action, review } = stroke;
  // A held activation must not select a second action in the view it just opened.
  if (repeat && world.sticky && (act?.own === "pick" || action === "close")) {
    return held(ready, world, []);
  }
  if (action === "guide") {
    const show = openGuide(ready, world, field);
    if (show) {
      return show;
    }
  }
  if (ready.resize) {
    return ready.config.own[name] === "type" ? requestInput(ready, world, field) : resizeKey(ready, world, name);
  }
  if (ready.fullscreen && !ready.sequence && act?.own === "cancel") {
    return held({ ...ready, fullscreen: undefined }, world, []);
  }
  // Don't turn the first key after a utility disappears into a pane command.
  if (world.sticky && ready.field && !field) {
    return held(stillThere(ready, world), world, []);
  }
  if (
    world.sticky &&
    !ready.visual &&
    ready.config.own[name] === "type" &&
    !groupAt(ready.config.map, ready.sequence)?.map?.[name]
  ) {
    return requestInput(ready, world, field);
  }
  if (ready.visual) {
    const range = rangeKey(ready, ready.visual, name, stroke);
    if (range) {
      return range;
    }
  }
  if (world.sticky && field && review && reviewsPulls(targetKind(field))) {
    return toField(ready, world, field, review);
  }
  if (world.sticky && action && action !== "guide") {
    const cursor = action === "visual" || action === "fold" || action === "expand" || action === "fullscreen";
    const target = cursor ? managedTarget(field, world) : actionTarget(field, world);
    if (target) {
      return perform(ready, world, field, recipe(target, action, world));
    }
  }
  let m: Model = act?.flash
    ? raised(ready, { kind: "key-unmapped", keys: [...(ready.sequence ?? []), name], text: act.flash })
    : ready;
  if (ready.sequence?.length && !sequence?.length) {
    m = sequenceEnd(m, act?.run ? "ran" : act?.flash ? "unmapped" : "left");
  } else {
    m = { ...m, sequence };
  }
  if (!ready.sequence?.length && sequence?.length) {
    m = raised(m, sequenceStarted(sequence, groupAt(ready.config.map, sequence)?.name ?? null));
    const menu = actionFor(ready.config.bindings.normal, name);
    if (world.sticky && menu?.startsWith("menu-")) {
      m = { ...m, menuTarget: menuTarget(menu, field, world) };
    }
  }
  if (!act) {
    return { model: m, effects: [], handled: false };
  }
  if (act.declared !== undefined) {
    return field ? toField(m, world, field, `key-${act.declared}`) : held(m, world, []);
  }
  if (act.run?.source === DEFAULTS && ready.menuTarget) {
    const action = menuAction(world, ready.menuTarget, act.run);
    return action && "run" in action ? runMapping(m, world, action) : perform(m, world, null, action);
  }
  if (world.sticky && act.run?.source === DEFAULTS && act.run.run === "terminal.scroll") {
    if (field?.utility) {
      return toField(m, world, field, Number(act.run.args?.pages) < 0 ? "page-up" : "page-down");
    }
    if (field?.kind !== TERMINAL) {
      return held(m, world, []);
    }
  }
  if (act.run) {
    return runMapping(m, world, act.run);
  }
  if (act.own) {
    return ownKey(m, world, act.own);
  }
  return { model: m, effects: [], handled: true };
}

// The key Herdr binds to action as it resolves from a terminal: terminal, a layout, global.
const rank = (s: string) => (s === "terminal" ? 0 : s.startsWith("layout") ? 1 : s === "global" ? 2 : 9);
function boundKey(world: World, action: string) {
  const found = (world.keys ?? [])
    .filter((k) => k.action === action && rank(k.section) < 9)
    .sort((a, b) => rank(a.section) - rank(b.section));
  return found[0]?.keys ?? null;
}

function jumpTarget(command: string | undefined) {
  if (command) {
    const { verb, block } = verbAndBlock(command);
    if (block !== null && JUMP_VERBS.includes(verb)) {
      return { verb, block };
    }
  }
  return null;
}

// The commands that go to WHISTLE: inert or switched off, their keys type through.
const TO_WHISTLE = new Set(["switch-mode", "mode:whistle"]);

// Inert or switched off: no WHISTLE, and the switch key, mode:whistle and jump keys type
// through into the focused terminal; every key and command goes on.
function standAside(model: Model, input: Input, world: World): Step {
  if (model.mode === "whistle") {
    return { ...type(model, world), handled: false };
  }
  const m: Model = { ...model, mode: "type", holdUntil: 0 };
  if (input.command && (TO_WHISTLE.has(input.command) || jumpTarget(input.command))) {
    return typeThrough(m, world, input.command);
  }
  return { model: m, effects: [], handled: false };
}

function typeThrough(model: Model, world: World, command: string): Step {
  const k = boundKey(world, `${WHISTLE}.${command}`),
    t = world.focused?.terminal;
  return { model, effects: k && t ? [{ typeKey: k, terminal: t }] : [] };
}

export function step(model: Model, input: Input, source: World): Step {
  const world = { ...source, layout: forInput(source.layout) };
  const role = anchor(world.layout, world.props);
  if (role === "inactive") {
    return { model, effects: [], handled: false };
  }
  if (role !== "active") {
    return inertPublished(told(stepped(model, input, world, true), world, role), world, role);
  }
  const m = model.told
    ? raised(
        { ...model, told: null, inertRaised: null, published: null, publicSent: {} },
        { kind: "whistle-active", text: "Whistle runs" },
      )
    : model;
  // The state to compare with: the one published before, else (none yet) the one before this
  // step, so a fresh copy's first step that switches the mode still raises mode-switched.
  const before = statePublished(m, world) ?? state(configured(m, world), world);
  return publish(stepped(m, input, world, false), world, model.eventSeq ?? 0, before);
}

function stepped(model: Model, input: Input, world: World, inactive: boolean): Step {
  // A write's outcome counts whether or not whistle is inert now.
  if ("wrote" in input) {
    if (input.wrote !== USER || input.ok) {
      return { model, effects: [] };
    }
    const error = input.error ?? "unknown error";
    return {
      model: raised(model, { kind: "settings-write-failed", error, text: `couldn't write whistle.json: ${error}` }),
      effects: [],
    };
  }
  if (inactive) {
    const parsed = parseCommand(input.command);
    return input.command && parsed?.when === KEPT_INERT
      ? command(model, world, input.command, parsed)
      : standAside(model, input, world);
  }
  const out = running(model, input, world);
  if (out.model.fullscreen && !stillFullscreen(out.model, world)) {
    out.model = { ...out.model, fullscreen: undefined };
  }
  return publishKeynav(out, world);
}

// A step while whistle runs, then keynav told which field is selected.
function running(model: Model, input: Input, world: World): Step {
  const stroke = "key" in input || input.command?.startsWith("key-");
  const previous = model.files.bindings;
  model = configured(model, world);
  if (model.fullscreen && !stillFullscreen(model, world)) {
    // A stroke intended for the old fullscreen view cannot act on its replacement.
    model = { ...sequenceEnd(model), fullscreen: undefined };
    if (stroke) {
      return held(model, world, []);
    }
  }
  // A second stroke from the old menu must never reach a new action.
  if (model.sequence && model.files.bindings !== previous) {
    model = sequenceEnd(model);
    if (stroke) {
      return held(model, world, []);
    }
  }
  if (
    model.utilityInput &&
    (!world.sticky ||
      input.terminalSelected ||
      !fieldAt(world.layout, model.utilityInput, model.recent, world.shared)?.utility)
  ) {
    model = { ...model, utilityInput: null };
  }
  if (world.sticky && model.mode === "whistle") {
    if (model.visual && !currentRange(model, model.visual, world)) {
      model = { ...sequenceEnd(model), visual: undefined };
      if (stroke) {
        return held(model, world, []);
      }
    }
    if (input.terminalSelected) {
      model = onTerminalPane(sequenceEnd(model), world);
    }
    // Native model selection, not the keyboard owner. Read it on each key so
    // two rapid moves (or a click then i) do not start from a stale pane.
    const pane = world.focused?.pane ?? null;
    if (onTerminal(model, world) && pane !== model.pane) {
      model = { ...model, pane };
    }
    if (model.resize) {
      const target = resizeTarget(model, world);
      const { kind, id, tab, space } = model.resize;
      if (target?.kind !== kind || target.id !== id || target.tab !== tab || target.space !== space) {
        model = { ...model, resize: null };
        // Never reinterpret the stroke that discovered a lost target as
        // a Normal close, split or movement against its replacement.
        if (stroke) {
          return held(model, world, []);
        }
      }
    }
  }
  const none = { model, effects: [] };
  const c = input.command;
  const target = jumpTarget(c);
  if (typeof c === "string" && !c.startsWith("key-") && !target) {
    const parsed = parseCommand(c);
    // Invalid commands still report an error when Whistle is disabled.
    if (!parsed) {
      return unknown(model, c);
    }
    if (parsed.when || model.config?.enabled !== false) {
      return command(model, world, c, parsed);
    }
  }
  if (model.config?.enabled === false) {
    return standAside(model, input, world);
  }
  const pressed = (name: string | null | undefined) =>
    !model.utilityInput && model.mode === "whistle" && name
      ? key(model, world, name, input.repeat)
      : { ...none, handled: false };
  if (target) {
    return jump(model, world, target);
  }
  if (typeof input.command === "string" && input.command.startsWith("key-")) {
    return pressed(canonicalKey(input.command.slice(4), world.platform));
  }
  if ("key" in input) {
    return pressed(input.key);
  }
  if (input.tick) {
    return tick(model, world);
  }
  return none;
}
