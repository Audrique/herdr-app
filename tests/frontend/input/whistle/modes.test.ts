import { defaults } from "../../fixtures/whistle";
import { test } from "bun:test";
import type { World } from "../../../../defaults/addons/nix-whistle/model";
import assert from "node:assert/strict";
import { start } from "../../../../defaults/addons/nix-whistle/model";
import { step } from "../../../../defaults/addons/nix-whistle/router";
import { desktopKeys } from "../../../../defaults/addons/nix-whistle/publication/shortcuts";
import {
  agents,
  clickGuide,
  desktop,
  full,
  guideProps,
  hasAction,
  maybeGuide,
  navigation,
  inSpaces,
  inPane,
  required,
  runs,
  shortcutGuide,
  takesInput,
  world,
} from "./fixtures";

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
  assert.equal(step(inPane, { key: "o" }, full).model.field, "spaces");
  assert.equal(step(inPane, { key: "s" }, full).model.field, "main");
  assert.equal(step(inPane, { key: "i" }, full).model.mode, "whistle");
  assert.equal(step(inPane, { key: "w" }, full).model.mode, "type");
  const resize = step(inPane, { key: "b" }, full).model;
  assert.equal(resize.resize?.kind, "pane");
  assert.equal(
    step(resize, { key: "," }, full)
      .effects.filter((e) => "run" in e)
      .find((e) => e.run === "pane.resize")?.args?.direction,
    "left",
  );
  assert.ok(!step(resize, { key: "h" }, full).effects.some((e) => "run" in e));
  const inMenu = step(inPane, { key: "B" }, full).model;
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
      inPane,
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

test("Resize routes and advertises only the active divider's directions, even with aliases", () => {
  const bindings = JSON.stringify({ resize: { left: [","], right: ["."], up: ["f6"], down: [] } });
  const context = { ...world, configFiles: { defaults, bindings } };
  for (const field of ["spaces", "agents", "main"]) {
    const pane = field === "main";
    const resizing = step({ ...inSpaces, field }, { key: "r" }, context);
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
  assert.equal(step({ ...inSpaces, field: "tabs" }, { command: "resize:24" }, context).model.resize, null);
});

test("pane commands use the live hover target", () => {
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
});
