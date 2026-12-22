import { frontend } from "./frontend";
import { expect, test } from "bun:test";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";

const defaults = join(import.meta.dir, "../defaults");
const { utilities } = await import(join(defaults, "addons/nix-whistle/utilities.ts"));
const read = (file: string) => readFileSync(join(defaults, file), "utf8");
const { eachNode, entryKey, fieldAt, fieldKey } = await import(join(defaults, "addons/nix-whistle/fields.ts"));
const { start, state, step } = await import(join(defaults, "addons/nix-whistle/step.ts"));
const layout = JSON.parse(read("layouts/main.json"));
const mappings = read("addons/nix-whistle/mappings.json");

type Node = { id: string; type: string; hidden?: boolean; active?: string };
type Block = Node & { content: { mod: string; props: { selectionField: string } } };
type Effect = { run?: string; typeKey?: string; setShared?: string };
function find<T extends Node = Node>(tree: object, id: string) {
  const matches: T[] = [];
  eachNode(tree, (node: T) => {
    if (node.id === id) matches.push(node);
  });
  expect(matches, `unique layout id: ${id}`).toHaveLength(1);
  return matches[0];
}
const body = find<Node & { children: Block[] }>(layout, "panel-body");
const ids = body.children.map((child) => child.id);

function world(platform = "linux") {
  return {
    layout: structuredClone(layout),
    platform,
    sticky: true,
    inputMode: "whistle",
    now: 1,
    folder: "nix-whistle",
    herdr: "0.1.20",
    configFiles: { defaults: mappings, user: null },
    shared: { [entryKey("utilities")]: { v: 3 } },
    focused: { space: "s", tab: "t", pane: "p" },
    paneNavigation: { pane: "p", panel: { adjacent: true, direction: "right" } },
  };
}
const normal = (field: string) => ({ ...start(), mode: "whistle", field, pane: "p" });
// Ignore publication and diagnostics; don't silently drop a second command or a typed-through key.
const actions = (out: { effects: Effect[] }) =>
  out.effects.filter((e) => e.run || e.typeKey).map((e) => e.run ?? e.typeKey);

function utility(host: object) {
  return new Function(
    ...Object.keys(host),
    frontend("shared/utility.ts")
      .replace(/^import [^;]+;/gm, "")
      .replace("export class", "return class"),
  )(...Object.values(host));
}

test("returning the keyboard from a utility preserves the terminal shown in the pane", () => {
  const calls: unknown[] = [];
  let current: { pane: string; shown?: string } | null = { pane: "p", shown: "machine/helper" };
  const Utility = utility({
    checking: () => false,
    props: () => ({ selectionField: "prs" }),
    focused: () => current,
    run: (...args: unknown[]) => calls.push(args),
  });
  const nav = new Utility("prs", { spawn() {} });
  const editor = { blur: () => calls.push("blur") };
  nav.restoreFocus(editor);
  current = { pane: "q" };
  nav.restoreFocus(editor);
  current = null;
  nav.restoreFocus(editor);
  expect(calls).toEqual([
    ["terminal.show", { pane: "p", terminal: "machine/helper" }],
    ["pane.focus", { pane: "q" }],
    "blur",
  ]);
});

test("the utility owner stops queued moves on focus and closes only its own session", async () => {
  const commands: string[] = [];
  const moves: string[] = [];
  let enabled = true;
  let pending = Promise.withResolvers<string>();
  const globals = {
    checking: () => false,
    managed: () => enabled,
    props: () => ({ selectionField: "prs" }),
    shared: () => ({ field: "prs", mode: "whistle" }),
    spaces: () => [{ id: "remote:s", active: true }],
    run: (command: string) => commands.push(command),
    nextCommand: () => pending.promise,
  };
  const Utility = utility(globals);
  const cx = { spawn: (task: (cx: object) => Promise<void>) => task(cx) };
  const nav = new Utility("prs", cx, (key: string) => moves.push(key));
  const deliver = async () => {
    pending.resolve("keynav-pick");
    pending = Promise.withResolvers<string>();
    await Promise.resolve();
  };
  await deliver();
  nav.input(true);
  await deliver(); // The shared TYPE publication hasn't arrived.
  nav.input(false);
  await deliver();
  expect(moves).toEqual(["pick", "pick"]);
  nav.close();
  expect(commands).toEqual([
    "nix-whistle.utility-input:prs",
    "nix-whistle.utility-blur:prs",
    "sheet-tabs.close-utility:prs:remote%3As",
  ]);
  // A blur may land after this copy has stopped managing the editor.
  nav.input(true);
  enabled = false;
  nav.input(false);
  enabled = true;
  await deliver();
  expect(moves).toHaveLength(3);
  expect(commands.at(-1)).toBe("nix-whistle.utility-input:prs");
});

test("the default stack and the shipped utility shortcuts agree", () => {
  expect(find<Block>(layout, "tabs").content).toMatchObject({ mod: "sheet-tabs", props: { selectionField: "tabs" } });
  expect(body.type).toBe("stack");
  expect(ids).toContain(body.active);
  expect(utilities.map(({ id }: { id: string }) => id)).toEqual(ids);
  const w = world();
  const menu = step(normal("main"), { key: "U" }, w);
  const shortcuts = state(menu.model, w).utilityShortcuts;
  for (const { id, mod, title, key } of utilities) {
    expect(find<Block>(layout, id).content.mod).toBe(mod);
    expect(title).not.toBeEmpty();
    expect(shortcuts[id]).toBe(`U ${key}`);
    expect(key).toMatch(/^[a-z]$/);
  }
  const items = menu.effects.find((e: Effect) => e.setShared === "whistle.hints").value.items;
  const commands: Record<string, string> = {};
  for (const { key } of items) {
    const runs = actions(step(menu.model, { key }, w));
    expect(runs).toHaveLength(1);
    commands[key] = String(runs[0]);
  }
  expect(commands).toMatchObject({
    p: "sheet-tabs.utility-prs:s",
    b: "sheet-tabs.utility-browser:s",
    a: "sheet-tabs.utility-automations:s",
    t: "sheet-tabs.utility-tasks:s",
    r: "sheet-tabs.utility-artifacts:s",
  });
  expect(Object.values(commands).sort()).toEqual(ids.map((id) => `sheet-tabs.utility-${id}:s`).sort());
  for (const platform of ["windows", "macos"]) {
    const other = world(platform);
    const prefix = step(normal("main"), { key: "U" }, other);
    expect(actions(step(prefix.model, { key: "b" }, other))).toEqual(["sheet-tabs.utility-browser:s"]);
  }
});

test("obsolete panel preferences cannot bring back retired utilities or hide available ones", () => {
  const w = world();
  const configured = step(normal("main"), { tick: true }, w);
  for (const panels of [[], ["files", "changes"]]) {
    const old = { ...w, panels };
    const prefix = step(configured.model, { key: "U" }, old);
    for (const key of ["f", "c"]) expect(actions(step(prefix.model, { key }, old))).toEqual([]);
    for (const { key, id } of utilities) {
      expect(actions(step(prefix.model, { key }, old))).toEqual([`sheet-tabs.utility-${id}:s`]);
    }
  }
});

test("utility menus stay in the original session, including when icons are hidden", () => {
  const w = { ...world(), shared: {} };
  w.focused.space = "remote:s";
  const menu = step(normal("main"), { key: "U" }, w);
  expect(actions(step(menu.model, { key: "b" }, w))).toEqual(["sheet-tabs.utility-browser:remote%3As"]);
  w.focused.space = "other";
  expect(actions(step(menu.model, { key: "b" }, w))).toEqual([]);
});

test("remapped utility prefixes and second keys stay pinned to the original session", () => {
  const bindings = JSON.stringify({ normal: { "menu-utilities": ["Y"] }, utilities: { prs: ["q", "."], browser: [] } });
  const w = { ...world(), configFiles: { defaults: mappings, user: null, bindings } };
  const menu = step(normal("main"), { key: "Y" }, w);
  const shortcuts = state(menu.model, w).utilityShortcuts;
  expect(shortcuts.prs).toBe("Y q");
  expect(shortcuts.browser).toBeUndefined();
  expect(actions(step(menu.model, { key: "p" }, w))).toEqual([]);
  expect(actions(step(menu.model, { key: "." }, w))).toEqual(["sheet-tabs.utility-prs:s"]);
  expect(actions(step(menu.model, { key: "q" }, { ...w, focused: { ...w.focused, space: "other" } }))).toEqual([]);
  const changed = { ...w, configFiles: { ...w.configFiles, user: '{"map":{"Y":{"map":{"q":null}}}}' } };
  const custom = step(normal("main"), { key: "Y" }, changed);
  expect(state(custom.model, changed).utilityShortcuts.prs).toBe("Y .");
  expect(actions(step(custom.model, { key: "q" }, changed))).toEqual([]);
});

test("a custom utility mapping keeps its original command and targeting", () => {
  const user = JSON.stringify({ map: { U: { map: { b: ["Personal", "sheet-tabs.utility-tasks"] } } } });
  const w = { ...world(), configFiles: { defaults: mappings, user } };
  const menu = step(normal("main"), { key: "U" }, w);
  w.focused.space = "other";
  expect(actions(step(menu.model, { key: "b" }, w))).toEqual(["sheet-tabs.utility-tasks"]);
});

test("a hidden stack choice is absent from the menu and the frame targets the visible fallback", () => {
  const w = world();
  find(w.layout, "panel").hidden = false;
  find(w.layout, "panel-body").active = "browser";
  find(w.layout, "browser").hidden = true;
  const menu = step(normal("main"), { key: "U" }, w);
  expect(actions(step(menu.model, { key: "b" }, w))).toEqual([]);
  expect(actions(step(normal("panel"), { key: "x" }, w))).toEqual(["sheet-tabs.close-utility:prs:s"]);
});

test("consecutive keys see changes to a reused layout and its active utility", () => {
  const w = world();
  const panel = find(w.layout, "panel");
  const stack = find(w.layout, "panel-body");
  const enter = () => step(normal("panel"), { key: "enter" }, w).model.field;
  panel.hidden = false;
  stack.active = "prs";
  expect(enter()).toBe("prs");
  stack.active = "tasks";
  expect(enter()).toBe("tasks");
  panel.hidden = true;
  expect(enter()).not.toBe("tasks");
});

for (const { id, content } of body.children) {
  const { mod, props } = content;
  test(`${id}: one shipped view, opted in only at its active stack slot`, () => {
    expect(find(layout, id)).toMatchObject({ type: "block", content: { props: { selectionField: id, bare: true } } });
    const roots = ["mods", "addons"].filter((root) => existsSync(join(defaults, root, mod, "mod.json")));
    expect(roots).toHaveLength(1);
    const dir = `${roots[0]}/${mod}`;
    const manifest = JSON.parse(read(`${dir}/mod.json`));
    expect(manifest.place).toBe("none");
    expect(manifest.focusable).not.toBe(true);
    expect(frontend(`${dir}/main.ts`).trim()).not.toBeEmpty();

    const w = world();
    const panel = find(w.layout, "panel");
    find(w.layout, "panel-body").active = id;
    expect(fieldAt(w.layout, id, [], w.shared)).toBeNull();
    panel.hidden = false;
    expect(fieldAt(w.layout, "panel", [], w.shared)).toMatchObject({ kind: "panel", child: id });
    expect(fieldAt(w.layout, id, [], w.shared)).toMatchObject({ mod, key: fieldKey(mod, props), utility: true });
    for (const other of ids.filter((x) => x !== id)) expect(fieldAt(w.layout, other, [], w.shared)).toBeNull();
    find<Block>(w.layout, id).content.props.selectionField = "not-this-copy";
    expect(fieldAt(w.layout, "panel", [], w.shared)).toBeNull();
  });

  test(`${id}: Enter selects in Normal; only subsequent keys drive the active view`, () => {
    const w = world();
    const panel = find(w.layout, "panel");
    panel.hidden = false;
    find(w.layout, "panel-body").active = id;
    const frame = step(normal("main"), { key: "l" }, w);
    expect(state(frame.model, w)).toMatchObject({ field: "panel", mode: "whistle", onTerminal: false });
    expect(actions(frame)).toEqual([]);
    const close = [`sheet-tabs.close-utility:${id}:s`];
    expect(actions(step(normal("utilities"), { key: "enter" }, { ...w, selectedUtility: id }))).toEqual([
      `sheet-tabs.keynav-pick:${id}:s`,
    ]);
    expect(actions(step(frame.model, { key: "x" }, w))).toEqual(close);
    expect(actions(step(normal("utilities"), { key: "x" }, { ...w, selectedUtility: id }))).toEqual([
      `sheet-tabs.keynav-close:${id}:s`,
    ]);
    expect(actions(step(normal("utilities"), { key: "x" }, { ...w, selectedUtility: "different" }))).toEqual([]);
    const inside = step(frame.model, { key: "enter" }, w);
    expect(state(inside.model, w)).toMatchObject({ field: id, mode: "whistle", onTerminal: false });
    expect(actions(inside)).toEqual([]);
    // Independent strokes from the same selection: no simulated editor or fake command consumer.
    for (const [key, command] of Object.entries({
      h: "left",
      j: "down",
      k: "up",
      l: "right",
      enter: "pick",
      i: "type",
      escape: "cancel",
    })) {
      const out = step(inside.model, { key }, w);
      expect(out.handled).toBe(true);
      expect(actions(out)).toEqual([`${mod}.keynav-${command}`]);
    }
    expect(actions(step(inside.model, { key: "x" }, w))).toEqual(close);
    expect(state(step(inside.model, { key: "p" }, w).model, w)).toMatchObject({ field: "main", mode: "whistle" });
    panel.hidden = true;
    const hidden = step(inside.model, { tick: true }, w);
    expect(state(hidden.model, w)).toMatchObject({ field: "main", onTerminal: true, mode: "whistle" });
    expect(actions(hidden)).toEqual([]);
  });
}

function split() {
  const w = world();
  return {
    ...w,
    panes: [
      { pane: "p", tab: "t", terminal: "one" },
      { pane: "q", tab: "t", terminal: "two" },
    ],
    paneNavigation: { pane: "p", visible: ["p", "q"] },
    focused: { ...w.focused, terminal: "one" },
  };
}

test("explicit key bindings can use the current pane without synchronous geometry, never a replacement", () => {
  const w = { ...split(), paneNavigation: null };
  const press = (field: string, key: string, changes = {}) =>
    step(normal(field), { command: `key-${key}` }, { ...w, ...changes });
  expect(press("tabs", "j").model.field).toBe("main");
  expect(press("main", "x").effects).toContainEqual({ run: "pane.close", args: { pane: "p" } });
  expect(press("main", "n").effects).toContainEqual({ run: "pane.split", args: { pane: "p", direction: "right" } });
  for (const field of ["main", "tabs"]) {
    const menu = press(field, "P");
    const close = (changes = {}) => step(menu.model, { command: "key-x" }, { ...w, ...changes });
    expect(close().effects).toContainEqual({ run: "pane.close", args: { pane: "p" } });
    for (const changes of [
      { panes: [] },
      { focused: { ...w.focused, tab: "other" } },
      { paneNavigation: { pane: "p", visible: ["q"] } },
    ]) {
      expect(actions(press("main", "x", changes))).toEqual([]);
      expect(actions(close(changes))).toEqual([]);
    }
    expect(actions(close({ focused: { ...w.focused, pane: "q" } }))).toEqual([]);
  }
});

test("Resize pins the container, survives ticks without geometry, and consumes the stroke that invalidated it", () => {
  const w = split();
  const resizing = step(normal("main"), { key: "r" }, w).model;
  expect(state(resizing, w).resize).toBe("pane");
  const tick = step(resizing, { tick: true }, { ...w, paneNavigation: null });
  expect(actions(step(tick.model, { key: "h" }, w))).toEqual(["pane.resize"]);
  for (const changed of [
    { focused: { ...w.focused, pane: "q", terminal: "two" }, paneNavigation: { pane: "q" } },
    { panes: [{ ...w.panes[0], zoomed: true }] },
    { paneNavigation: { pane: "q", visible: ["q"] } },
    { focused: { ...w.focused, tab: "new" } },
  ]) {
    for (const input of [{ key: "x" }, { command: "key-x" }, { key: "l" }]) {
      const out = step(resizing, input, { ...w, ...changed });
      expect(actions(out)).toEqual([]);
      expect(out.handled).toBe(true);
      expect(state(out.model, w).resize).toBeUndefined();
    }
  }
  const sidebar = step(normal("spaces"), { key: "r" }, w).model;
  expect(state(sidebar, w).resize).toBe("sidebar");
  expect(actions(step(sidebar, { key: "j" }, w))).toEqual([]);
  expect(actions(step(sidebar, { key: "l" }, w))).toEqual(["layout.resize"]);
  find(w.layout, "spaces").hidden = true;
  expect(actions(step(sidebar, { key: "l" }, w))).toEqual([]);
});

test("TYPE requires a real destination, never resets a displayed swap or escapes a utility frame", () => {
  const w = split();
  const type = (field: string, change = {}) => step(normal(field), { key: "i" }, { ...w, ...change });
  for (const change of [
    { focused: null },
    { panes: [] },
    { panes: [{ ...w.panes[0], terminal: null, mod: "info" }] },
    { paneNavigation: { pane: "q" } },
  ]) {
    const out = type("main", change);
    expect(out.model.mode).toBe("whistle");
    expect(actions(out)).toEqual([]);
  }
  const changed = { focused: { ...w.focused, pane: "q", terminal: "two" }, paneNavigation: { pane: "q" } };
  expect(type("tabs", changed).model).toMatchObject({ pane: "q", mode: "type" });
  expect(step(normal("tabs"), { key: "p" }, { ...w, ...changed }).model.pane).toBe("q");
  const swapped = { focused: { ...w.focused, shown: "helper" } };
  expect(type("main", swapped).model.mode).toBe("type");
  expect(actions(type("main", swapped))).toEqual([]);
  expect(actions(step(normal("main"), { key: "ctrl-u" }, { ...w, ...swapped }))).toEqual(["terminal.scroll"]);
  expect(actions(step(normal("main"), { key: "x" }, { ...w, ...swapped }))).toEqual(["pane.close"]);
  expect(actions(step(normal("main"), { key: "l" }, { ...w, ...swapped }))).toEqual(["pane.go"]);
  find(w.layout, "panel").hidden = false;
  for (const field of ["utilities", "panel"]) {
    expect(type(field).model.mode).toBe("whistle");
    expect(actions(type(field))).toEqual([]);
    expect(step(normal(field), { key: "r" }, w).model.resize).toBeNull();
  }
});

// Native focus belongs in the private desktop suite. Feed Utility's focus commands here,
// checking the public mode separately from the terminal gate.
test("Browser TYPE suspends navigation without arming terminal input; blur restores the body", () => {
  const w = world();
  const panel = find(w.layout, "panel");
  panel.hidden = false;
  find(w.layout, "panel-body").active = "browser";
  const inside = step(normal("panel"), { key: "enter" }, w);
  const typing = step(inside.model, { command: "utility-input:browser" }, w);
  expect(typing.model.mode).toBe("whistle");
  expect(state(typing.model, w)).toMatchObject({
    mode: "type",
    field: null,
    utilityInput: "browser",
    onTerminal: false,
  });
  expect(typing.effects).toContainEqual({ setShared: "keynav", value: { v: 3, active: null } });
  expect(actions(typing)).toEqual([]);
  for (const key of "hjklipx") {
    const out = step(typing.model, { key }, w);
    expect(out.handled).toBe(false);
    expect(actions(out)).toEqual([]);
  }
  for (const command of ["mode:type", "switch-mode", "first", "last", "resize:24"]) {
    const result = step(typing.model, { command }, w);
    expect(actions(result)).toEqual([]);
    expect(state(result.model, w).utilityInput).toBe("browser");
  }
  const back = step(typing.model, { command: "utility-blur:browser" }, w);
  expect(state(back.model, w)).toMatchObject({ mode: "whistle", field: "browser" });
  expect(actions(step(back.model, { key: "escape" }, w))).toEqual(["nix-browser.keynav-cancel"]);
  panel.hidden = true;
  const hidden = step(typing.model, { tick: true }, w);
  expect(state(hidden.model, w)).toMatchObject({ mode: "whistle", field: "main" });
  expect(actions(hidden)).toEqual([]);
});
