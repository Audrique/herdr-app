import { defaults } from "../../fixtures/whistle";
import type { whistleKeybindings } from "herdr";
import type Whistle from "../../../../defaults/addons/nix-whistle/main";
import { DEFAULTS } from "../../../../defaults/addons/nix-whistle/bindings/composition";
import { mountInstalled } from "../../fixtures/mount";
import { test } from "bun:test";
import type { Model } from "../../../../defaults/addons/nix-whistle/model";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { start } from "../../../../defaults/addons/nix-whistle/model";
import { step } from "../../../../defaults/addons/nix-whistle/router";
import {
  defaults as keyDefaults,
  nativeStrokes,
  readBindings,
} from "../../../../defaults/addons/nix-whistle/bindings/preferences";
import {
  client,
  desktop,
  guideProps,
  overlay,
  managed,
  maybeGuide,
  inPane,
  publication,
  required,
  runs,
  world,
} from "./fixtures";

const typeWith = (type: Array<string>) => JSON.stringify({ movement: { type }, actions: { guide: ["Q"] } });

const reference = readFileSync(new URL("../../../../docs/keybindings.json", import.meta.url), "utf8");

test("the published default bindings match the bundled guide", () => {
  const configured = readBindings(null, reference, "linux");
  assert.equal(configured.broken, undefined);
  assert.deepEqual(required(configured.good).keys, keyDefaults);
  for (const [section, bindings] of Object.entries(keyDefaults)) {
    assert.deepEqual(JSON.parse(reference)[section], bindings, section);
  }
});

test("Desktop owns native keys and disabled mode forwards the terminal binding", () => {
  assert.deepEqual(desktop.entryKeys, ["ctrl-g"]);
  const keysText = JSON.stringify({
    global: {
      x: "nix-whistle.key-x",
      y: "whistle.unknown",
      z: "nix-whistle.unknown",
    },
  });
  const polled = step(start(), { tick: true }, { ...world, keysText });
  assert.ok(!polled.effects.some((e) => "write" in e));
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
    assert.ok(!broken.effects.some((e) => "write" in e));
    assert.equal(broken.model.events.at(-1)?.kind, "settings-broken");
  }
  const stale = step(start(), { wrote: "whistle.json", ok: false, error: "changed" }, world);
  assert.equal(stale.model.events.at(-1)?.kind, "settings-write-failed");
  assert.ok(!stale.effects.some((e) => "write" in e));
});

test("client key remaps survive malformed reloads and release removed bindings", () => {
  const remapped = step(inPane, { key: "Q" }, { ...world, ...managed });
  assert.deepEqual(guideProps(remapped).guideKeys, ["Q", "f1"]);
  assert.equal(publication(remapped).shortcutLabel, "Q");
  assert.equal(maybeGuide("main", managed), undefined);
  const hintState = publication(step(inPane, { tick: true }, { ...world, ...managed, desktop }));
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
    assert.equal(overlay(output)?.mod, "help");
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
  assert.equal(overlay(invalidToml)?.mod, "help");

  const removed = step(remapped.model, { key: "?" }, { ...world, configFiles: { ...client, bindings: null } });
  assert.equal(overlay(removed)?.mod, "help");
  assert.equal(removed.model.problems.length, 0);
});

const reload = (model: Model, bindings: string, nativeStrokes: Array<string>) =>
  step(
    model,
    { tick: true },
    {
      ...world,
      configFiles: { ...client, bindings, bindingsSource: "keybindings.toml", nativeStrokes },
    },
  );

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
  const usable = reload(inPane, typeWith(["w"]), reserved);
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
  const two = reload(inPane, typeWith(["ctrl-g", "f2"]), []);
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
  const valid = step(inPane, { tick: true }, { ...world, configFiles: owner.configFiles });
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
