// Compose an input profile from layout, client bindings and the last usable files.
import type { Problem } from "../../../types/whistle.js";
import type { Config, UserConfig, Conflict, Model, World } from "../model.js";
import type { Json, JsonObject } from "../shared/json.js";
import { isObject } from "../shared/json.js";
import type { LayoutNode } from "../../../frontend.js";
import { fieldAt, eachNode } from "../focus/fields.js";
import { keyLabel } from "../shared/whistle/keys.js";
import { availableUtilities } from "../shared/whistle/utilities.js";
import { blockFor, visualBlocks } from "../modes/blocks.js";
import { compose, keysProblems, readFile, isGroup, DEFAULTS, USER, LAYOUT, MODS } from "./composition.js";
import { defaults as defaultKeys, SAFETY, KEYBINDINGS, readBindings } from "./preferences.js";
import type { ClientKeys } from "./preferences.js";
import { WHISTLE, blockProps, settings as blockSettings } from "../focus/anchors.js";
import { raised } from "../model.js";
import { targetKind } from "../focus/targets.js";

// Only label menu entries which still point at that utility after
// layering personal mappings. Hidden or disabled tools have no entry.
function utilityShortcuts(config: Pick<Config, "map" | "bindings" | "own">) {
  const hints: Record<string, string> = {};
  for (const prefix of config.bindings.normal["menu-utilities"]) {
    const group = config.map[prefix];
    if (!isGroup(group)) {
      continue;
    }
    for (const [id, keys] of Object.entries(config.bindings.utilities)) {
      for (const key of keys) {
        const binding = group.map[key];
        if (
          binding &&
          !isGroup(binding) &&
          binding.run === `sheet-tabs.utility-${id}` &&
          config.own[key] !== "cancel"
        ) {
          hints[id] ??= `${keyLabel(prefix)} ${keyLabel(key)}`;
        }
      }
    }
  }
  return hints;
}

// The mods with a block in the shown layout, in layout order (hidden blocks count).
function modsShown(world: World) {
  const out: Array<string> = [];
  eachNode(world.layout, (n) => {
    const m = n.content?.mod;
    if (m && m !== WHISTLE && !out.includes(m)) {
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
  const map = (entries: JsonObject): JsonObject =>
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
  if (!isObject(defaults.map) || "run" in defaults) {
    return defaults;
  }
  // Main has a small navigation vocabulary. Don't inherit unrelated launcher,
  // layout or help shortcuts from the opt-in profile. Layout and user mappings
  // still compose above these defaults, including overrides for punctuation.
  const shipped = map(defaults.map);
  const bindings: JsonObject = {};
  const bind = (action: keyof ClientKeys["normal"], value: Json | undefined) => {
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
    } else if (axis === "grid") {
      bind("row-start", ["Start of row", "whistle.row-start"]);
      bind("row-end", ["End of row", "whistle.row-end"]);
    }
  } else {
    bind("first", shipped.g);
    bind("last", shipped.G);
  }
  // Existing menus keep their commands, labels and arguments. Only the
  // strokes move. The managed layout promotes t and w to the T and P menus.
  const groups = { spaces: shipped.S, tabs: shipped.t, panes: shipped.w, agents: shipped.A };
  for (const section of ["spaces", "tabs", "panes", "agents"] as const) {
    const group = groups[section];
    if (!isGroup(group)) {
      continue;
    }
    const items: JsonObject = {};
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
  const available: JsonObject = {};
  for (const { id, title } of tools) {
    for (const key of keys.utilities[id]) {
      available[key] = [title, `sheet-tabs.utility-${id}`];
    }
  }
  if (Object.keys(available).length) {
    bind("menu-utilities", { name: "Utilities", map: available });
  }
  return { ...defaults, keys: keys === defaultKeys ? defaults.keys : keys.movement, map: bindings };
}

// The model with its config brought in line with the world: the files (each run on its last
// good version while it doesn't parse), the mods' mappings (those of mods in the shown layout),
// the layout's whistle block, Herdr's commands. Unchanged when none of them changed. A mapping
// conflict, or a problem in a mod's mappings, that wasn't there before raises an event, once.
type Configured = Model & { config: Config };
const isConfigured = (model: Model): model is Configured => model.config !== null;
const why = (read: ReturnType<typeof readFile>) => (read.missing ? "is missing" : read.broken);

export function configured(model: Model, world: World): Configured {
  const texts = world.configFiles ?? {};
  const block = blockProps(world.layout);
  const props = block.props;
  const offered = world.modMappings ?? {};
  const offers = modsShown(world)
    .filter((name) => offered[name] !== undefined)
    .map((name) => ({ name, entry: offered[name] }));
  const motion =
    world.sticky &&
    model.field &&
    blockFor(targetKind(fieldAt(world.layout, model.field, model.recent, world.shared)))?.move;
  const axis = model.visual
    ? visualBlocks[model.visual.kind].move === "vertical"
      ? "vertical"
      : "horizontal"
    : motion === "horizontal" || motion === "vertical" || motion === "grid"
      ? motion
      : null;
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
  if (isConfigured(model) && model.config.sig === sig) {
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
      ...keysProblems(world.keysText, WHISTLE),
    ],
    conflicts: composed.conflicts,
    overrides: composed.overrides,
    mods: offers.map(({ name }) => ({ name, on: !composed.off.includes(name) })),
  };
}
