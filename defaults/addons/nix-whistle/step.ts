// Whistle's core (ADR 0004): step(model, input, world) -> { model, effects, handled }.
// Pure and synchronous: it imports nothing from `herdr`, never awaits, and never changes the
// model it is given. main.js (the shell) reads Herdr into `world`, calls step, and carries out
// the effects.
//
// Whistle decides no looks (ADR 0006): it publishes facts (the whistle state and the public keys
// PUBLIC) and takes commands; clients such as whistle-ui show them.
//
// model: { mode: "type" | "whistle", field: block id | null, recent: block ids (the field used
//          last first), pane: the terminal's selected pane | null, holdUntil: ms until which
//          whistle holds the keyboard (in WHISTLE: for the anchor; in TYPE, after a mapping that
//          ends in TYPE: for the terminal Herdr focused),
//          files: { defaults, user }: mappings.json's and whistle.json's last good versions
//          ({ text, json } | null), config: the layers composed (config.js),
//          problems: config problems [{ source, detail }] (a mod's under its
//          name), conflicts, overrides: mapping conflicts and the keys mapped
//          over mods' (config.js), mods: the shown layout's mods that offer mappings
//          [{ name, on }],
//          sequence: the key sequence so far (["w"]) | null,
//          keynavActive: what whistle last wrote as shared("keynav").active, requestAt: the
//          selected field's requests count after this ms, fieldProblems: keynav fields'
//          problems [{ source: "keynav", detail }],
//          told: why whistle is inert, as the notification this copy posted said it | null,
//          published: the whistle state last
//          published (state() below, as JSON) | null, publicSent: the public keys (PUBLIC)
//          last written, as JSON ({ hints, events, config }; null: not yet),
//          events: the last EVENTS_KEPT events [{ seq, kind, groups, text, ...data }]
//          (events.js raised()), eventSeq: the last event's seq (0: none yet),
//          inertRaised: the problem of the whistle-inert event this copy raised | null }
//
// input: { command: "switch-mode" }      a whistle.<command>[:<argument>] from Herdr (keys.json,
//                                          run()): "mode:type", 'keep-mapping:{"mod":…}'
//                                          (commands.js parseCommand)
//        { command: "key-<key>" }          an explicit key binding, as if pressed
//        { command: "<verb>:<block>" }     a jump key (ADR 0007): "whistle.focus:agents"
//        { key: "ctrl-l" }                 a key pressed on the anchor in WHISTLE (keynames.js)
//        { tick: true }                    the shell's timer; world.now and world.anchorFocused
//                                          say what changed (a click away, a late focus)
//        { wrote: path, ok, error }        a write effect's outcome
//        { ran: command, ok: false, error }  a run effect that threw (a command-failed event;
//                                            today's Herdr doesn't throw, it shows its own
//                                            error toast)
//
// world: { now: ms, layout: Herdr's layout tree (null: unknown), focused: { pane, terminal } | null,
//          panes: [{ pane, title, program }], anchorFocused: whether the anchor holds the keyboard,
//          keys: Herdr's effective bindings [{ section, keys, action }] for command passthrough,
//          keysText: keys.json for diagnostics (null: no file, undefined: not read yet),
//          folder: this copy's folder, copies: shared("whistle.copies") (inert.js),
//          platform: "macos" | "linux" | "windows", herdr: Herdr's version,
//          configFiles: { defaults: mappings.json, user: whistle.json, bindings: decoded client keys } as texts (null: no
//                         file, undefined: not read yet),
//          commands: Herdr's commands [{ name, args }] | null (unknown: not checked),
//          shared: keynav's shared state by key ("keynav", and each shown
//                  mod block's "keynav.field:<key>" and "keynav.request:<key>"),
//          props: this copy's block props (props()), which tell the copies of the layout's
//                 whistle blocks apart | undefined (unknown),
//          state: shared("whistle"), the whistle state as last published, by whichever copy
//                 | null (Herdr makes a new copy whenever the layout changes or shows again),
//          subscribers: shared("whistle.subscribers"), the subscriptions ({ [mod]: { groups?,
//                       kinds? } }) as a copy last wrote them | null }
//
// effects, a closed set of data:
//   { run: "<command>", args }          run a Herdr command (or a mod's: a push to a
//                                       subscriber, "<mod>.whistle-event:<event>")
//   { focusAnchor: true }                  the anchor takes the keyboard
//   { setShared: key, value }           set shared state; step adds the public keys (PUBLIC)
//                                       that changed, then { setShared: "whistle" } last
//                                       whenever the whistle state changes (state())
//   { write: USER, text, expected }     update whistle.json if it still matches the last read;
//                                       the outcome comes back as { wrote }
//   { typeKey: key, terminal }          type a key into a terminal
//   { notify: { title, body, level } }  post a Herdr notification (notify())
//
// handled: for a key, whether whistle used it (else it goes on to whatever else wants it).

import type { LayoutNode, WhistleState } from "../../frontend.js";
import type { OverlaySpec } from "herdr";
import type {
  Config,
  Run,
  Effect,
  Step,
  Input,
  Mapping,
  UserConfig,
  Problem,
  Conflict,
  Notice,
  Filter,
  Subscriptions,
  Inert,
  Field,
  SpaceGroup,
  Target,
  Model,
  World,
} from "../../types/whistle.js";
import {
  fieldAt,
  fields,
  forInput,
  terminal,
  neighbour,
  eachNode,
  declaredKeys,
  requestKey,
  requestOf,
  AFTER_TERMINAL,
  TERMINAL,
  STOCK,
  STOCK_FIELDS,
  KEYNAV,
  PANEL,
  KEYNAV_V,
  has,
  showing,
  reveal,
  hideTarget,
  within,
  terminalOutside,
} from "./fields.js";
import { canonicalKey, keyLabel } from "./keynames.js";
import { availableUtilities } from "./utilities.js";
import { capabilities, hasSelection, visualBlocks, listStep, spaceDialog, STANDALONE } from "./capabilities.js";
import type { ListKind } from "./capabilities.js";
import {
  compose,
  readFile,
  groupAt,
  isGroup,
  ACTIONS,
  SAFETY,
  DEFAULTS,
  USER,
  LAYOUT,
  MODS,
  BLOCK_VERBS,
  JUMP_VERBS,
  KEEP_MODE,
  keysProblems,
  verbAndBlock,
  runsAs,
  switchMod,
  keepMapping,
} from "./config.js";
import { parseCommand, KEPT_INERT } from "./commands.js";
import { resolve } from "./keymap.js";
import { actionFor, defaults as defaultKeys, KEYBINDINGS, readBindings } from "./bindings.js";
import type { ClientKeys } from "./bindings.js";
import { guide, guideKeys, navigationKeys, spaceHeader, utilityShortcuts, welcomeKeys } from "./guide.js";
import { blockProps, settings as blockSettings, leftOut } from "./block.js";
import { inert, announce, runningCopy, COPIES } from "./inert.js";
import { VERSION, FOLDER } from "./version.js";
import { hints, config as configFacts, offered } from "./facts.js";
import { raised, changes, pushes, filterOf, sequenceStarted, sequenceEnded, ENDED_BY } from "./events.js";

type Recipe = Partial<Run> & {
  keynav?: string;
  range?: { kind: ListKind; id: string; project?: string };
  terminal?: boolean;
  focus?: string | null;
  session?: string;
  overlay?: OverlaySpec;
};

// The public keys (PUBLIC) as last written, as JSON: none yet.
const NOTHING_SENT: Record<string, string | null> = { hints: null, events: null, config: null };

export const start = (): Model => ({
  mode: "type",
  resize: null,
  field: null,
  recent: [],
  pane: null,
  holdUntil: 0,
  told: null,
  files: { defaults: null, user: null, bindings: null },
  config: null,
  problems: [],
  conflicts: [],
  overrides: [],
  mods: [],
  sequence: null,
  waitFor: null,
  published: null,
  publicSent: NOTHING_SENT,
  events: [],
  eventSeq: 0,
});

// This copy's folder (world.folder), its blocks' mod name.
const folderOf = (world: World) => world.folder ?? FOLDER;

// The model with block selected as the field (or the field inside it), if one shows.
function select(model: Model, world: World, block: string) {
  const f = fieldAt(world.layout, block, model.recent, world.shared);
  if (!f) {
    return null;
  }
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

// The model with the terminal field selected (the one used last), its pane the one Herdr
// focused (else the one selected before).
function onTerminalPane(model: Model, world: World) {
  const t = terminal(world.layout, model.recent);
  const m = (t && select(model, world, t.block)) ?? model;
  return { ...m, pane: world.focused?.pane ?? m.pane };
}

// WHISTLE on the terminal, its pane the one the keyboard just left.
const whistle = (model: Model, world: World): Step => ({
  model: { ...onTerminalPane(model, world), mode: "whistle" },
  effects: [{ focusAnchor: true }],
});

const onTerminal = (model: Model, world: World) =>
  fieldAt(world.layout, model.field, model.recent, world.shared)?.kind === TERMINAL;

// Back to TYPE, the keyboard to the terminal's selected pane (else the focused one).
function type(model: Model, world: World): Step {
  const pane = (onTerminal(model, world) && model.pane) || world.focused?.pane;
  const m = world.sticky ? sequenceEnd(model, ENDED_BY.left) : model;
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
export const HOLD_MS = 600;

// The effects, then the anchor holds the keyboard for HOLD_MS (modeTick takes it back).
const held = (model: Model, world: World, effects: Array<Effect>): Step =>
  world.sticky
    ? { model, effects, handled: true }
    : {
        model: { ...model, holdUntil: world.now + HOLD_MS },
        effects: [...effects, { focusAnchor: true }],
        handled: true,
      };

// h/j/k/l over split panes: from the selected pane, let pane.go find the neighbour, then hold
// the keyboard (the tick follows the pane it lands on).
function paneMove(model: Model, world: World, direction: string): Step {
  const from = model.pane ?? world.focused?.pane;
  return held({ ...model, pane: from ?? null }, world, [
    ...(from && !(world.sticky && world.focused?.shown) ? [{ run: "pane.focus", args: { pane: from } }] : []),
    { run: "pane.go", args: { direction } },
  ]);
}

// Only synchronous keys get geometry. Ticks and explicit key-* bindings
// still have the native snapshot of the active tab and selected pane.
function selectedPane(world: World) {
  const focus = world.focused;
  const id = focus?.pane;
  const nav = world.paneNavigation;
  if (!id || (nav && (nav.pane !== id || (nav.visible && !nav.visible.includes(id))))) {
    return;
  }
  return world.panes?.find((p) => p.pane === id && p.tab === focus.tab);
}

const entryPane = (world: World) => world.paneNavigation?.pane ?? selectedPane(world)?.pane;

function requestInput(model: Model, world: World, field: Field | null): Step {
  if (!world.sticky) {
    return { ...type(model, world), handled: true };
  }
  const target = targetKind(field);
  const input = capabilities(target).input;
  const ready = sequenceEnd(model, ENDED_BY.left);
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

function resizeTarget(model: Model, world: World) {
  const field = fieldAt(world.layout, model.field, model.recent, world.shared);
  const kind = capabilities(targetKind(field)).resize;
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

function resizeKey(model: Model & { config: Config }, world: World, key: string): Step {
  if (model.config.own[key] === "type") {
    return requestInput(model, world, fieldAt(world.layout, model.field, model.recent, world.shared));
  }
  const done = { model, effects: [], handled: true };
  const direction = actionFor(model.config.bindings.resize, key);
  if (!direction) {
    return done;
  }
  const target = resizeTarget(model, world);
  const resize = model.resize!;
  if (target?.kind === "pane") {
    return held(model, world, [{ run: "pane.resize", args: { pane: target.id, direction, px: resize.px } }]);
  }
  if (target?.kind !== "sidebar" || (direction !== "left" && direction !== "right")) {
    return done;
  }
  const width = target.width + (direction === "left" ? -resize.px : resize.px);
  const px = Math.max(target.min ?? 0, Math.min(target.max ?? Infinity, width));
  return px === target.width ? done : held(model, world, [{ run: "layout.resize", args: { id: target.id, px } }]);
}

// The mods with a block in the shown layout, in layout order (hidden blocks count).
function modsShown(world: World) {
  const out: Array<string> = [];
  eachNode(world.layout, (n) => {
    const m = n.content?.mod;
    if (m && m !== folderOf(world) && !out.includes(m)) {
      out.push(m);
    }
  });
  return out;
}

// The default text of a new mapping conflict's event.
function conflictText(c: Conflict) {
  const seq = c.seq.map(keyLabel).join(" ");
  if (c.own && c.mods.length === 1) {
    return `${seq}: ${c.mods[0]} wants an own key, see settings`;
  }
  return `${seq}: ${c.mods.length} mods want it, see settings`;
}
const conflictId = (c: Conflict) => JSON.stringify([c.seq, c.mods]);
// The default text of a new problem in a mod's offered mappings (issue #10).
const modProblemText = (p: Problem) => `${p.source}'s mappings have a problem, see settings`;
const problemId = (p: Problem) => JSON.stringify([p.source, p.detail]);

// Only shipped mappings lose their implicit TYPE tails. A person's mapping
// can still request an explicit mode change.
function stickyDefaults(
  defaults: UserConfig,
  axis: string | null,
  tools: ReturnType<typeof availableUtilities>,
  keys: ClientKeys,
) {
  const map = (entries: Record<string, unknown>): Record<string, unknown> =>
    Object.fromEntries(
      Object.entries(entries).map(([key, binding]) => [
        key,
        Array.isArray(binding) && binding[3] === "type"
          ? binding.slice(0, 3)
          : isGroup(binding)
            ? { ...binding, map: map(binding.map) }
            : binding,
      ]),
    );
  if (!isGroup(defaults)) {
    return defaults;
  }
  // Main has a small navigation vocabulary. Don't inherit unrelated launcher,
  // layout or help shortcuts from the opt-in profile. Layout and user mappings
  // still compose above these defaults, including overrides for punctuation.
  const shipped = map(defaults.map);
  const bindings: Record<string, unknown> = {};
  const bind = (action: keyof ClientKeys["normal"], value: unknown) => {
    if (value) {
      for (const key of keys.normal[action]) {
        bindings[key] = value;
      }
    }
  };
  bind("picker", ["Go to tab or space", "mod.open:picker"]);
  bind("focus-tabs", ["Focus Tabs", "whistle.focus:tabs"]);
  bind("focus-panes", ["Focus Panes", "whistle.focus:main"]);
  bind("focus-agents", shipped.a);
  bind("focus-spaces", shipped.s);
  bind("focus-utilities", ["Focus Utilities", "whistle.field:utilities"]);
  bind("page-up", shipped["ctrl-u"]);
  bind("page-down", shipped["ctrl-d"]);
  bind("resize", ["Resize divider", "whistle.resize:24"]);
  if (axis) {
    const first = ["First item", "whistle.first"];
    const last = ["Last item", "whistle.last"];
    for (const key of keys.normal.first) {
      bindings[key] = { name: "Go to", map: { [key]: first } };
    }
    bind("last", last);
    if (axis === "horizontal") {
      bind("row-start", first);
      bind("row-end", last);
    }
  } else {
    bind("first", shipped.g);
    bind("last", shipped.G);
  }
  // Existing menus keep their commands, labels and arguments. Only the
  // strokes move. The managed layout promotes t and w to the T and P menus.
  const groups = { spaces: shipped.S, tabs: shipped.t, panes: shipped.w, agents: shipped.A };
  for (const section of Object.keys(groups) as Array<keyof typeof groups>) {
    const group = groups[section];
    if (!isGroup(group)) {
      continue;
    }
    const items: Record<string, unknown> = {};
    const originals: Record<string, Array<string>> = defaultKeys[section];
    for (const [action, aliases] of Object.entries(keys[section])) {
      const item = group.map[originals[action][0]];
      if (item) {
        for (const key of aliases) {
          items[key] = item;
        }
      }
    }
    if (Object.keys(items).length) {
      bind(`menu-${section}`, { ...group, map: items });
    }
  }
  const available = tools.flatMap(({ id, title }) =>
    keys.utilities[id].map((key) => [key, [title, `sheet-tabs.utility-${id}`]]),
  );
  if (available.length) {
    bind("menu-utilities", { name: "Utilities", map: Object.fromEntries(available) });
  }
  return { ...defaults, keys: keys === defaultKeys ? defaults.keys : keys.movement, map: bindings };
}

// The model with its config brought in line with the world: the files (each run on its last
// good version while it doesn't parse), the mods' mappings (those of mods in the shown layout),
// the layout's whistle block, Herdr's commands. Unchanged when none of them changed. A mapping
// conflict, or a problem in a mod's mappings, that wasn't there before raises an event, once.
function configured(model: Model, world: World) {
  const texts = world.configFiles ?? {};
  const folder = folderOf(world);
  const block = blockProps(world.layout, folder);
  const props = block.props;
  const offered = world.modMappings ?? {};
  const offers = modsShown(world)
    .filter((name) => offered[name] !== undefined)
    .map((name) => ({ name, entry: offered[name] }));
  const motion =
    world.sticky &&
    model.field &&
    capabilities(targetKind(fieldAt(world.layout, model.field, model.recent, world.shared))).move;
  const axis =
    model.visual?.kind === "pane" ? "horizontal" : motion === "horizontal" || motion === "vertical" ? motion : null;
  let body: LayoutNode | undefined;
  if (world.sticky) {
    eachNode(world.layout, (node) => {
      if (node.id === "panel-body") {
        body = node;
      }
    });
  }
  const tools = world.sticky ? availableUtilities(world.platform, body) : [];
  const sig = JSON.stringify([
    tools.map(({ id }) => id),
    texts.defaults,
    texts.user,
    texts.bindings,
    texts.bindingsSource,
    texts.bindingsProblem,
    texts.nativeStrokes,
    props,
    block.problems,
    axis,
    offers,
    world.commands?.length ?? null,
    world.platform ?? null,
    world.keysText ?? null,
    world.sticky,
  ]);
  if (model.config?.sig === sig) {
    return model;
  }
  const files = model.files ?? {};
  const defaults = readFile(files.defaults, texts.defaults),
    user = readFile(files.user, texts.user);
  const bindings = readBindings(
    files.bindings,
    world.sticky ? texts.bindings : null,
    world.platform,
    texts,
    model.config?.bindings.movement.type,
  );
  const fileProblems = [];
  if (world.sticky && bindings.broken) {
    fileProblems.push({ source: texts.bindingsSource ?? KEYBINDINGS, detail: bindings.broken });
  }
  const why = (read: ReturnType<typeof readFile>) => (read.missing ? "is missing" : read.broken);
  if ((defaults.missing || defaults.broken) && defaults.good) {
    fileProblems.push({ source: DEFAULTS, detail: `${why(defaults)}; whistle runs on its last good version` });
  } else if (defaults.missing || defaults.broken) {
    fileProblems.push({
      source: DEFAULTS,
      detail: `${why(defaults)}: a broken install; whistle runs on its built-in safety keys`,
    });
  }
  if (user.broken) {
    fileProblems.push({
      source: USER,
      detail: `${user.broken}; ${user.good ? "whistle runs on its last good version" : "whistle leaves it out until it parses"}`,
    });
  }
  const userGood = user.missing ? null : user.good;
  const chosen = blockSettings(props, userGood?.json);
  const shipped = defaults.good?.json ?? SAFETY;
  const keys = bindings.recovery ?? bindings.good?.keys ?? defaultKeys;
  const composed = compose(
    [
      { source: DEFAULTS, ...(world.sticky ? stickyDefaults(shipped, axis, tools, keys) : shipped) },
      { source: MODS, offers },
      { source: LAYOUT, map: props.mappings, keys: props.keys, mods: props.mods },
      { source: USER, ...(userGood?.json ?? {}) },
    ],
    { commands: world.commands ?? null, platform: world.platform ?? null },
  );
  const before = new Set((model.conflicts ?? []).map(conflictId));
  const fresh = composed.conflicts.filter((x) => !before.has(conflictId(x)));
  const offering = new Set(offers.map((o) => o.name));
  const known = new Set((model.problems ?? []).filter((p) => offering.has(p.source)).map(problemId));
  const freshModProblems = composed.problems.filter((p) => offering.has(p.source) && !known.has(problemId(p)));
  // Each new conflict and mod problem is an event.
  const events = [
    // Its key sequence is `keys`: an event's `seq` is its number.
    ...fresh.map((c) => ({ kind: "conflict-new", keys: c.seq, mods: c.mods, text: conflictText(c) })),
    ...freshModProblems.map((p) => ({
      kind: "mod-problem-new",
      source: p.source,
      detail: p.detail,
      text: modProblemText(p),
    })),
  ];
  const withEvents = events.reduce(raised, model);
  return {
    ...withEvents,
    files: { defaults: defaults.good, user: userGood, bindings: bindings.good },
    config: {
      bindings: keys,
      utilityShortcuts: world.sticky
        ? utilityShortcuts({ map: composed.map, bindings: keys, own: composed.own })
        : undefined,
      sig,
      map: composed.map,
      keys: composed.keys,
      own: composed.own,
      ...chosen.settings,
      disabledActions: composed.unbound,
    },
    problems: [
      ...fileProblems,
      ...block.problems.map((detail) => ({ source: LAYOUT, detail })),
      ...chosen.problems.map((detail) => ({ source: USER, detail })),
      ...composed.problems,
      ...keysProblems(world.keysText, folder),
    ],
    conflicts: composed.conflicts,
    overrides: composed.overrides,
    mods: offers.map(({ name }) => ({ name, on: !composed.off.includes(name) })),
  };
}

// Commands that take the keyboard themselves (a dialog, a prompt): whistle doesn't hold it.
const takesKeyboard = (name: string) => /^(mod\.open|app\.)/.test(name) || /rename/.test(name);

// A mapping pressed: its command (pane and terminal commands on the terminal's selected pane),
// then the anchor holds the keyboard. A mapping that ends in TYPE goes to TYPE instead, and holds
// the keyboard for the terminal (modeTick): the command may have made one, which Herdr focuses.
// A mapping's own command raises command-ran (announce false: a keynav move, which whistle sends
// for itself).
function runMapping(model: Model, world: World, e: Run, announce = true): Step {
  if (e.run.startsWith("whistle.")) {
    return whistleMapping(model, world, e.run.slice(8), e.args?.block);
  }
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

// A move or a declared key sent to a keynav field as <mod>.keynav-<what>; the anchor holds the
// keyboard, as after a mapping. A declared key is the mod's command the person pressed, so it
// raises command-ran; a move is whistle's own and doesn't.
const toField = (model: Model, world: World, field: Field, what: string): Step =>
  runMapping(model, world, { run: `${field.mod}.keynav-${what}`, args: {} }, what.startsWith("key-"));

// How long whistle.focus waits for a block it showed to show a field (ms).
export const WAIT_MS = 1500;

// A key or mapping that raised an event and did nothing else.
const raising = (model: Model, event: Notice): Step => ({ model: raised(model, event), effects: [], handled: true });
const revealing = (world: World, block: string) =>
  reveal(world.layout, block).map((r) =>
    r.show
      ? { run: "layout.show", args: { id: r.show } }
      : { run: "layout.select", args: { stack: r.stack, child: r.child } },
  );

// The event when a block holds no field to select now. reason: "missing" (the shown layout has
// no such block), "hidden" (it doesn't show) or "no-field" (it shows, with no field in it).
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
  const target = hideTarget(world.layout, block)!;
  let m = model;
  if (model.field && within(world.layout, target, model.field)) {
    const t = terminalOutside(world.layout, target, model.recent);
    m = t ? select(model, world, t.block)! : { ...model, field: null };
  }
  return { model: m, effects: [{ run: "layout.hide", args: { id: target } }] };
}

// A whistle.<verb> from a mapping (docs/contracts/commands.md), in WHISTLE.
function whistleMapping(model: Model, world: World, v: string, target?: string): Step {
  if (!BLOCK_VERBS.includes(v)) {
    return { ...command(model, world, v), handled: true };
  }
  // The mapping parser requires a target for each block verb.
  const block = target!;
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

// A jump key (ADR 0007): "<verb>:<block>", everything after the first colon the block's id, as
// Herdr hands over "whistle.<verb>:<block>" from keys.json. It runs its verb and goes to
// WHISTLE from either mode (ending a key sequence); toggle-keep-mode keeps the mode. A verb
// that can't run raises an event, in the mode it was pressed in.
function jump(model: Model, world: World, c: string): Step {
  const { verb, block } = verbAndBlock(c) as { verb: string; block: string };
  const v = runsAs(verb);
  if (model.mode === "whistle") {
    return whistleMapping(sequenceEnd(model, ENDED_BY.left), world, v, block);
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

// A command that failed, as the command-failed event it raises (c: as Herdr hands it over).
const failed = (model: Model, world: World, c: string, error: string): Step => ({
  model: raised(model, { kind: "command-failed", command: `${folderOf(world)}.${c}`, error, text: error }),
  effects: [],
});

// A command whistle doesn't know (commands.js parseCommand), its argument included: it fails.
const unknown = (model: Model, world: World, c: string) =>
  failed(model, world, c, `unknown whistle command ${folderOf(world)}.${c}`);

// whistle.keep-mapping:{ mod, keys } as a write of whistle.json (docs/contracts/commands.md):
// the mod's mapping at those keys, as the mod wrote it. A mod that maps nothing there fails.
function keepMod(
  model: Model,
  world: World,
  c: string,
  { mod, keys: written }: { mod: string; keys: Array<string> },
): Step {
  const keys = written.map((k) => canonicalKey(k, world.platform ?? null));
  const value = keys.every(Boolean) ? offered(world, mod, keys as Array<string>) : undefined;
  if (value === undefined) {
    return failed(model, world, c, `${mod} maps nothing at ${written.join(" ")}`);
  }
  return userWrite(model, world, (draft) => keepMapping(draft, keys as Array<string>, value));
}

// The model with its key sequence ended and sequence-ended raised, by one of ENDED_BY; unchanged
// with no sequence. Every way a sequence ends goes through here.
const sequenceEnd = (model: Model, by: string) =>
  model.sequence?.length
    ? raised({ ...model, sequence: null, menuTarget: null }, sequenceEnded(model.sequence, by))
    : model;

// In WHISTLE, back to TYPE before out (whistle switches off).
function leaving(model: Model, world: World, out: (model: Model) => Step): Step {
  if (model.mode !== "whistle") {
    return out(model);
  }
  const t = type(model, world);
  const o = out(t.model);
  return { model: o.model, effects: [...t.effects, ...o.effects] };
}

// The private shared key the subscriptions are kept in, so a new copy reads them back.
export const SUBSCRIBERS = "whistle.subscribers";

// The subscriptions now: whistle.subscribers as whichever copy last wrote it, the one source of
// truth (a copy keeps no list of its own, which would go stale while another copy runs).
const subscribersOf = (world: World) => world.subscribers ?? {};

// The subscriptions changed to next: the write of them, if they changed.
function subscribed(model: Model, world: World, next: Subscriptions): Step {
  if (JSON.stringify(next) === JSON.stringify(subscribersOf(world))) {
    return { model, effects: [] };
  }
  return { model, effects: [{ setShared: SUBSCRIBERS, value: next }] };
}

// whistle.subscribe:{ mod, groups?, kinds? }: the mod's whole filter, replacing any earlier one.
// A bad argument is an unknown command (commands.js parseCommand), as for any command.
function subscribe(model: Model, world: World, arg: Filter & { mod: string }): Step {
  return subscribed(model, world, { ...subscribersOf(world), [arg.mod]: filterOf(arg) });
}

// whistle.unsubscribe:<mod>: the mod's filter removed.
function unsubscribe(model: Model, world: World, mod: string): Step {
  const { [mod]: _gone, ...rest } = subscribersOf(world);
  return subscribed(model, world, rest);
}

// One of whistle's commands but the verbs (docs/contracts/commands.md), as Herdr hands it over
// ("switch-mode", "mode:type", 'keep-mapping:{"mod":…}'). One it doesn't know fails.
function command(model: Model, world: World, c: string): Step {
  const p = parseCommand(c);
  const none = { model, effects: [] };
  const inWhistle = model.mode === "whistle";
  const normal =
    model.resize || model.visual
      ? { model: { ...sequenceEnd(model, ENDED_BY.left), resize: null, visual: undefined }, effects: [] }
      : none;
  if (model.utilityInput && p && ["mode", "switch-mode", "resize", "first", "last"].includes(p.name)) {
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
      const { kind, id, tab } = target;
      return { model: { ...sequenceEnd(model, ENDED_BY.left), resize: { kind, id, tab, px: p.arg } }, effects: [] };
    }
    case "first":
    case "last":
      return world.sticky && inWhistle && !model.resize
        ? jumpToEdge(sequenceEnd(model, ENDED_BY.left), world, p.name)
        : none;
    case "agents-up":
      return world.sticky && inWhistle && !model.resize && model.field === "agents"
        ? enterList(model, world, "spaces")
        : none;
    case "utility-input": {
      // A focused editor takes native input, while the terminal guard keeps
      // its prior mode. Don't run type(): that would focus the PTY.
      if (!world.sticky || !fieldAt(world.layout, p.arg, model.recent, world.shared)?.utility) {
        return none;
      }
      const target = select(sequenceEnd(model, ENDED_BY.left), world, p.arg)!;
      return { model: { ...target, resize: null, utilityInput: p.arg }, effects: [] };
    }
    case "utility-blur":
      return model.utilityInput === p.arg ? { model: { ...model, utilityInput: null }, effects: [] } : none;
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
      return unknown(model, world, c);
  }
}

// A move on a stock field: Herdr's command for that way, if it has one, then the anchor holds the
// keyboard (the command shows another space, tab or agent).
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

// From a stock field into what its item shows: the terminal field, at the pane Herdr focused
// (the agent's).
const toTerminal = (model: Model, world: World) => ({
  model: onTerminalPane(model, world),
  effects: [],
  handled: true,
});

// Matches the sidebar's selection/fold key. The group itself keeps path: null;
// never send the key to space.select or a saved Space editor.
const headerKey = (group: SpaceGroup) => group.path ?? STANDALONE;

function visibleSpaces(world: World) {
  const open = new Set(world.spaces?.filter((space) => space.tabs.length).map((space) => space.id));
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

function rangeRows(world: World, kind: ListKind, project?: string) {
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

function headerFor(model: Model, field: Field | null, world: World) {
  if (!world.sticky || !world.project || field?.block !== "spaces" || !model.config || model.visual || model.resize) {
    return;
  }
  return spaceHeader(model.config, world, visibleSessions(world, world.project).length);
}

function extendSelection(model: Model, world: World, cursor: number) {
  const visual = model.visual!;
  const at = Math.max(0, Math.min(cursor, visual.rows.length - 1));
  return held({ ...model, visual: { ...visual, cursor: at } }, world, []);
}

// The shipped tab bar renders in model order. Normal, like tab.next/prev,
// skips settled tabs, but does not wrap at either end of the bar.
function openTabs(world: World) {
  return (
    world.spaces
      ?.find((space) => space.id === world.focused?.space)
      ?.tabs.filter((tab) => !tab.settled)
      .map((tab) => tab.id) ?? []
  );
}

// Navigation and actions share the same visible rows. An empty field can still
// offer creation, but never falls back to closing whatever has keyboard focus.
function listTarget(world: World, block: string): Target & { items: Array<string>; index: number } {
  const tabs = block === "tabs";
  const items = tabs ? openTabs(world) : visibleSpaces(world);
  const selected = tabs ? world.focused?.tab : (world.project ?? world.focused?.space);
  const index = items.indexOf(selected!);
  const id = items[index];
  if (tabs) {
    return { kind: "tab", id, items, index };
  }
  const group = id ? world.spaceGroups?.find((g) => headerKey(g) === id) : undefined;
  const firstSession = group?.sessions.find((s) => world.spaces?.some((space) => space.id === s && space.tabs.length));
  return { kind: group ? "project" : "session", id, items, index, firstSession };
}

function managedTarget(field: Field | null, world: World): Target | null {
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
function actionTarget(field: Field | null, world: World): Target | null {
  const cursor = managedTarget(field, world);
  if (!cursor) {
    return null;
  }
  if (cursor.kind === "pane") {
    const hover = world.paneNavigation?.hover;
    if (hover && !world.paneNavigation!.visible?.includes(hover)) {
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
  if (hover && !cursor.items.includes(id!)) {
    return { kind: "stale" };
  }
  if (tab) {
    return { kind: "tab", id, space: world.focused?.space };
  }
  const group = world.spaceGroups?.find((g) => headerKey(g) === id || g.sessions.includes(id!));
  const kind = group && headerKey(group) === id ? "project" : "session";
  // Remote sessions keep their own machine's native New session behavior.
  const standalone = group?.path === null && !world.spaces?.find((space) => space.id === id)?.machine;
  return { kind, id, path: group?.path, standalone, hover };
}

function perform(
  model: Model,
  world: World,
  field: Field | null,
  action: Recipe | null | undefined | false | "",
): Step {
  if (!action) {
    return held(model, world, []);
  }
  if (action.range) {
    const { kind, id, project } = action.range;
    const rows = rangeRows(world, kind, project);
    const anchor = project ? 0 : rows.indexOf(id);
    if (anchor < 0 || !rows.length) {
      return held(model, world, []);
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
    return held({ ...model, visual }, world, []);
  }
  if (action.keynav) {
    return toField(model, world, field!, action.keynav);
  }
  if (action.terminal) {
    return toTerminal(model, world);
  }
  if (action.focus === "main") {
    return enterPane(model, world);
  }
  if (action.focus) {
    return held(select(model, world, action.focus) ?? model, world, []);
  }
  if (action.session) {
    const picked = selectListItem(model, world, "spaces", action.session);
    return { ...picked, model: onTerminalPane(picked.model, world) };
  }
  if (action.overlay) {
    return held(model, world, [action as { overlay: OverlaySpec }]);
  }
  return runMapping(model, world, action as Run);
}

function selectListItem(model: Model, world: World, block: string, id: string | undefined): Step {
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

function enterList(model: Model, world: World, block: string): Step {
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

function targetKind(field: Field | null): Target | null {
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

function jumpToEdge(model: Model, world: World, edge: string): Step {
  if (model.visual) {
    return extendSelection(model, world, edge === "first" ? 0 : model.visual.rows.length - 1);
  }
  const field = fieldAt(world.layout, model.field, model.recent, world.shared);
  const target = managedTarget(field, world);
  if (target?.items && field) {
    return selectListItem(model, world, field.block, target.items.at(edge === "first" ? 0 : -1));
  }
  if (field?.kind === KEYNAV && capabilities(target).move) {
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
  if (field?.kind === PANEL) {
    const stacked = panel?.direction === "down";
    if (dir === "up" && !stacked) {
      const strip = fieldAt(world.layout, "utilities", model.recent, world.shared);
      if (strip) {
        return toField(select(model, world, strip.block)!, world, strip, "current");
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
  if (
    cursor?.kind === "pane" &&
    world.paneNavigation?.edges?.[dir as keyof NonNullable<World["paneNavigation"]>["edges"]]
  ) {
    if (dir !== "left") {
      return enterList(model, world, "tabs");
    }
    // Crossing from a pane follows its session, not a header left behind by
    // browsing. A folded session is represented by its own Space header.
    const active = world.focused?.space;
    const group = world.spaceGroups?.find((g) => g.sessions.includes(active!));
    const key = group && headerKey(group);
    const project = key && world.foldedProjects?.includes(key) ? key : null;
    if (active && visibleSpaces(world).includes(project ?? active)) {
      return held(select(model, world, "spaces") ?? model, world, [
        { setShared: "nix-whistle.project", value: project },
      ]);
    }
    return enterList(model, world, "spaces");
  }
  if (cursor?.items) {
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
      if (targetKind(target)?.kind === block) {
        return toField(select(model, world, block)!, world, target!, `enter-from-${field!.block}`);
      }
    }
    return selectListItem(model, world, field!.block, next.id);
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

// An own key's action.
function ownKey(model: Model, world: World, action: string): Step {
  const own = ACTIONS[action];
  const done = { model, effects: [], handled: true };
  const field = fieldAt(world.layout, model.field, model.recent, world.shared);
  if (own.kind === "type") {
    return requestInput(model, world, field);
  }
  if (own.kind === "field") {
    const next = neighbour(world.layout, model.field!, own.dir, model.recent, world.shared, model.config?.nav);
    if (world.sticky && !model.config?.nav?.[model.field!]?.[own.dir]) {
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
          return managedMove(model, world, frame, own.dir)!;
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
      const actions = capabilities(target);
      return perform(model, world, field, own.kind === "pick" ? (actions.enter ?? actions.open) : actions.cancel);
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
    return paneMove(select(model, world, t.block)!, world, own.dir);
  }
  return { model, effects: [], handled: false };
}

// The model with its keynav problems (model.fieldProblems) brought in line with the fields
// that show: the declared keys whistle ignores. Unchanged when they are the same.
function fieldsChecked(model: Model, world: World) {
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

// Global menus can be opened from another field. Pin their own destination,
// never whatever happens to be focused on the second stroke.
function menuTarget(prefix: string, field: Field | null, world: World): Target | null {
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

// Keep the target from the menu prefix. Only the shipped actions inherit it;
// custom commands retain their own arguments and targeting rules.
function menuAction(model: Model, world: World, target: Target, binding: Mapping): Step {
  const { run, args } = binding;
  const skip = held(model, world, []);
  if (target.kind === "stale") {
    return skip;
  }
  if (run === "tab.new" || (run === "mod.open" && args?.name === "new-menu")) {
    if (target.space !== world.focused?.space) {
      return skip;
    }
    return perform(model, world, null, capabilities(target).create);
  }
  if (target.kind === "utilities" && run.startsWith("sheet-tabs.utility-")) {
    if (target.space !== world.focused?.space) {
      return skip;
    }
    return runMapping(model, world, { ...binding, run: `${run}:${encodeURIComponent(target.space ?? "")}` });
  }
  if (target.kind === "workspace" && (target.space !== world.focused?.space || target.project !== world.project)) {
    return skip;
  }
  if (target.kind === "agents" && (run === "sheet-side.close-agent" || run === "sheet-side.rename-agent")) {
    if (!target.id || target.id !== world.selectedAgent) {
      return skip;
    }
    return perform(model, world, null, capabilities(target)[run === "sheet-side.close-agent" ? "close" : "rename"]);
  }
  if (target.kind === "tab" && ["tab.close", "tab.rename"].includes(run)) {
    if (!openTabs(world).includes(target.id!)) {
      return skip;
    }
    if (run === "tab.close") {
      return perform(model, world, null, capabilities(target).close);
    }
    return runMapping(model, world, { ...binding, args: { ...args, id: target.id } });
  }
  if (target.kind === "pane" && ["pane.close", "pane.rename", "pane.split", "pane.zoom", "pane.swap"].includes(run)) {
    const visible = world.paneNavigation?.visible;
    if (!target.id || (visible ? !visible.includes(target.id) : selectedPane(world)?.pane !== target.id)) {
      return skip;
    }
    if (run === "pane.close") {
      return perform(model, world, null, capabilities(target).close);
    }
    return runMapping(model, world, { ...binding, args: { ...args, pane: target.id } });
  }
  if (target.kind === "project" || target.kind === "session") {
    if (run === "space.rename") {
      if (target.kind !== "session" || !visibleSpaces(world).includes(target.id!)) {
        return skip;
      }
      return runMapping(model, world, { ...binding, args: { id: target.id } });
    }
    // Without a command catalog the first argument is still in the string.
    const { verb, block } = verbAndBlock(run);
    const mod = args?.name ?? block;
    if (verb === "mod.open" && ["nix-space-edit", "nix-space-remove"].includes(mod!)) {
      if (!target.id || !target.path || !visibleSpaces(world).includes(target.id)) {
        return skip;
      }
      const action = mod === "nix-space-edit" ? "Edit" : "Remove";
      return held(model, world, [spaceDialog(action, { initial: target.path })]);
    }
  }
  return runMapping(model, world, binding);
}

function openGuide(model: Model, world: World, field: Field | null) {
  const keys = guideKeys(model, field, world);
  if (!model.config || !keys.length) {
    return;
  }
  const groups = guide(
    { ...model, config: model.config },
    field,
    managedTarget(field, world),
    world,
    configured({ ...model, field: "tabs" }, world).config!,
    configured({ ...model, field: "main" }, world).config!,
    headerFor(model, field, world),
  );
  return held(model, world, [
    {
      overlay: {
        kind: "dialog",
        mod: "help",
        width: 620,
        height: 560,
        props: {
          whistleGuide: groups,
          guideKeys: keys,
          clientFile:
            world.configFiles?.bindingsSource === "keybindings.json" ? "keybindings.json" : "keybindings.toml",
        },
      },
    },
  ]);
}

// A key pressed in WHISTLE.
function key(model: Model, world: World, name: string): Step {
  const ready = fieldsChecked(model, world) as Model & { config: Config };
  const field = fieldAt(world.layout, ready.field, ready.recent, world.shared);
  const { actions, review } = ready.config.bindings;
  const action = actionFor(actions, name);
  if (action === "guide" && guideKeys(ready, field, world).includes(name)) {
    const show = openGuide(ready, world, field);
    if (show) {
      return show;
    }
  }
  if (ready.resize) {
    return resizeKey(ready, world, name);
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
  const declared = field?.kind === KEYNAV ? declaredKeys(field, ready.config.own, world.platform).keys : null;
  const { sequence, act } = resolve(ready.config, ready.sequence, name, declared);
  if (ready.visual) {
    const { kind, cursor, rows } = ready.visual;
    const { motion, close } = visualBlocks[kind];
    const normal = { ...sequenceEnd(ready, ENDED_BY.left), visual: undefined };
    const available = !act && !ready.config.disabledActions.includes(name);
    if (ready.config.own[name] === "cancel" || (available && action === "visual")) {
      return held(normal, world, []);
    }
    if (available && action === "skip") {
      const skipped = new Set(ready.visual.skipped);
      if (!skipped.delete(rows[cursor])) {
        skipped.add(rows[cursor]);
      }
      return held({ ...ready, visual: { ...ready.visual, skipped: [...skipped] } }, world, []);
    }
    if (act?.own && motion[act.own]) {
      return extendSelection(ready, world, cursor + motion[act.own]);
    }
    if (available && action === "close") {
      if (!hasSelection(ready.visual)) {
        return held(ready, world, []);
      }
      return held(normal, world, [close(ready.visual)]);
    }
    // Let the regular gg / G mappings reach jumpToEdge. Other Normal
    // operations must never fall through to a single row behind the range.
    if (
      !(sequence && ready.config.bindings.normal.first.includes(sequence[0])) &&
      act?.run?.run !== "whistle.first" &&
      act?.run?.run !== "whistle.last"
    ) {
      return held(sequenceEnd(ready, ENDED_BY.left), world, []);
    }
  }
  // Configured bindings, keynav declarations and group sequences win.
  // An active utility can use a shipped default such as r (no divider
  // inside the panel). Keep personal mappings and explicit unbinds intact.
  if (world.sticky && field?.utility && !ready.sequence && (!act || act.run?.source === DEFAULTS)) {
    const shortcut = capabilities(targetKind(field)).review && actionFor(review, name);
    if (shortcut && !ready.config.disabledActions.includes(name)) {
      return toField(ready, world, field, shortcut);
    }
  }
  if (
    !act &&
    world.sticky &&
    (action === "fold" || action === "expand") &&
    !ready.config.disabledActions.includes(name)
  ) {
    const target = managedTarget(field, world);
    if (target?.kind === "agents") {
      return perform(ready, world, field, capabilities(target)[action === "fold" ? "toggleFold" : "expand"]);
    }
    if (target?.kind === "project" && target.id) {
      const folded = new Set(world.foldedProjects);
      if (action === "expand" || folded.has(target.id)) {
        folded.delete(target.id);
      } else {
        folded.add(target.id);
      }
      return held(ready, world, [{ setShared: "nix-whistle.folded-projects", value: [...folded] }]);
    }
  }
  if (
    !act &&
    world.sticky &&
    action &&
    action !== "guide" &&
    action !== "fold" &&
    action !== "expand" &&
    !ready.config.disabledActions.includes(name)
  ) {
    const target = action === "visual" ? managedTarget(field, world) : actionTarget(field, world);
    if (target) {
      return perform(ready, world, field, capabilities(target, world.prView)[action]);
    }
  }
  let m: Model = act?.flash
    ? raised(ready, { kind: "key-unmapped", keys: [...(ready.sequence ?? []), name], text: act.flash })
    : ready;
  if (ready.sequence?.length && !sequence?.length) {
    m = sequenceEnd(m, act?.run ? ENDED_BY.ran : act?.flash ? ENDED_BY.unmapped : ENDED_BY.left);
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
    return toField(m, world, field!, `key-${act.declared}`);
  }
  if (act.run?.source === DEFAULTS && ready.menuTarget) {
    return menuAction(m, world, ready.menuTarget, act.run);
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
function stillThere(model: Model, world: World) {
  if (model.mode !== "whistle" || !model.field || fieldAt(world.layout, model.field, model.recent, world.shared)) {
    return model;
  }
  const t = terminal(world.layout, model.recent);
  return (t && select(model, world, t.block)) ?? { ...model, field: null };
}

// The selected keynav field's request slot, shared("keynav.request:<fieldKey>"), once per
// request made since it was selected (fields.js requestOf): "terminal" (it focused one: whistle selects the terminal on that pane) or "hold" (it moved
// the keyboard: whistle takes it back). Either way the anchor holds the keyboard for HOLD_MS;
// modeTick takes it back.
function requests(model: Model, world: World) {
  if (model.mode !== "whistle" || !world.shared) {
    return model;
  }
  const f = fieldAt(world.layout, model.field, model.recent, world.shared);
  if (f?.kind !== KEYNAV) {
    return model;
  }
  const r = world.shared[requestKey(f.key)];
  const asks = requestOf(r);
  if (!asks || !(r!.at! > (model.requestAt ?? 0))) {
    return model;
  }
  const m = { ...model, requestAt: r!.at, holdUntil: world.sticky ? 0 : world.now + HOLD_MS };
  return asks === AFTER_TERMINAL && terminal(world.layout, m.recent) ? onTerminalPane(m, world) : m;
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

function tick(model: Model, world: World): Step {
  const current = requests(stillThere(model, world), world);
  return modeTick(waitTick(fieldsChecked(current, world), world), world);
}

// The key Herdr binds to action as it resolves from a terminal: terminal, a layout, global.
function boundKey(world: World, action: string) {
  const rank = (s: string) => (s === "terminal" ? 0 : s.startsWith("layout") ? 1 : s === "global" ? 2 : 9);
  const found = (world.keys ?? [])
    .filter((k) => k.action === action && rank(k.section) < 9)
    .sort((a, b) => rank(a.section) - rank(b.section));
  return found[0]?.keys ?? null;
}

// A jump key's command ("<verb>:<block>", ADR 0007) as Herdr hands it over.
function isJump(c: string | undefined): c is `${string}:${string}` {
  if (typeof c !== "string") {
    return false;
  }
  const { verb, block } = verbAndBlock(c);
  return block !== null && JUMP_VERBS.includes(verb);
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
  if (input.command && (TO_WHISTLE.has(input.command) || isJump(input.command))) {
    return typeThrough(m, world, input.command);
  }
  return { model: m, effects: [], handled: false };
}

// The key bound to <folder>.<command> typed through into the focused terminal, as if whistle
// weren't there: Herdr hands a copy the lines named after its folder (whistle-2.switch-mode).
function typeThrough(model: Model, world: World, command: string): Step {
  const k = boundKey(world, `${folderOf(world)}.${command}`),
    t = world.focused?.terminal;
  return { model, effects: k && t ? [{ typeKey: k, terminal: t }] : [] };
}

// On each tick, whatever the mode: this copy announces itself in whistle.copies.
function copiesTick(out: Step, world: World): Step {
  const copies = announce(world, VERSION);
  return copies ? { ...out, effects: [...out.effects, { setShared: COPIES, value: copies }] } : out;
}

export function step(model: Model, input: Input, source: World): Step {
  const world = { ...source, layout: forInput(source.layout) };
  // A copy that is left out (an extra whistle block's, or in a layout with no whistle block,
  // block.js leftOut): Herdr hands it every command the running copy gets, so
  // it acts on none of them.
  if (leftOut(world.layout, folderOf(world), world.props)) {
    return { model, effects: [], handled: false };
  }
  const why = inert(world);
  if (why) {
    return inertPublished(told(stepped(model, input, world, why), world, why), world, why);
  }
  // A copy that stood aside runs now. Another copy may have published since: what this copy
  // published last is no guide, so it compares with world.state and writes each public key anew.
  const m = model.told
    ? raised(
        { ...model, told: null, inertRaised: null, published: null, publicSent: NOTHING_SENT },
        { kind: "whistle-active", text: "Whistle runs" },
      )
    : model;
  // The state to compare with: the one published before, else (none yet) the one before this
  // step, so a fresh copy's first step that switches the mode still raises mode-switched.
  const before = statePublished(m, world) ?? state(configured(m, world), world);
  return publish(stepped(m, input, world, why), world, model.eventSeq ?? 0, before);
}

function stepped(model: Model, input: Input, world: World, why: Inert | null): Step {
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
  // A command that failed when pressed only raises command-failed.
  if ("ran" in input) {
    const error = input.error ?? "unknown error";
    return {
      model: raised(model, {
        kind: "command-failed",
        command: input.ran,
        error,
        text: `${input.ran} failed: ${error}`,
      }),
      effects: [],
    };
  }
  // Inert, the copy that would run keeps the commands KEPT_INERT (the subscriptions, events.md
  // rule 6); a copy standing aside for another copy leaves them to it.
  if (why && input.command && parseCommand(input.command)?.when === KEPT_INERT) {
    return runningCopy(world) === folderOf(world)
      ? command(model, world, input.command)
      : { model, effects: [], handled: false };
  }
  const out = why ? standAside(model, input, world) : active(model, input, world);
  return input.tick ? copiesTick(out, world) : out;
}

// Inert, one Herdr notification says why, when whistle stands aside and again only when the
// reason changes, never per step. A copy doesn't post it when the whistle state already says
// that reason (world.state.inert): an earlier copy posted it (Herdr makes a new copy whenever
// the layout changes), or a twin block's copy did.
function told(out: Step, world: World, why: Inert): Step {
  if (out.model.told === why.problem) {
    return out;
  }
  const model = { ...out.model, told: why.problem };
  if (world.state?.inert?.problem === why.problem) {
    return { ...out, model };
  }
  return {
    ...out,
    model,
    effects: [
      ...out.effects,
      { notify: { title: "Whistle stands aside", body: `${why.problem}. ${why.fix}`, level: "error" } },
    ],
  };
}

// The shared key the whistle state goes in (docs/contracts/state.md).
export const STATE = "whistle";

// The whistle state (ADR 0006): { v: 1, mode, enabled, sequence: null | { keys, group },
// pane, onTerminal, field, utilityInput?, inert }. A utility editor publishes TYPE
// without changing the terminal mode. While WHISTLE is switched off mode is also "type"; group is the
// name of the group the sequence has reached; onTerminal says the terminal is the selected field
// in WHISTLE (ADR 0015: keynav's active can't say it); field is the selected field's block id in
// WHISTLE, else null; inert is why whistle stands aside ({ problem, fix }), else null.
export function state(model: Model, world: World): WhistleState {
  const enabled = model.config?.enabled !== false;
  const keys = model.sequence ?? null;
  const group = keys?.length ? groupAt(model.config?.map, keys) : null;
  const why = inert(world);
  const input = world.sticky && enabled && !why && model.utilityInput;
  const mode = !input && !why && enabled && model.mode === "whistle" ? "whistle" : "type";
  const f = mode === "whistle" ? fieldAt(world.layout, model.field, model.recent, world.shared) : null;
  const resize = mode === "whistle" && model.resize ? model.resize.kind : null;
  const header = headerFor(model, f, world);
  const shortcut = mode === "whistle" && guideKeys(model, f, world)[0];
  return {
    v: 1,
    mode,
    enabled,
    ...(world.sticky ? { sticky: true, utilityShortcuts: enabled && !why ? model.config?.utilityShortcuts : {} } : {}),
    ...(world.sticky && model.config && world.desktop
      ? { desktop: world.desktop, welcome: enabled && !why ? welcomeKeys(model.config, world) : undefined }
      : {}),
    ...(shortcut ? { shortcuts: true, shortcutLabel: keyLabel(shortcut) } : {}),
    ...(input ? { utilityInput: input } : {}),
    ...(resize ? { resize } : {}),
    ...(header ? { spaceHint: header.hint } : {}),
    ...(world.sticky &&
    model.config &&
    f &&
    (["spaces", "tabs", "agents", "prs"].includes(f.block) || f.kind === PANEL || f.utility || resize || model.visual)
      ? { navigation: navigationKeys(model.config, f, world) }
      : {}),
    ...(model.visual && f?.block === visualBlocks[model.visual.kind].block ? { visual: model.visual } : {}),
    sequence: keys && keys.length ? { keys: [...keys], group: group?.name ?? null } : null,
    pane: model.pane ?? null,
    onTerminal: f?.kind === TERMINAL,
    field: f?.block ?? null,
    inert: why ? { problem: why.problem, fix: why.fix } : null,
  };
}

// The public keys clients read beside the whistle state (ADR 0006; each its own page in
// docs/contracts/): the hint items, the event feed and the config.
export const PUBLIC: Record<string, string> = {
  hints: "whistle.hints",
  events: "whistle.events",
  config: "whistle.config",
};

// What the public keys hold for this model: whistle.hints { v: 1, keys, title, items, exit } |
// null (facts.js hints), whistle.events { v: 1, events: the last EVENTS_KEPT [{ seq, kind,
// groups, text, ...data }] }, whistle.config { v: 1, problems, mods, conflicts, overrides }
// (facts.js config).
function publicValues(model: Model, world: World) {
  const h = hints(model, world);
  return {
    hints: h && { v: 1, ...h },
    events: { v: 1, events: model.events ?? [] },
    config: { v: 1, ...configFacts(model, world) },
  };
}

// Each of the public keys given that changed, written.
function writePublic(out: Step, values: Record<string, unknown>): Step {
  const sent = out.model.publicSent ?? NOTHING_SENT;
  const effects = [...out.effects];
  let publicSent = sent;
  for (const [name, value] of Object.entries(values)) {
    const sig = JSON.stringify(value);
    if (sig === sent[name]) {
      continue;
    }
    publicSent = { ...publicSent, [name]: sig };
    effects.push({ setShared: PUBLIC[name], value });
  }
  return { ...out, model: { ...out.model, publicSent }, effects };
}

// The state published before this step, by this copy or (a new copy) the one before it.
const statePublished = (model: Model, world: World) =>
  model.published ? JSON.parse(model.published) : (world.state ?? null);

// After a running copy's step: the changes in the whistle state since `was` raised as events
// (events.js changes), each public key that changed, the whistle state if it changed (and only
// then), and the events raised since seq `after` pushed to the subscribers that show.
function publish(out: Step, world: World, after: number, was: WhistleState | null): Step {
  const now = state(out.model, world);
  const model = changes(was, now).reduce(raised, out.model);
  const written = published(writePublic({ ...out, model }, publicValues(model, world)), now);
  return { ...written, effects: [...written.effects, ...pushes(model, after, subscribersOf(world), world)] };
}

// An inert copy's step, only from the copy that would run (inert.js runningCopy): while another
// copy runs, that copy's state and feed stand. With none running: whistle-inert once per reason,
// the feed if it changed, and the whistle state, saying why it is inert, when it changed. It
// pushes nothing. As for the notification (told), whistle-inert isn't raised again when the
// whistle state already says that reason: an earlier copy, or a twin block's, raised it.
function inertPublished(out: Step, world: World, why: Inert): Step {
  if (runningCopy(world) !== folderOf(world)) {
    return out;
  }
  const said = out.model.inertRaised === why.problem || world.state?.inert?.problem === why.problem;
  const model = said
    ? { ...out.model, inertRaised: why.problem }
    : raised(
        { ...out.model, inertRaised: why.problem },
        { kind: "whistle-inert", problem: why.problem, fix: why.fix, text: why.problem },
      );
  const fed = writePublic({ ...out, model }, { events: { v: 1, events: model.events ?? [] } });
  return published(fed, state(fed.model, world));
}

// The whistle state value written, if it isn't what was last.
function published(out: Step, value: WhistleState): Step {
  const sig = JSON.stringify(value);
  if (out.model.published === sig) {
    return out;
  }
  return { ...out, model: { ...out.model, published: sig }, effects: [...out.effects, { setShared: STATE, value }] };
}

// A step while whistle runs, then keynav told which field is selected.
function active(model: Model, input: Input, world: World): Step {
  return publishKeynav(running(model, input, world), world);
}

// shared("keynav") = { v: 3, active }: the selected keynav field's key while in WHISTLE, else
// null. Written only when it changes (model.keynavActive: what whistle last wrote; before its
// first write, what the world says).
function publishKeynav(out: Step, world: World): Step {
  const m = out.model;
  // Without keynav state there's no keynav field to name.
  const f =
    !m.utilityInput && m.mode === "whistle" && world.shared
      ? fieldAt(world.layout, m.field, m.recent, world.shared)
      : null;
  const want = f?.kind === KEYNAV ? f.key : null;
  const known = m.keynavActive !== undefined ? m.keynavActive : (world.shared?.keynav?.active ?? null);
  if (m.keynavActive === want && known === want) {
    return out;
  }
  const effects =
    known === want ? out.effects : [...out.effects, { setShared: "keynav", value: { v: KEYNAV_V, active: want } }];
  return { ...out, model: { ...m, keynavActive: want }, effects };
}

function running(model: Model, input: Input, world: World): Step {
  const previous = model.files.bindings;
  model = configured(model, world);
  // A second stroke from the old menu must never reach a new action.
  if (model.sequence && model.files.bindings !== previous) {
    model = sequenceEnd(model, ENDED_BY.left);
    if ("key" in input || input.command?.startsWith("key-")) {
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
    if (model.visual) {
      const { rows, kind, project, focused, tab, anchor } = model.visual;
      const { block } = visualBlocks[kind];
      const current = rangeRows(world, kind, project);
      if (
        model.field !== block ||
        !showing(world.layout, block) ||
        (kind === "session" && (world.project ?? undefined) !== project) ||
        ((kind === "tab" || kind === "pane") && world.focused?.tab !== tab) ||
        (kind === "pane" && selectedPane(world)?.pane !== rows[anchor]) ||
        (kind === "agent" && world.selectedAgent !== rows[anchor]) ||
        world.focused?.space !== focused ||
        current.length !== rows.length ||
        current.some((id, i) => id !== rows[i])
      ) {
        model = { ...sequenceEnd(model, ENDED_BY.left), visual: undefined };
        if ("key" in input || input.command?.startsWith("key-")) {
          return held(model, world, []);
        }
      }
    }
    if (input.terminalSelected) {
      model = onTerminalPane(sequenceEnd(model, ENDED_BY.left), world);
    }
    // Native model selection, not the keyboard owner. Read it on each key so
    // two rapid moves (or a click then i) do not start from a stale pane.
    const pane = world.focused?.pane ?? null;
    if (onTerminal(model, world) && pane !== model.pane) {
      model = { ...model, pane };
    }
    if (model.resize) {
      const target = resizeTarget(model, world);
      const { kind, id, tab } = model.resize;
      if (target?.kind !== kind || target.id !== id || target.tab !== tab) {
        model = { ...model, resize: null };
        // Never reinterpret the stroke that discovered a lost target as
        // a Normal close, split or movement against its replacement.
        if ("key" in input || input.command?.startsWith("key-")) {
          return held(model, world, []);
        }
      }
    }
  }
  const none = { model, effects: [] };
  const c = input.command;
  const named = typeof c === "string" && !c.startsWith("key-") && !isJump(c);
  // A command whistle doesn't know fails, whether whistle is on or off.
  if (named && !parseCommand(c)) {
    return unknown(model, world, c);
  }
  // Commands that work switched off too (commands.js `when`).
  if (named && parseCommand(c)?.when) {
    return command(model, world, c);
  }
  if (model.config!.enabled === false) {
    return standAside(model, input, world);
  }
  const pressed = (name: string | null | undefined) =>
    !model.utilityInput && model.mode === "whistle" && name ? key(model, world, name) : { ...none, handled: false };
  if (named) {
    return command(model, world, c);
  }
  if (isJump(input.command)) {
    return jump(model, world, input.command);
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
