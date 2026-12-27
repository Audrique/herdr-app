import { baseWorld, defaults } from "../fixtures/whistle";
import type { whistleKeybindings } from "herdr";
import type Whistle from "../../../defaults/addons/nix-whistle/main";
import { DEFAULTS } from "../../../defaults/addons/nix-whistle/bindings/composition";
import { mountInstalled } from "../fixtures/mount";
import { test } from "bun:test";
import type { Model, Run, Step, World, Effect } from "../../../defaults/addons/nix-whistle/model";
import type { LayoutNode } from "../../../defaults/frontend";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { entryKey, fieldKey } from "../../../defaults/addons/nix-whistle/focus/fields";
import { start } from "../../../defaults/addons/nix-whistle/model";
import { step } from "../../../defaults/addons/nix-whistle/router";
import {
  defaults as keyDefaults,
  nativeStrokes,
  readBindings,
} from "../../../defaults/addons/nix-whistle/bindings/preferences";
import { desktopKeys } from "../../../defaults/addons/nix-whistle/publication/shortcuts";
import {
  selectedRows,
  visualLines,
  VISUAL_ACCENT,
  VISUAL_SECONDARY,
} from "../../../defaults/shared/input/visual-lines";

type PrView = NonNullable<World["prView"]>;

function panelOf(layout: LayoutNode) {
  let current = layout;
  for (const id of ["work", "work-body", "sheet", "panel"]) {
    current = required(current.children?.find((node) => node.id === id));
  }
  return current;
}

const typeWith = (type: Array<string>) => JSON.stringify({ movement: { type }, actions: { guide: ["Q"] } });

function required<T>(value: T) {
  assert.ok(value !== undefined && value !== null);
  return value;
}

function overlay(out: Step) {
  return out.effects.find((e) => "overlay" in e)?.overlay;
}

function guideProps(out: Step) {
  const view = required(overlay(out));
  assert.equal(view.mod, "help");
  return view.props;
}

function publication(out: Step) {
  return required(out.effects.find((e) => "setShared" in e && e.setShared === "whistle")).value;
}

function navigation(out: Step) {
  return required(publication(out).navigation);
}

function confirmed(out: Step) {
  const view = required(overlay(out));
  assert.equal(view.mod, "confirm");
  return view.props;
}

function confirmedSessions(out: Step) {
  const props = confirmed(out);
  assert.equal(props.selection.kind, "session");
  return props.selection;
}

function hasAction(e: Effect) {
  return "overlay" in e || "run" in e;
}

function takesInput(e: Effect) {
  return hasAction(e) || "typeKey" in e;
}

const reference = readFileSync(new URL("../../../docs/keybindings.json", import.meta.url), "utf8");

const agents = entryKey(fieldKey("sheet-side", { part: "agents", selectionField: "agents" }));
const world = {
  ...baseWorld,
  shared: { [agents]: { v: 3 }, [entryKey("utilities")]: { v: 3 } },
  focused: { shown: null, space: "s", tab: "t", pane: "p", terminal: "t1" },
  paneNavigation: { pane: "p" },
  panes: [{ zoomed: false, pane: "p", tab: "t", terminal: "t1" }],
  spaces: [{ id: "s", tabs: [{ id: "t", settled: false }] }],
  spaceRows: ["s"],
  selectedAgent: "kid",
  spaceGroups: [{ path: "/project", sessions: ["s"] }],
} satisfies World;

const desktop = desktopKeys(
  [
    { section: "layout:main", keys: "secondary-g", action: "nix-whistle.mode:whistle" },
    { section: "terminal", keys: "f4", action: "terminal.search" },
    { section: "dialog", keys: "f5", action: "dialog.cancel" },
    { section: "widgets.input", keys: "f6", action: "submit" },
    { section: "browser", keys: "f7", action: "browser.search" },
    { section: "mod:nix-whistle", keys: "ctrl-Y", action: "app.history" },
    { section: "global", keys: "f1", action: "send:private" },
    { section: "layout:unrelated", keys: "f9", action: "terminal.search" },
  ],
  "linux",
);
assert.deepEqual(desktop.entryKeys, ["ctrl-g"]);

const clickGuide = (state: Partial<Model> = {}, context: Partial<World> = {}) =>
  step({ ...start(), mode: "whistle", field: "main", ...state }, { command: "shortcuts" }, { ...world, ...context });

function maybeGuide(field: string, context: Partial<World> = {}, state: Partial<Model> = {}) {
  const view = step({ ...start(), mode: "whistle", field, ...state }, { key: "?" }, { ...world, ...context });
  assert.equal(view.model.field, field);
  const dialog = overlay(view);
  return dialog?.mod === "help" ? dialog.props.whistleGuide : undefined;
}

function shortcutGuide(...args: Parameters<typeof maybeGuide>) {
  return required(maybeGuide(...args));
}

function runs(field: string, keys: string | Array<string>, overrides: Partial<World> = {}, state: Partial<Model> = {}) {
  let model: Model = { ...start(), mode: "whistle", field, ...state };
  const commands: Array<Run> = [];
  for (const key of keys) {
    const out = step(model, { key }, { ...world, ...overrides });
    model = out.model;
    commands.push(...out.effects.filter((e) => "run" in e));
  }
  assert.equal(model.field, field);
  assert.equal(model.mode, state.mode ?? "whistle");
  return commands;
}

const preferences = {
  actions: { guide: ["shift-q", "f1"], create: ["b"], close: ["d"], visual: ["w"], skip: ["z"], fold: ["o"] },
  review: { "next-file": ["."], "previous-file": [","], comment: ["y"], "merge-options": [] },
};
const client = { defaults, user: null, bindings: JSON.stringify(preferences) };
const managed = { configFiles: client };
const primary: Model = { ...start(), mode: "whistle", field: "main" };

const remaps = {
  movement: { type: ["w"], down: ["d", "down"] },
  normal: {
    "menu-tabs": ["B"],
    "menu-spaces": ["Z"],
    "menu-panes": ["W"],
    "menu-agents": ["J"],
    "menu-utilities": ["Y"],
    "focus-spaces": ["o"],
    "page-up": ["pageup"],
    "page-down": ["pagedown"],
    first: ["q"],
    last: ["L"],
    "row-start": ["1"],
    "row-end": ["9"],
    resize: ["b"],
  },
  resize: { left: [","], right: ["."] },
  tabs: { close: ["d"] },
  spaces: { create: ["c"] },
  panes: { "split-down": ["D"] },
  agents: { rename: ["e"] },
  utilities: { prs: ["q"] },
};
const full = { ...world, configFiles: { defaults, user: null, bindings: JSON.stringify(remaps) } };

const tabs = { spaces: [{ id: "s", tabs: [{ id: "a" }, { id: "b" }, { id: "hidden", settled: true }] }] };

test("the published default bindings match the bundled guide", () => {
  const configured = readBindings(null, reference, "linux");
  assert.equal(configured.broken, undefined);
  assert.deepEqual(required(configured.good).keys, keyDefaults);
  for (const [section, bindings] of Object.entries(keyDefaults)) {
    assert.deepEqual(JSON.parse(reference)[section], bindings, section);
  }
});

test("Desktop owns native keys and disabled mode forwards the terminal binding", () => {
  const keysText = JSON.stringify({
    global: {
      x: "nix-whistle.key-x",
      y: "whistle.unknown",
      z: "nix-whistle.unknown",
    },
  });
  const polled = step(start(), { tick: true }, { ...world, keysText });
  assert.deepEqual(
    polled.effects.filter((e) => "write" in e),
    [],
  );
  assert.deepEqual(
    required(polled.effects.find((e) => "setShared" in e && e.setShared === "whistle.config")?.value).problems,
    [{ source: "keys.json", detail: "global › z: unknown whistle command nix-whistle.unknown" }],
  );
  const bound = step({ ...polled.model, mode: "whistle", field: "tabs" }, { command: "key-x" }, world);
  assert.deepEqual(
    bound.effects.filter((e) => "run" in e),
    [{ run: "tab.close", args: { id: "t" } }],
  );
  const disabled = step(
    start(),
    { command: "mode:whistle" },
    {
      ...world,
      configFiles: { defaults, user: '{"enabled":false}' },
      focused: { ...world.focused, terminal: "t7" },
      keys: [
        { section: "global", keys: "ctrl-g", action: "nix-whistle.mode:whistle" },
        { section: "terminal", keys: "ctrl-space", action: "nix-whistle.mode:whistle" },
      ],
    },
  );
  assert.deepEqual(
    disabled.effects.filter((e) => "typeKey" in e),
    [{ typeKey: "ctrl-space", terminal: "t7" }],
  );
});

test("a settings write compares the original text and rejects broken or stale input", () => {
  const user = '{ "custom": 42 }\n';
  const offered = ["Help", "app.help"];
  const modMappings = { "sheet-tabs": { v: 1, map: { g: { map: { q: offered } } } } };
  for (const [command, change] of [
    ["off", { enabled: false }],
    ["mappings-off:sheet-tabs", { mods: { "sheet-tabs": false } }],
    ['keep-mapping:{"mod":"sheet-tabs","keys":["g","q"]}', { map: { g: { map: { q: offered } } } }],
  ] as const) {
    const out = step(start(), { command }, { ...world, configFiles: { defaults, user }, modMappings });
    assert.deepEqual(
      out.effects.filter((e) => "write" in e),
      [{ write: "whistle.json", expected: user, text: JSON.stringify({ custom: 42, ...change }, null, 2) + "\n" }],
    );
    assert.deepEqual(required(out.model.files.user).json, { custom: 42 });
    const broken = step(out.model, { command }, { ...world, configFiles: { defaults, user: "{" }, modMappings });
    assert.deepEqual(
      broken.effects.filter((e) => "write" in e),
      [],
    );
    assert.equal(broken.model.events.at(-1)?.kind, "settings-broken");
  }
  const stale = step(start(), { wrote: "whistle.json", ok: false, error: "changed" }, world);
  assert.equal(stale.model.events.at(-1)?.kind, "settings-write-failed");
  assert.deepEqual(
    stale.effects.filter((e) => "write" in e),
    [],
  );
});

test("the guide honors visible scopes, active aliases and user overrides", () => {
  const paneKeys = shortcutGuide("main");

  assert.equal(desktop.submit, "F6");
  assert.equal(desktop.cancel, "F5");
  assert.deepEqual(desktop.browser.search, ["f7"]);
  const installed = JSON.stringify(shortcutGuide("main", { desktop }));
  for (const label of ["Ctrl+G", "Ctrl+Shift+Y", "F4", "F7", "Find on this page"]) {
    assert.ok(installed.includes(label));
  }
  for (const hidden of ["private", "F9", "Ctrl+Space"]) {
    assert.ok(!installed.includes(hidden));
  }
  const dialogRows = required(
    shortcutGuide("main", {
      desktop: desktopKeys(
        [
          { section: "dialog", keys: "f8", action: "dialog.pick" },
          { section: "dialog", keys: "b", action: "dialog.first" },
        ],
        "linux",
      ),
    }).find((g) => g.title === "Dialogs · Whistle"),
  ).rows;
  assert.deepEqual(
    dialogRows.map((r) => r.shortcut),
    ["b b", "F8"],
  );

  for (const [source, file] of [
    [undefined, "keybindings.toml"],
    ["keybindings.toml", "keybindings.toml"],
    ["keybindings.json", "keybindings.json"],
    ["../other", "keybindings.toml"],
  ]) {
    const view = clickGuide({}, { configFiles: { ...world.configFiles, bindingsSource: source } });
    assert.equal(guideProps(view).clientFile, file);
  }
  assert.deepEqual(guideProps(clickGuide()).whistleGuide, paneKeys);
  for (const ignored of [
    clickGuide({ mode: "type" }),
    clickGuide({ sequence: ["U"] }),
    clickGuide({}, { sticky: false }),
    clickGuide({}, { configFiles: { defaults, user: '{"map":{"?":null}}' } }),
    clickGuide({}, { configFiles: { defaults, user: '{"map":{"?":["Split","pane.split"]}}' } }),
  ]) {
    assert.ok(!ignored.effects.some(takesInput));
  }
  assert.equal(paneKeys[0].title, "Panes");
  assert.equal(paneKeys[0].here, true);
  assert.ok(paneKeys[0].rows.some((row) => row.shortcut === "G" && /bottom/.test(row.label)));
  assert.ok(required(paneKeys.find((g) => g.title === "List navigation")).rows.some((row) => row.shortcut === "g g"));
  assert.ok(required(paneKeys.find((g) => g.title === "Utilities · Menu")).rows.some((row) => row.shortcut === "U p"));
  assert.equal(maybeGuide("main", { sticky: false }), undefined);
  assert.equal(maybeGuide("main", {}, { mode: "type" }), undefined);
  assert.equal(maybeGuide("main", { configFiles: { defaults, user: '{"map":{"?":null}}' } }), undefined);
  assert.equal(maybeGuide("agents", { shared: { [agents]: { v: 3, keys: { "?": "Special" } } } }), undefined);
  assert.deepEqual(runs("main", "?", { configFiles: { defaults, user: '{"map":{"?":["My help","app.help"]}}' } }), [
    { run: "app.help", args: {} },
  ]);
});

test("client key remaps survive malformed reloads and release removed bindings", () => {
  const remapped = step(primary, { key: "Q" }, { ...world, ...managed });
  assert.deepEqual(guideProps(remapped).guideKeys, ["Q", "f1"]);
  assert.equal(publication(remapped).shortcutLabel, "Q");
  assert.equal(maybeGuide("main", managed), undefined);
  const hintState = publication(step(primary, { tick: true }, { ...world, ...managed, desktop }));
  assert.equal(required(hintState.welcome).fold, "o");
  assert.equal(required(hintState.welcome).expand, "Shift+Tab");
  assert.deepEqual(runs("tabs", "nx", managed), []);
  assert.deepEqual(runs("tabs", "bd", managed), runs("tabs", "nx"));
  assert.deepEqual(runs("tabs", "d", { configFiles: { ...client, user: '{"map":{"d":null}}' } }), []);
  for (const invalid of [
    "{",
    "[]",
    '{"review":{"unknown":[]}}',
    '{"actions":{"visual":"w"}}',
    '{"actions":{"close":["ctrl-"]}}',
    '{"actions":{"close":["ctrl-m","CTRL-m"]}}',
    '{"actions":{"close":["c"]}}',
    '{"__proto__":{}}',
  ]) {
    const output = step(remapped.model, { key: "f1" }, { ...world, configFiles: { ...client, bindings: invalid } });
    assert.equal(output.model.problems[0].source, "keybindings.json");
    assert.match(output.model.problems[0].detail, /last good/);
    assert.ok(output.effects.some((e) => "overlay" in e && e.overlay.mod === "help"));
  }
  const invalidToml = step(
    remapped.model,
    { key: "f1" },
    {
      ...world,
      configFiles: {
        defaults,
        user: null,
        bindingsSource: "keybindings.toml",
        bindingsProblem: "invalid TOML at line 12",
      },
    },
  );
  assert.equal(invalidToml.model.problems[0].source, "keybindings.toml");
  assert.match(invalidToml.model.problems[0].detail, /line 12.*last good/);
  assert.ok(invalidToml.effects.some((e) => "overlay" in e && e.overlay.mod === "help"));

  const removed = step(remapped.model, { key: "?" }, { ...world, configFiles: { ...client, bindings: null } });
  assert.ok(removed.effects.some((e) => "overlay" in e && e.overlay.mod === "help"));
  assert.equal(removed.model.problems.length, 0);
});

test("a native reload reserves active keys and restores only free aliases", () => {
  // A failed native reload leaves its previous shortcuts in place. Check
  // effective first strokes without exposing personal commands in shared state.
  const reserved = nativeStrokes(
    [
      { section: "layout:main", keys: "secondary-g", action: "nix-whistle.mode:whistle" },
      { section: "global", keys: "ctrl-X p", action: "send:private" },
      { section: "mod:nix-whistle", keys: "ctrl-z", action: "app.undo" },
      { section: "terminal", keys: "f4", action: "terminal.search" },
      { section: "terminal", keys: "f5", action: "terminal" },
      { section: "dialog", keys: "w", action: "dialog.pick" },
      { section: "layout:elsewhere", keys: "i", action: "app.history" },
      { section: "global", keys: "b", action: "nix-whistle.mode:type" },
      { section: "global", keys: "a", action: "nix-whistle.switch-mode" },
    ],
    "linux",
  );
  assert.deepEqual(reserved, ["ctrl-g", "ctrl-shift-x", "ctrl-z", "f4"]);
  const reload = (model: Model, bindings: string, nativeStrokes: Array<string>) =>
    step(
      model,
      { tick: true },
      {
        ...world,
        configFiles: { ...client, bindings, bindingsSource: "keybindings.toml", nativeStrokes },
      },
    );
  const usable = reload(primary, typeWith(["w"]), reserved);
  const caught = reload(usable.model, typeWith(["ctrl-g"]), reserved);
  assert.equal(required(caught.model.config).own.w, "type");
  assert.match(caught.model.problems[0].detail, /active Desktop.*movement.type.*last good/);
  assert.ok(!JSON.stringify(caught.effects).includes("private"));
  // An edit to the active native shortcuts alone must invalidate the cache.
  const released = reload(caught.model, typeWith(["ctrl-g"]), []);
  assert.equal(required(released.model.config).own["ctrl-g"], "type");
  assert.equal(released.model.problems.length, 0);

  // If Whistle rejected the edit instead, Desktop may have taken its
  // last good TYPE key. Only restore an alias free in both layers.
  const typo = JSON.stringify({ review: { next: ["k"] }, movement: { type: ["w"] }, actions: { guide: ["B"] } });
  const temporary = reload(released.model, typo, reserved);
  assert.equal(required(temporary.model.config).own.w, "type");
  assert.equal(required(temporary.model.config).own["ctrl-g"], undefined);
  assert.deepEqual(required(temporary.model.config).bindings.actions.guide, ["Q"]);
  assert.match(temporary.model.problems[0].detail, /review.next.*Use w for TYPE/);
  assert.equal(temporary.model.files.bindings, released.model.files.bindings);
  assert.equal(required(reload(temporary.model, typo, []).model.config).own["ctrl-g"], "type");
  const restored = reload(temporary.model, typeWith(["ctrl-g"]), []);
  assert.equal(restored.model.problems.length, 0);
  assert.equal(required(restored.model.config).own["ctrl-g"], "type");
  const incomplete = { nativeStrokes: reserved, bindingsProblem: "invalid TOML at line 9" };
  const incompleteBinding = readBindings(released.model.files.bindings, undefined, "linux", incomplete);
  const stillTyping = step(temporary.model, { tick: true }, { ...world, configFiles: { defaults, ...incomplete } });
  assert.equal(required(stillTyping.model.config).own.w, "type");
  assert.match(stillTyping.model.problems[0].detail, /line 9.*Use w/);
  assert.deepEqual(incompleteBinding.recovery?.movement.type, ["i"]);
  assert.match(required(incompleteBinding.broken), /line 9.*Use i/);
  const two = reload(primary, typeWith(["ctrl-g", "f2"]), []);
  assert.deepEqual(required(reload(two.model, typo, reserved).model.config).keys.type, ["f2"]);
  const wouldSteal = JSON.stringify({ movement: { type: ["x"] }, review: { next: ["g"] } });
  assert.deepEqual(required(reload(released.model, wouldSteal, reserved).model.config).keys.type, ["i"]);
  const bothTaken = reload(released.model, wouldSteal, [...reserved, "i"]);
  assert.match(bothTaken.model.problems[0].detail, /Free a movement.type shortcut/);
  assert.equal(required(bothTaken.model.config).own.x, undefined);
  assert.deepEqual(required(bothTaken.model.config).keys.type, []);
  const repaired = reload(bothTaken.model, typeWith(["w"]), reserved);
  assert.equal(required(repaired.model.config).own.w, "type");
  assert.equal(repaired.model.problems.length, 0);
});

test("configured guide, resize and menu bindings keep their local scopes", () => {
  // Dialog keys have their own scope and still default to g g here.
  const remappedGuide = shortcutGuide("main", full)
    .filter((g) => g.title !== "Dialogs · Whistle")
    .flatMap((g) => g.rows);
  assert.ok(remappedGuide.some((r) => r.shortcut === "q q" && r.label.includes("First item")));
  assert.ok(remappedGuide.some((r) => r.shortcut === "q" && r.label.includes("top")));
  assert.ok(remappedGuide.some((r) => r.shortcut === "1" && r.label.includes("horizontal")));
  assert.ok(remappedGuide.some((r) => r.shortcut === "Y q" && r.label === "PRs"));
  assert.ok(!remappedGuide.some((r) => ["U p", "T x", "g g", "Ctrl+U"].includes(r.shortcut)));
  for (const [field, before, after] of [
    ["main", "Tx", "Bd"],
    ["spaces", "Sn", "Zc"],
    ["main", "Ps", "WD"],
    ["agents", "Ar", "Je"],
    ["tabs", "Up", "Yq"],
  ]) {
    const commands = runs(field, before);
    assert.ok(commands.length > 0);
    assert.deepEqual(runs(field, after, full), commands);
  }
  assert.equal(step(primary, { key: "o" }, full).model.field, "spaces");
  assert.equal(step(primary, { key: "s" }, full).model.field, "main");
  assert.equal(step(primary, { key: "i" }, full).model.mode, "whistle");
  assert.equal(step(primary, { key: "w" }, full).model.mode, "type");
  const resize = step(primary, { key: "b" }, full).model;
  assert.equal(resize.resize?.kind, "pane");
  assert.equal(
    step(resize, { key: "," }, full)
      .effects.filter((e) => "run" in e)
      .find((e) => e.run === "pane.resize")?.args?.direction,
    "left",
  );
  assert.ok(!step(resize, { key: "h" }, full).effects.some((e) => "run" in e));
  const inMenu = step(primary, { key: "B" }, full).model;
  assert.equal(inMenu.sequence?.[0], "B");
  assert.ok(!step(inMenu, { key: "d" }, { ...full, spaces: [] }).effects.some((e) => "run" in e));
  const changedBindings = step(inMenu, { key: "x" }, { ...world, configFiles: { defaults, bindings: null } });
  assert.equal(changedBindings.model.sequence, null);
  assert.ok(!changedBindings.effects.some((e) => "run" in e));
  for (const config of [
    { movement: { type: [] } },
    { movement: { type: ["u"] } },
    { tabs: { close: ["escape"] } },
    { resize: { left: ["i"] } },
  ]) {
    const broken = step(
      primary,
      { tick: true },
      { ...world, configFiles: { defaults, bindings: JSON.stringify(config) } },
    );
    assert.equal(broken.model.problems[0].source, "keybindings.json");
  }
});

test("a prefixed action revalidates the target before dispatch", () => {
  assert.deepEqual(runs("tabs", "nx"), [
    { run: "tab.new", args: { space: "s" } },
    { run: "tab.close", args: { id: "t" } },
  ]);
  assert.deepEqual(runs("tabs", "Tn"), runs("tabs", "n"));
  assert.deepEqual(runs("main", "Tn"), runs("tabs", "n"));
  assert.deepEqual(runs("tabs", "n", { focused: null, spaces: [] }), [{ run: "tab.new", args: {} }]);
  assert.deepEqual(runs("spaces", "nx"), [
    { run: "mod.open", args: { name: "nix-space-session" } },
    { run: "space.close", args: { id: "s" } },
  ]);
  assert.deepEqual(runs("agents", "n"), [{ run: "mod.open", args: { name: "new-menu" } }]);
  assert.deepEqual(runs("agents", "x"), [{ run: "sheet-side.close-agent:kid", args: {} }]);
  assert.deepEqual(runs("agents", "x", { selectedAgent: null }), []);
  for (const [field, prefix, key, change] of [
    ["main", "S", "r", { focused: { ...world.focused, space: "other" } }],
    ["agents", "A", "x", { selectedAgent: "parent" }],
    ["agents", "A", "r", { selectedAgent: null }],
    ["agents", "T", "x", { spaces: [{ id: "s", tabs: [{ id: "other" }] }] }],
    ["tabs", "T", "n", { focused: { ...world.focused, space: "other" } }],
    ["agents", "A", "n", { focused: { ...world.focused, space: "other" } }],
    ["tabs", "P", "x", { paneNavigation: { pane: "q", visible: ["q"] } }],
  ] satisfies Array<[string, string, string, Partial<World>]>) {
    const menu = step({ ...start(), mode: "whistle", field }, { key: prefix }, world);
    const changed = step(menu.model, { key }, { ...world, ...change });
    assert.deepEqual(
      changed.effects.filter((e) => "run" in e),
      [],
    );
  }
  assert.deepEqual(runs("agents", "An"), runs("agents", "n"));
  assert.deepEqual(runs("agents", "Ax"), runs("agents", "x"));
  assert.deepEqual(runs("agents", "x", { shared: {} }), []);
  assert.deepEqual(runs("agents", "x", { shared: { [agents]: { v: 3, keys: { x: "Custom" } } } }), [
    { run: "sheet-side.keynav-key-x", args: {} },
  ]);
  assert.deepEqual(runs("tabs", "Tx"), runs("tabs", "x"));
  assert.deepEqual(runs("main", "nx"), [
    { run: "pane.focus", args: { pane: "p" } },
    { run: "pane.split", args: { pane: "p", direction: "right" } },
    { run: "pane.focus", args: { pane: "p" } },
    { run: "pane.close", args: { pane: "p" } },
  ]);
  assert.deepEqual(runs("spaces", "nx", { project: "/project" }), runs("spaces", "n"));
  assert.deepEqual(runs("spaces", "x", { spaceRows: [] }), []);
  assert.deepEqual(runs("tabs", "x", { spaces: [{ id: "s", tabs: [{ id: "t", settled: true }] }] }), []);
  assert.deepEqual(runs("main", "nx", { paneNavigation: { pane: "other" } }), []);
  assert.deepEqual(runs("utilities", "nx"), []);
});

test("pane movement and review actions stay with their visible utility", () => {
  // The frame owns movement between panes. Only Enter sends movement into
  // the open view, and it must never scroll or close the terminal behind it.
  for (const child of ["prs", "tasks", "automations", "browser"]) {
    const layout = structuredClone(world.layout);
    const panel = panelOf(layout);
    panel.hidden = false;
    required(panel.children)[0].active = child;
    const move = (field: string, key: string, direction: "right" | "down" = "right", adjacent = true) =>
      step(
        { ...start(), mode: "whistle", field },
        { key },
        { ...world, layout, paneNavigation: { pane: "p", panel: { direction, adjacent } } },
      ).model.field;
    assert.equal(move("main", "l", "right", false), "main");
    assert.equal(move("main", "l"), "panel");
    assert.equal(move("main", "j", "down"), "panel");
    assert.equal(move("panel", "h"), "main");
    assert.equal(move("panel", "k"), "utilities");
    assert.equal(move("panel", "k", "down"), "main");
    assert.equal(move("utilities", "j"), "panel");
    assert.equal(move("panel", "enter"), child);
    assert.equal(move(child, "p"), "main");
    const review = ["V", "C", "c", "[", "]", "{", "}", "f", "m", "r", "backspace"];
    assert.deepEqual(
      runs(child, review, { layout }).map((e) => e.run),
      child === "prs"
        ? [
            "visual",
            "comment",
            "previous-file",
            "next-file",
            "previous-hunk",
            "next-hunk",
            "browse-files",
            "merge-options",
            "review",
            "back",
          ].map((key) => `prs.keynav-${key}`)
        : [],
    );
    assert.deepEqual(runs("panel", review, { layout }), []);
    assert.deepEqual(runs(child, ["/", "\\"], { layout }), []);
    if (child === "prs") {
      const selecting = { layout, prView: { page: "list", lines: 0, pulls: 2 } };
      assert.deepEqual(
        runs(child, ["space", "m", "x"], selecting).map((e) => e.run),
        ["prs.keynav-skip", "prs.keynav-merge-options", "prs.keynav-close-selection"],
      );
      assert.equal(shortcutGuide(child, selecting)[0].title, "Pull requests · Visual Line");
      const prView = { page: "diff", lines: 2 };
      assert.deepEqual(runs(child, "C", { layout, prView }), []);
      assert.deepEqual(
        runs(child, "c", { layout, prView }).map((e) => e.run),
        ["prs.keynav-comment"],
      );
      assert.deepEqual(
        runs(child, ["pageup", "pagedown"], { ...full, layout }).map((e) => e.run),
        ["prs.keynav-page-up", "prs.keynav-page-down"],
      );
      const custom = { layout, prView, ...managed };
      assert.deepEqual(
        runs(child, "[],.cCymvVw", custom).map((e) => e.run),
        ["prs.keynav-previous-file", "prs.keynav-next-file", "prs.keynav-comment", "prs.keynav-visual"],
      );
      const result = clickGuide({ field: "prs" }, custom);
      const rows = guideProps(result).whistleGuide[0].rows;
      assert.ok(rows.some((r) => r.shortcut === "." && r.label === "Next file"));
      assert.ok(!rows.some((r) => r.shortcut === "]"));
      const navKeys = navigation(result);
      assert.deepEqual([navKeys.next, navKeys.comment, navKeys.merge, navKeys.visual], [".", "y", "", "w"]);
      // The toolbar and mode bar only have space for one alias per action.
      // The guide still teaches all usable keys in their configured order.
      const aliasKeys = JSON.stringify({
        review: { "next-file": [".", "]"], "previous-file": [",", "["], "next-hunk": ["F7", "}"] },
        resize: { left: [",", "h"], right: [".", "l"] },
      });
      const withAliases = (user: string | null) =>
        clickGuide(
          { field: "prs" },
          { layout, prView: { ...prView, hunks: true }, configFiles: { defaults, user, bindings: aliasKeys } },
        );
      const aliases = withAliases(null);
      const compact = navigation(aliases);
      assert.deepEqual([compact.previous, compact.next, compact.after], [",", ".", "F7"]);
      assert.equal(compact.resizePane, ",/j/k/.");
      assert.equal(compact.resizeSidebar, ",/.");
      const sections = guideProps(aliases).whistleGuide;
      assert.ok(sections[0].rows.some((r) => r.shortcut === ". / ]" && r.label === "Next file"));
      assert.ok(sections.some((s) => s.rows.some((r) => r.shortcut === ", / h / . / l")));
      const fallback = withAliases('{"map":{".":null}}');
      assert.equal(navigation(fallback).next, "]");
      const fallbackRows = guideProps(fallback).whistleGuide[0].rows;
      assert.ok(fallbackRows.some((r) => r.shortcut === "]" && r.label === "Next file"));
      const guide = shortcutGuide("prs", { layout, prView });
      assert.equal(guide[0].title, "Pull requests · Diff");
      assert.ok(guide[0].rows.some((row) => row.shortcut === "]" && row.label === "Next file"));
      assert.ok(guide[0].rows.some((row) => row.label === "Cancel selection"));
      assert.equal(
        shortcutGuide("prs", { layout, prView: { page: "browse", lines: 0 } })[0].title,
        "Pull requests · File browser",
      );
      assert.equal(maybeGuide("prs", { layout, prView }, { utilityInput: "prs" }), undefined);
      const delayed = clickGuide({ field: "prs", utilityInput: "prs" }, { layout, prView });
      assert.ok(!delayed.effects.some(takesInput));
      const section = (page: string, action?: PrView["action"], user?: string) =>
        shortcutGuide("prs", { layout, prView: { page, action, lines: 0 }, configFiles: { defaults, user } })[0];
      for (const [page, name] of [
        ["list", "Session list"],
        ["files", "Changes"],
        ["detail", "Overview"],
        ["merge", "Merge options"],
        ["stack", "Stack"],
        ["edit", "Links and comments"],
        ["review", "Review and handoff"],
      ]) {
        const current = section(page);
        assert.equal(current.title, `Pull requests · ${name}`);
        assert.equal(current.here, true);
      }
      const offers = (page: string, action: PrView["action"], key: string, user?: string) =>
        section(page, action, user).rows.some((row) => row.shortcut === key);
      assert.ok(section("detail", "return").rows.some((r) => r.shortcut === "Enter" && r.label.includes("Return")));
      assert.ok(!offers("detail", "loading", "f"));
      assert.ok(offers("detail", "merge", "m"));
      assert.ok(!offers("detail", undefined, "m"));
      assert.ok(!offers("detail", "merge", "m", '{"map":{"m":null}}'));
      assert.ok(offers("stack", "extend", "G Enter"));
      assert.ok(!offers("stack", "extend", "G Enter", '{"map":{"G":null}}'));
      assert.ok(!offers("stack", undefined, "G Enter"));
      assert.ok(section("stack", "extend").rows.some((row) => row.label.includes("additions")));
      assert.ok(section("stack", "create").rows.some((row) => row.label.includes("creating")));
      assert.ok(section("browse", "batches").rows.some((row) => row.label.includes("batch")));
      assert.ok(!section("browse").rows.some((row) => row.label.includes("batch")));
      const configFiles = {
        defaults,
        user: '{"map":{"]":null,"f":["Find help","app.help",{"text":"private argument"}]},"keys":{"down":["z"]}}',
      };
      const nav = (user?: string) =>
        navigation(
          step(
            { ...start(), mode: "whistle", field: "prs" },
            { tick: true },
            { ...world, layout, prView, configFiles: { defaults, user } },
          ),
        );
      assert.equal(nav().next, "]");
      assert.equal(nav().activateLast, "G Enter");
      assert.equal(nav('{"map":{"G":null}}').activateLast, "");
      assert.equal(nav('{"map":{"v":null}}').visual, "V");
      const keys = nav(configFiles.user);
      assert.equal(keys.next, "");
      assert.equal(keys.files, "");
      assert.equal(keys.move, "z/k");
      assert.ok(!JSON.stringify(keys).includes("private argument"));
      const onRow = (row?: PrView["row"]) =>
        shortcutGuide("prs", { layout, prView: { page: "diff", lines: 0, hunks: false, row } })[0].rows;
      assert.ok(!onRow().some((r) => r.shortcut === "}" || r.shortcut === "{"));
      assert.ok(onRow("thread").some((r) => r.label === "Open the selected thread"));
      assert.ok(onRow("back").some((r) => r.label === "Return to Changes"));
      for (const row of ["heading", "thread", "back"] as const) {
        assert.ok(!onRow(row).some((r) => /comment on|Visual Line/i.test(r.label)));
      }
      const changed = shortcutGuide("prs", { layout, prView, configFiles });
      assert.ok(!changed[0].rows.some((row) => row.shortcut === "]" || row.shortcut === "f"));
      assert.ok(changed[0].rows.some((row) => row.shortcut.startsWith("z /")));
      assert.ok(changed.flatMap((g) => g.rows).some((row) => row.shortcut === "f" && row.label === "Find help"));
      assert.ok(!JSON.stringify(changed).includes("private argument"));
      for (const key of review) {
        const bindings = (action: unknown) => ({
          layout,
          configFiles: { defaults, user: JSON.stringify({ map: { [key]: action } }) },
        });
        assert.deepEqual(runs(child, [key], bindings(null)), []);
        assert.deepEqual(runs(child, [key], bindings(["Help", "app.help"])), [{ run: "app.help", args: {} }]);
        assert.deepEqual(runs(child, [key], { layout }, { utilityInput: child }), []);
      }
    }
    for (const field of ["panel", child]) {
      assert.deepEqual(runs(field, "x", { layout }), [{ run: `sheet-tabs.close-utility:${child}:s`, args: {} }]);
      assert.deepEqual(runs(field, "x", { layout, configFiles: { defaults, user: '{"map":{"x":null}}' } }), []);
    }
    assert.deepEqual(
      runs(child, ["j", "k", "h", "l", "enter", "escape", "g", "g", "G", "ctrl-u", "ctrl-d", "i"], { layout }).map(
        (e) => e.run,
      ),
      ["down", "up", "left", "right", "pick", "cancel", "first", "last", "page-up", "page-down", "type"].map(
        (key) => `${child === "browser" ? "nix-browser" : child}.keynav-${key}`,
      ),
    );
    panel.hidden = true;
    assert.equal(move("main", "l"), "main");
  }
});

test("edge motions skip settled tabs and respect the folded project", () => {
  for (const key of ["gg", "0", "^", "G", "$"]) {
    const first = ["gg", "0", "^"].includes(key);
    assert.deepEqual(runs("tabs", key, tabs), [{ run: "tab.select", args: { id: first ? "a" : "b" } }]);
    assert.deepEqual(runs("utilities", key), [{ run: `sheet-tabs.keynav-${first ? "first" : "last"}`, args: {} }]);
  }
  // Entering from the left edge of an active pane must not revive another header.
  for (const folded of [false, true]) {
    const out = step(
      { ...start(), mode: "whistle", field: "main" },
      { key: "h" },
      {
        ...world,
        project: "/old",
        paneNavigation: { pane: "p", edges: { left: true, up: false } },
        foldedProjects: folded ? ["/project"] : [],
        spaceGroups: [{ path: "/old", sessions: [] }, ...world.spaceGroups],
      },
    );
    assert.equal(out.model.field, "spaces");
    assert.equal(
      out.effects.find((e) => "setShared" in e && e.setShared === "nix-whistle.project")?.value,
      folded ? "/project" : null,
    );
  }
  assert.deepEqual(runs("tabs", "g"), []);
  assert.deepEqual(runs("tabs", "G", { spaces: [] }), []);
  assert.deepEqual(runs("agents", "ggG"), [
    { run: "sheet-side.keynav-first", args: {} },
    { run: "sheet-side.keynav-last", args: {} },
  ]);
  assert.deepEqual(runs("spaces", "G"), [{ run: "space.select", args: { id: "s" } }]);
});

const sessions = {
  ...world,
  spaces: ["a", "s", "hidden", "b", "c"].map((id) => ({ id, tabs: [{ id: id + "-tab" }] })),
  spaceRows: ["a", "s", "b", "c"],
  spaceGroups: [
    { path: "/project", sessions: ["a", "s"] },
    { path: "/folded", sessions: ["hidden"], folded: true },
    { path: null, sessions: ["b", "c"] },
  ],
  foldedProjects: ["/folded"],
  spaceHover: "c",
  agentRows: true,
};
const normal: Model = { ...start(), mode: "whistle", field: "spaces" };

test("visual lines traverse tabs, agents and panes without acting on stale rows", () => {
  const range = visualLines(4, 2);
  assert.deepEqual([range.from, range.to, range.count], [2, 4, 3]);
  assert.deepEqual([1, 2, 3, 4, 5].map(range.includes), [false, true, true, true, false]);

  for (const field of ["agents", "tabs"]) {
    const tab = field === "tabs";
    const ids = tab ? ["a", "t", "b"] : ["parent", "kid", "other"];
    const current = { ...world, visibleAgents: ids, spaces: [{ id: "s", tabs: ids.map((id) => ({ id })) }] };
    let range: Model = step({ ...normal, field }, { key: "v" }, current).model;
    assert.equal(required(range.visual).kind, tab ? "tab" : "agent");
    for (const [key, expected] of [
      [tab ? "h" : "k", ids.slice(0, 2)],
      [tab ? "j" : "l", ids.slice(0, 2)],
      ["G", ids.slice(1)],
      ["space", [ids[1]]],
      ["space", ids.slice(1)],
    ] as const) {
      const result = step(range, { key }, current);
      assert.equal(
        result.effects.some((e) => "run" in e),
        false,
      );
      range = result.model;
      assert.deepEqual(selectedRows(required(range.visual)), expected);
    }
    assert.equal(shortcutGuide(field, current, range)[0].title, `${tab ? "Tabs" : "Agents"} · Visual Line`);
    const close = step(range, { key: "x" }, current);
    assert.deepEqual(confirmed(close).selection, range.visual);
    assert.equal(close.model.visual, undefined);
    if (!tab) {
      const removed = step(range, { key: "x" }, { ...current, shared: {} });
      assert.equal(removed.model.visual, undefined);
      assert.equal(removed.handled, true);
      assert.ok(!removed.effects.some(takesInput));
    }
    const changed = tab ? { focused: { ...current.focused, tab: "a" } } : { visibleAgents: ids.toReversed() };
    const stale = step(range, { key: "x" }, { ...current, ...changed });
    assert.equal(stale.model.visual, undefined);
    assert.equal(stale.effects.some(hasAction), false);
  }
  {
    const ids = ["left", "p", "below"];
    const panes = ids.map((pane) => ({ tab: "t", pane, zoomed: false, terminal: `term-${pane}` }));
    const current = { ...world, panes, paneNavigation: { pane: "p", visible: ids, hover: "left" } };
    const startPane = step({ ...normal, field: "main" }, { key: "V" }, current);
    assert.equal(navigation(startPane).close, "x");
    const startRange = startPane.model;
    assert.deepEqual(selectedRows(required(startRange.visual)), ["p"]);
    let range = step(startRange, { tick: true }, { ...current, paneNavigation: null }).model;
    for (const key of ["j", "space", "k", "g", "g"]) {
      const result = step(range, { key }, current);
      assert.ok(!result.effects.some((e) => "run" in e));
      range = result.model;
    }
    assert.deepEqual(selectedRows(required(range.visual)), ["left", "p"]);
    const end = step(range, { key: "G" }, current).model;
    assert.deepEqual(selectedRows(required(end.visual)), ["p"]);
    assert.deepEqual(end.published?.value.paneOutlines, { p: VISUAL_SECONDARY, below: VISUAL_ACCENT });
    assert.equal(step(end, { key: "escape" }, current).model.visual, undefined);
    for (const change of [
      { paneNavigation: { pane: "p", visible: ["p"] } },
      { focused: { ...world.focused, pane: "left" } },
    ]) {
      const stale = step(range, { key: "x" }, { ...current, ...change });
      assert.equal(stale.model.visual, undefined);
      assert.ok(!stale.effects.some(hasAction));
    }
  }
});

test("project headers select only their sessions, including after rebinding", () => {
  const visual = step(normal, { key: "V" }, sessions).model;
  assert.deepEqual(selectedRows(required(visual.visual)), ["s"]);
  const guideSelection = step(visual, { key: "?" }, sessions);
  assert.deepEqual(guideSelection.model.visual, visual.visual);
  const visualGuide = guideProps(guideSelection).whistleGuide;
  assert.equal(visualGuide[0].title, "Spaces · Visual Line");
  assert.ok(visualGuide[0].rows.some((row) => row.shortcut === "G" && /last session/.test(row.label)));
  assert.ok(visualGuide[0].rows.some((row) => row.shortcut === "Space"));
  // Selecting from a header does not change the active terminal or include
  // sessions from another group, even when extending to the last row.
  const header = { ...sessions, project: "/project", focused: { ...world.focused, space: "b" } };
  const headerShortcuts = (project: string, user?: string, patch = {}) =>
    shortcutGuide("spaces", {
      ...header,
      project,
      configFiles: { defaults, user },
      ...patch,
    })[0];
  const rebound = { ...header, configFiles: full.configFiles };
  const reboundRows = shortcutGuide("spaces", rebound)[0].rows;
  assert.ok(reboundRows.some((row) => row.shortcut === "v L x"));
  let reboundRange = step(normal, { key: "v" }, rebound).model;
  for (const key of ["G", "g", "g"]) {
    reboundRange = step(reboundRange, { key }, rebound).model;
  }
  assert.deepEqual(selectedRows(required(reboundRange.visual)), ["a"]);
  reboundRange = step(reboundRange, { key: "L" }, rebound).model;
  assert.deepEqual(selectedRows(required(reboundRange.visual)), ["a", "s"]);
  for (const key of ["q", "q"]) {
    reboundRange = step(reboundRange, { key }, rebound).model;
  }
  assert.deepEqual(selectedRows(required(reboundRange.visual)), ["a"]);
  const configuredHeader = { ...header, ...managed };
  const customHeader = clickGuide({ field: "spaces" }, configuredHeader);
  assert.ok(guideProps(customHeader).whistleGuide[0].rows.some((r) => r.shortcut === "w G d"));
  const customRange = step(normal, { key: "w" }, configuredHeader).model;
  let currentRange = step(customRange, { key: "G" }, configuredHeader).model;
  for (const key of ["x", "v", "space"]) {
    const noop = step(currentRange, { key }, configuredHeader);
    assert.deepEqual(noop.model.visual, currentRange.visual);
    assert.ok(!noop.effects.some(hasAction));
  }
  currentRange = step(currentRange, { key: "z" }, configuredHeader).model;
  assert.deepEqual(selectedRows(required(currentRange.visual)), ["a"]);
  assert.deepEqual(confirmedSessions(step(currentRange, { key: "d" }, configuredHeader)), currentRange.visual);
  assert.deepEqual(
    step(normal, { key: "o" }, configuredHeader).effects.find(
      (e) => "setShared" in e && e.setShared === "nix-whistle.folded-projects",
    )?.value,
    ["/folded", "/project"],
  );
  const expanded = headerShortcuts("/project");
  assert.equal(expanded.title, "Spaces · Expanded Space");
  assert.ok(expanded.rows.some((row) => row.shortcut === "v G x" && /all 2 visible sessions/.test(row.label)));
  assert.ok(!expanded.rows.some((row) => row.shortcut === "x"));
  const oneSession = headerShortcuts("/project", '{"map":{"G":null}}', { spaceRows: ["s"] });
  assert.ok(oneSession.rows.some((row) => row.shortcut === "v x"));
  const folded = headerShortcuts("/folded");
  assert.equal(folded.title, "Spaces · Folded Space");
  assert.ok(folded.rows.some((row) => row.shortcut === "Tab" && /Expand/.test(row.label)));
  assert.ok(!folded.rows.some((row) => /[vV]/.test(row.shortcut)));
  const emptyHeader = headerShortcuts("/empty", undefined, {
    spaceGroups: [{ path: "/empty", sessions: [] }, ...sessions.spaceGroups],
  });
  assert.equal(emptyHeader.title, "Spaces · Empty Space");
  assert.ok(!emptyHeader.rows.some((row) => /^v|^V|^Enter|^x/.test(row.shortcut)));
  assert.ok(!headerShortcuts("@standalone").rows.some((row) => /Edit/.test(row.label)));
  assert.ok(headerShortcuts("/project", '{"map":{"v":null}}').rows.some((row) => row.shortcut === "V G x"));
  for (const mapping of [{ x: null }, { G: null }, { v: null, V: null }, { x: ["My action", "app.help"] }]) {
    const section = headerShortcuts("/project", JSON.stringify({ map: mapping }));
    assert.ok(!section.rows.some((row) => row.shortcut.endsWith("G x")));
  }
  const sessionHelp = shortcutGuide("spaces", sessions)[0];
  assert.equal(sessionHelp.title, "Spaces · Session rows");
  assert.ok(sessionHelp.rows.some((row) => row.shortcut === "x"));
  assert.ok(!sessionHelp.rows.some((row) => row.shortcut.endsWith("G x")));
  let group = step(normal, { key: "v" }, header).model;
  assert.deepEqual(selectedRows(required(group.visual)), ["a"]);
  for (const key of ["G", "j"]) {
    group = step(group, { key }, header).model;
  }
  assert.deepEqual(selectedRows(required(group.visual)), ["a", "s"]);
  const groupClose = step(group, { key: "x" }, header);
  assert.deepEqual(selectedRows(confirmedSessions(groupClose)), ["a", "s"]);
  assert.equal(
    groupClose.effects.some((e) => "run" in e),
    false,
  );
  assert.equal(step(normal, { key: "V" }, { ...sessions, project: "/folded" }).model.visual, undefined);
  for (const changed of [
    { project: null },
    { spaceRows: ["s", "b", "c"] },
    { foldedProjects: ["/project"] },
    { focused: world.focused },
  ]) {
    const stale = step(group, { key: "x" }, { ...header, ...changed });
    assert.equal(stale.model.visual, undefined);
    assert.equal(stale.effects.some(hasAction), false);
  }
});

test("visual lines can skip sessions and reject a stale close", () => {
  const visual = step(normal, { key: "V" }, sessions).model;

  let subset = step(visual, { key: "j" }, sessions).model;
  subset = step(subset, { key: "space" }, sessions).model;
  subset = step(subset, { key: "j" }, sessions).model;
  assert.deepEqual(selectedRows(required(subset.visual)), ["s", "c"]);
  const subsetClose = step(subset, { key: "x" }, sessions);
  assert.deepEqual(selectedRows(confirmedSessions(subsetClose)), ["s", "c"]);
  subset = step(subset, { key: "k" }, sessions).model;
  assert.deepEqual(selectedRows(required(step(subset, { key: "space" }, sessions).model.visual)), ["s", "b"]);
  const empty = step(visual, { key: "space" }, sessions).model;
  assert.deepEqual(selectedRows(required(empty.visual)), []);
  const emptyActions = shortcutGuide("spaces", sessions, empty)[0].rows;
  assert.ok(!emptyActions.some((row) => row.shortcut === "x"));
  assert.ok(emptyActions.some((row) => row.shortcut === "Space"));
  assert.equal(step(empty, { key: "x" }, sessions).effects.some(hasAction), false);
  assert.equal(step(visual, { key: "v" }, sessions).model.visual, undefined);
  assert.equal(step(normal, { key: "V" }, { ...sessions, sticky: false }).model.visual, undefined);
  assert.deepEqual(runs("spaces", "Vx", sessions), [{ run: "space.close", args: { id: "s" } }]);
  assert.deepEqual(
    runs("spaces", "V", { ...sessions, configFiles: { defaults, user: '{"map":{"V":["Help","app.help"]}}' } }),
    [{ run: "app.help", args: {} }],
  );
  let selecting = visual;
  for (const [key, ids] of [
    ["j", ["s", "b"]],
    ["down", ["s", "b", "c"]],
    ["j", ["s", "b", "c"]],
    ["up", ["s", "b"]],
    ["k", ["s"]],
    ["k", ["a", "s"]],
    ["k", ["a", "s"]],
    ["G", ["s", "b", "c"]],
    ["g", ["s", "b", "c"]],
    ["g", ["a", "s"]],
  ] as const) {
    const out = step(selecting, { key }, sessions);
    assert.deepEqual(out.effects.filter(takesInput), []);
    assert.equal(out.model.field, "spaces");
    assert.deepEqual(selectedRows(required(out.model.visual)), ids);
    selecting = out.model;
  }
  for (const input of [{ key: "escape" }, { key: "V" }, { command: "mode:whistle" }]) {
    const cancelled = step(selecting, input, sessions);
    assert.equal(cancelled.model.visual, undefined);
    assert.equal(cancelled.model.mode, "whistle");
    assert.deepEqual(cancelled.effects.filter(hasAction), []);
  }
  const request = step(selecting, { key: "x" }, sessions);
  assert.equal(request.model.visual, undefined);
  assert.deepEqual(
    request.effects.filter((e) => "run" in e),
    [],
  );
  const dialogs = request.effects.filter((e) => "overlay" in e);
  assert.equal(dialogs.length, 1);
  assert.equal(dialogs[0].overlay.mod, "confirm");
  assert.deepEqual(selectedRows(confirmedSessions(request)), ["a", "s"]);
  for (const change of [
    { spaceRows: ["a", "s", "c", "b"] },
    { project: "/project" },
    { focused: { ...world.focused, space: "a" } },
    { spaces: sessions.spaces.slice(1) },
    { foldedProjects: ["/project", "/folded"] },
    { configFiles: { defaults, user: '{"map":{"x":null}}' } },
  ]) {
    const stale = step(selecting, { command: "key-x" }, { ...sessions, ...change });
    assert.deepEqual(stale.effects.filter(hasAction), []);
    assert.equal(stale.handled, true);
  }
});

test("picker and scrolling shortcuts honor per-field bindings", () => {
  assert.deepEqual(runs("tabs", "G", { configFiles: { defaults, user: '{"map":{"G":["Help","app.help"]}}' } }), [
    { run: "app.help", args: {} },
  ]);
  assert.deepEqual(
    runs("main", "gG")
      .filter((e) => e.run !== "pane.focus")
      .map((e) => e.run),
    ["terminal.scroll", "terminal.scroll"],
  );
  for (const field of ["agents", "spaces", "tabs", "main", "utilities"]) {
    assert.deepEqual(runs(field, ":"), [{ run: "mod.open:picker", args: {} }]);
    assert.deepEqual(runs(field, ["/", "\\", ",", "+", "-", "b", "L", "ctrl-n"]), []);
  }
  // The fallback profile uses the same picker key as the managed layout.
  assert.deepEqual(runs("main", ["/", "\\"], { sticky: false }), []);
  assert.deepEqual(runs("main", ":", { sticky: false }), [{ run: "mod.open:picker", args: {} }]);
  assert.deepEqual(runs("main", "0"), []);
  for (const field of ["spaces", "agents", "tabs", "utilities"]) {
    assert.deepEqual(runs(field, ["ctrl-u", "ctrl-d"]), []);
  }
  assert.deepEqual(runs("spaces", "r", { configFiles: { defaults, user: '{"map":{"r":null}}' } }), []);
  assert.deepEqual(runs("spaces", "r", { configFiles: { defaults, user: '{"map":{"r":["Custom","app.help"]}}' } }), [
    { run: "app.help", args: {} },
  ]);
  assert.deepEqual(
    runs("tabs", "/", { configFiles: { defaults, user: '{"map":{"/":["Go to","mod.open:picker"]}}' } }),
    [{ run: "mod.open:picker", args: {} }],
  );
  assert.deepEqual(runs("main", "rnx"), []);
  assert.deepEqual(runs("tabs", "nx", { sticky: false }), []);
  assert.deepEqual(runs("spaces", "x", { configFiles: { defaults, user: '{"map":{"x":null}}' } }), []);
  assert.deepEqual(runs("tabs", "nx", {}, { mode: "type" }), []);
  assert.deepEqual(
    runs("tabs", "nx", { configFiles: { defaults, user: '{"map":{"n":null,"x":["Help","app.help"]}}' } }),
    [{ run: "app.help", args: {} }],
  );
});

test("project edits and hovered panes only act on current targets", () => {
  function edit(key: string, overrides: Partial<World> = {}, state: Partial<Model> = {}) {
    const model: Model = { ...start(), mode: "whistle", field: "spaces", ...state };
    const out = step(model, { key }, { ...world, ...overrides });
    return overlay(out)?.props;
  }
  assert.deepEqual(runs("spaces", "x", { spaceHover: "/project" }), []);
  assert.deepEqual(runs("spaces", "x", { spaceHover: "missing" }), []);
  assert.deepEqual(runs("spaces", "x", { project: "/project", spaceHover: "s" }), runs("spaces", "x"));
  assert.deepEqual(runs("spaces", "Sr", { spaceHover: "/project" }), []);
  for (const commands of [null, [{ name: "mod.open", args: [{ name: "name" }] }]]) {
    for (const [key, action] of [
      ["e", "Edit"],
      ["x", "Remove"],
    ]) {
      const menu = step({ ...start(), mode: "whistle", field: "spaces" }, { key: "S" }, { ...world, commands });
      const pick = step(menu.model, { key }, { ...world, commands });
      assert.deepEqual(overlay(pick)?.props, { action, initial: "/project" });
      const empty = { ...world, commands, spaceRows: [] };
      const noRow = step({ ...start(), mode: "whistle", field: "spaces" }, { key: "S" }, empty);
      for (const prefix of [menu, noRow]) {
        const lost = step(prefix.model, { key }, empty);
        assert.deepEqual(lost.effects.filter(hasAction), []);
      }
    }
  }
  assert.deepEqual(runs("tabs", "x", { ...tabs, tabHover: "hidden" }), []);
  for (const keys of ["x", "Tx"]) {
    assert.deepEqual(runs("tabs", keys, { ...tabs, tabHover: "a" }), [{ run: "tab.close", args: { id: "a" } }]);
  }
  const hover = { paneNavigation: { pane: "p", hover: "other", visible: ["p", "other"] } };
  for (const keys of ["x", "Px"]) {
    assert.deepEqual(runs("main", keys, hover), [{ run: "pane.close", args: { pane: "other" } }]);
  }
  for (const keys of ["x", "Px", "n"]) {
    assert.deepEqual(runs("main", keys, { paneNavigation: { pane: "p", hover: "gone", visible: ["p"] } }), []);
  }
  assert.deepEqual(runs("main", "Pz", hover), [{ run: "pane.zoom", args: { pane: "other" } }]);
  assert.deepEqual(runs("main", "PH", hover), [{ run: "pane.swap", args: { direction: "left", pane: "other" } }]);
  assert.deepEqual(runs("main", "Pr", hover), [{ run: "pane.rename", args: { pane: "other" } }]);
  assert.deepEqual(edit("n", { spaceHover: "s" }), { action: "New session", target: "/project" });
  assert.deepEqual(edit("e"), { action: "Edit session", target: "s" });
  assert.deepEqual(edit("E", { spaceHover: "/project" }), { action: "Edit", target: "/project" });
  assert.equal(edit("e", { spaceHover: "missing" }), undefined);
  assert.equal(edit("e", { project: "/project", spaceHover: "s", foldedProjects: ["/project"] }), undefined);
  assert.equal(edit("e", { spaceRows: [] }), undefined);
  assert.equal(edit("e", {}, { field: "main" }), undefined);
  assert.equal(edit("e", {}, { mode: "type" }), undefined);
  assert.equal(edit("e", {}, { resize: { kind: "sidebar", id: "sidebar", px: 24 } }), undefined);
  assert.equal(edit("e", { configFiles: { defaults, user: '{"map":{"e":null}}' } }), undefined);
  assert.equal(edit("E", { configFiles: { defaults, user: '{"map":{"Shift-e":null}}' } }), undefined);
  const noExpand = step(
    { ...start(), mode: "whistle", field: "spaces" },
    { key: "shift-tab" },
    {
      ...world,
      project: "/project",
      foldedProjects: ["/project"],
      configFiles: { defaults, user: '{"map":{"Shift-Tab":null}}' },
    },
  );
  assert.equal(
    noExpand.effects.some((e) => "setShared" in e && e.setShared === "nix-whistle.folded-projects"),
    false,
  );
  assert.deepEqual(runs("spaces", "E", { configFiles: { defaults, user: '{"map":{"E":["Help","app.help"]}}' } }), [
    { run: "app.help", args: {} },
  ]);
});

test("the owner keeps last good keys on a rejected file and forgets them on removal", async () => {
  let source: ReturnType<typeof whistleKeybindings> = { file: "keybindings.toml", text: typeWith(["w"]) };
  const owner = mountInstalled<Whistle, object>(
    "addons/nix-whistle/main.js",
    {
      View: class {},
      appHome: () => "/fixture",
      readTextFile: async (path: string) => (path.endsWith(DEFAULTS) ? defaults : null),
      whistleKeybindings: () => source,
      keys: () => [],
      window: () => ({ platform: "linux" }),
    },
    { methods: ["readConfig"] },
  );
  await owner.readConfig();
  const valid = step(primary, { tick: true }, { ...world, configFiles: owner.configFiles });
  assert.equal(publication(valid).shortcutLabel, "Q");
  source = { file: "keybindings.toml", problem: "desktop.whistle would block movement.type" };
  await owner.readConfig();
  const bad = step(valid.model, { key: "Q" }, { ...world, configFiles: owner.configFiles });
  assert.equal(bad.model.problems[0]?.source, "keybindings.toml");
  assert.match(bad.model.problems[0].detail, /movement.type.*last good/);
  assert.deepEqual(guideProps(bad).guideKeys, ["Q"]);
  source = null;
  await owner.readConfig();
  const removed = step(bad.model, { tick: true }, { ...world, configFiles: owner.configFiles });
  assert.equal(publication(removed).shortcutLabel, "?");
  assert.deepEqual(removed.model.problems, []);
});

test("Resize routes and advertises only the active divider's directions, even with aliases", () => {
  const bindings = JSON.stringify({ resize: { left: [","], right: ["."], up: ["f6"], down: [] } });
  const context = { ...world, configFiles: { defaults, bindings } };
  for (const field of ["spaces", "agents", "main"]) {
    const pane = field === "main";
    const resizing = step({ ...normal, field }, { key: "r" }, context);
    assert.equal(resizing.model.resize?.kind, pane ? "pane" : "sidebar");
    const keys = navigation(resizing);
    assert.equal(pane ? keys.resizePane : keys.resizeSidebar, pane ? ",/F6/." : ",/.");
    const guide = guideProps(step(resizing.model, { key: "?" }, context)).whistleGuide[0];
    assert.equal(
      guide.rows.some((row) => row.shortcut === "F6"),
      pane,
    );
    const press = (key: string) => step(resizing.model, { key }, context).effects.filter(hasAction);
    assert.equal(press("f6").length, Number(pane));
    assert.deepEqual(press("j"), []);
    assert.equal(press(".").length, 1);
    const layout = structuredClone(context.layout);
    required(layout.children?.find((n) => n.id === "sidebar")).hidden = true;
    const lost = step(resizing.model, { key: "x" }, { ...context, layout, panes: [] });
    assert.equal(lost.model.resize, null);
    assert.equal(lost.handled, true);
    assert.ok(!lost.effects.some(takesInput));
  }
  assert.equal(step({ ...normal, field: "tabs" }, { command: "resize:24" }, context).model.resize, null);
});
