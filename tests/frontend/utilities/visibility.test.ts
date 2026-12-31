import { mountInstalled } from "../fixtures/mount";
import { mainLayout as layout, baseWorld, defaults as mappings } from "../fixtures/whistle";
import type { LayoutNode } from "../../../defaults/frontend";
import type { Utility } from "../../../defaults/shared/desktop/utility";
import type { Kept } from "../../../defaults/addons/nix-whistle-ui/ui";
import type { Model, Step, World } from "../../../defaults/addons/nix-whistle/model";
import { utilities } from "../../../defaults/shared/whistle/utilities";
import { eachNode, entryKey, fieldAt, fieldKey } from "../../../defaults/addons/nix-whistle/focus/fields";
import { state } from "../../../defaults/addons/nix-whistle/publication/state";
import { start } from "../../../defaults/addons/nix-whistle/model";
import { step } from "../../../defaults/addons/nix-whistle/router";
import { desktopKeys } from "../../../defaults/addons/nix-whistle/publication/shortcuts";
import { ui } from "../../../defaults/addons/nix-whistle-ui/ui";
import { isObject } from "../../../defaults/shared/json";
import assert from "node:assert/strict";
import { expect, test } from "bun:test";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { transpileModule } from "../../../scripts/frontend/compiler";

const defaults = join(import.meta.dir, "../../../defaults");
function find(tree: LayoutNode, id: string) {
  const matches: Array<LayoutNode> = [];
  eachNode(tree, (node) => {
    if (node.id === id) {
      matches.push(node);
    }
  });
  expect(matches, `unique layout id: ${id}`).toHaveLength(1);
  return matches[0];
}
function contentOf(node: LayoutNode) {
  const { mod, props } = node.content ?? {};
  assert(mod && props && props.selectionField, `missing selection field for ${node.id}`);
  return { mod, props };
}
const body = find(layout, "panel-body");
assert(body.children);
const ids = body.children.map((child) => child.id);

function world(platform = "linux") {
  return {
    ...baseWorld,
    layout: structuredClone(layout),
    platform,
    shared: { [entryKey("utilities")]: { v: 3 } },
    focused: { space: "s", tab: "t", pane: "p", terminal: null, shown: null },
    paneNavigation: { pane: "p", panel: { adjacent: true, direction: "right" } },
  } satisfies World;
}
const normal = (field: string): Model => ({ ...start(), mode: "whistle", field, pane: "p" });
const actions = (out: Step) => out.effects.flatMap((e) => ("run" in e ? [e.run] : "typeKey" in e ? [e.typeKey] : []));

type TestUtility = Pick<Utility, "input" | "normal" | "close"> & { restoreFocus(editor: { blur(): void }): void };
function utility(host: object, cx: object, move: (key: string) => void = () => {}) {
  return mountInstalled<TestUtility>("mods/prs/shared/desktop/utility.js", host, {
    name: "Utility",
    args: ["prs", cx, move],
    methods: ["restoreFocus", "input", "normal", "close"],
  });
}

test("returning the keyboard from a utility preserves the terminal shown in the pane", () => {
  const calls: Array<unknown> = [];
  let current: { pane: string; shown?: string } | null = { pane: "p", shown: "machine/helper" };
  const nav = utility(
    {
      checking: () => false,
      props: () => ({ selectionField: "prs" }),
      focused: () => current,
      run: (...args: Array<unknown>) => calls.push(args),
    },
    { spawn() {} },
  );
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
  const commands: Array<string> = [];
  const moves: Array<string> = [];
  let enabled = true;
  let pending = Promise.withResolvers<string>();
  const globals = {
    checking: () => false,
    props: () => ({ selectionField: "prs" }),
    shared: (key: string) => (key === "layout" ? "main" : { field: "prs", mode: "whistle", sticky: true, enabled }),
    spaces: () => [{ id: "remote:s", active: true }],
    run: (command: string) => commands.push(command),
    nextCommand: () => pending.promise,
  };
  const cx = { spawn: (task: (cx: object) => Promise<void>) => task(cx) };
  const nav = utility(globals, cx, (key: string) => moves.push(key));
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
  nav.input(true);
  nav.normal();
  nav.normal();
  expect(commands.slice(-2)).toEqual(["nix-whistle.utility-input:prs", "nix-whistle.utility-release:prs"]);
});

test("the default stack and the shipped utility shortcuts agree", () => {
  expect(find(layout, "tabs").content).toMatchObject({ mod: "sheet-tabs", props: { selectionField: "tabs" } });
  expect(body.type).toBe("stack");
  assert(body.active);
  expect(ids).toContain(body.active);
  expect(utilities.map(({ id }: { id: string }) => id)).toEqual(ids);
  const w = world();
  const menu = step(normal("main"), { key: "U" }, w);
  const shortcuts = state(menu.model, w).utilityShortcuts;
  assert(shortcuts);
  for (const { id, mod, title, key } of utilities) {
    expect(contentOf(find(layout, id)).mod).toBe(mod);
    expect(title).not.toBeEmpty();
    expect(shortcuts[id]).toBe(`U ${key}`);
    expect(key).toMatch(/^[a-z]$/);
  }
  const hints = menu.effects.find((e) => "setShared" in e && e.setShared === "whistle.hints")?.value;
  assert(hints);
  const items = hints.items;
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
    for (const key of ["f", "c"]) {
      expect(actions(step(prefix.model, { key }, old))).toEqual([]);
    }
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
  assert(shortcuts);
  expect(shortcuts.prs).toBe("Y q");
  expect(shortcuts.browser).toBeUndefined();
  expect(actions(step(menu.model, { key: "p" }, w))).toEqual([]);
  expect(actions(step(menu.model, { key: "." }, w))).toEqual(["sheet-tabs.utility-prs:s"]);
  expect(actions(step(menu.model, { key: "q" }, { ...w, focused: { ...w.focused, space: "other" } }))).toEqual([]);
  const changed = { ...w, configFiles: { ...w.configFiles, user: '{"map":{"Y":{"map":{"q":null}}}}' } };
  const custom = step(normal("main"), { key: "Y" }, changed);
  expect(state(custom.model, changed).utilityShortcuts?.prs).toBe("Y .");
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

for (const node of body.children) {
  const { id } = node;
  const { mod, props } = contentOf(node);
  test(`${id}: one shipped view, opted in only at its active stack slot`, () => {
    expect(find(layout, id)).toMatchObject({ type: "block", content: { props: { selectionField: id, bare: true } } });
    const roots = ["mods", "addons"].filter((root) => existsSync(join(defaults, root, mod, "mod.json")));
    expect(roots).toHaveLength(1);
    const dir = `${roots[0]}/${mod}`;
    const manifest: unknown = JSON.parse(readFileSync(join(defaults, dir, "mod.json"), "utf8"));
    assert(isObject(manifest));
    expect(manifest.place).toBe("none");
    expect(manifest.focusable).not.toBe(true);
    expect(transpileModule(`${dir}/main.ts`).trim()).not.toBeEmpty();

    const w = world();
    const panel = find(w.layout, "panel");
    find(w.layout, "panel-body").active = id;
    expect(fieldAt(w.layout, id, [], w.shared)).toBeNull();
    panel.hidden = false;
    expect(fieldAt(w.layout, "panel", [], w.shared)).toMatchObject({ kind: "panel", child: id });
    expect(fieldAt(w.layout, id, [], w.shared)).toMatchObject({ mod, key: fieldKey(mod, props), utility: true });
    for (const other of ids.filter((x) => x !== id)) {
      expect(fieldAt(w.layout, other, [], w.shared)).toBeNull();
    }
    contentOf(find(w.layout, id)).props.selectionField = "not-this-copy";
    expect(fieldAt(w.layout, "panel", [], w.shared)).toBeNull();
  });

  test(`${id}: fullscreen follows the open utility from frame to contents and through editing`, () => {
    const w = world();
    find(w.layout, "panel").hidden = false;
    const stack = find(w.layout, "panel-body");
    stack.active = id;
    const frame = step(normal("panel"), { key: "f" }, w);
    const pin = { kind: "utility", id, space: "s" } as const;
    expect(actions(frame)).toEqual([]);
    expect(state(frame.model, w).fullscreen).toEqual(pin);
    expect(step(frame.model, { key: "f" }, w).model.fullscreen).toBeUndefined();
    const inside = step(frame.model, { key: "enter" }, w);
    expect(inside.model.field).toBe(id);
    expect(inside.model.fullscreen).toEqual(pin);
    const direct = step(normal(id), { key: "f" }, w);
    if (id === "prs") {
      expect(actions(direct)).toEqual(["prs.keynav-browse-files"]);
      expect(direct.model.fullscreen).toBeUndefined();
    } else {
      expect(direct.model.fullscreen).toEqual(pin);
    }
    const editing = step(inside.model, { command: `utility-input:${id}` }, w);
    expect(state(editing.model, w)).toMatchObject({ fullscreen: pin, mode: "type", utilityInput: id });
    expect(step(editing.model, { key: "f" }, w).handled).toBe(false);
    const back = step(editing.model, { command: `utility-release:${id}` }, w);
    expect(back.model.fullscreen).toEqual(pin);
    expect(step(back.model, { key: "p" }, w).model.fullscreen).toBeUndefined();
    const escape = step(back.model, { key: "escape" }, w);
    expect(actions(escape)).toEqual([]);
    expect(escape.model.field).toBe(id);
    expect(escape.model.fullscreen).toBeUndefined();
    const other = { ...w, focused: { ...w.focused, space: "other" } };
    expect(step(frame.model, { tick: true }, other).model.fullscreen).toBeUndefined();
    stack.active = ids.find((other) => other !== id);
    const stale = step(frame.model, { key: "x" }, w);
    expect(actions(stale)).toEqual([]);
    expect(stale.model.fullscreen).toBeUndefined();
    find(w.layout, "panel").hidden = true;
    expect(step(inside.model, { tick: true }, w).model.fullscreen).toBeUndefined();
  });

  test(`${id}: Resize follows the visible utility and leaves the terminal alone`, () => {
    const w = world();
    const stack = find(w.layout, "panel-body");
    stack.active = id;
    find(w.layout, "panel").hidden = false;
    for (const field of ["panel", id]) {
      const resize = step(normal(field), { key: "r" }, w);
      if (field === "prs") {
        expect(actions(resize)).toEqual(["prs.keynav-review"]);
        continue;
      }
      expect(state(resize.model, w)).toMatchObject({ field, resize: "panel", onTerminal: false });
      const tick = step(resize.model, { tick: true }, { ...w, paneNavigation: null });
      expect(step(tick.model, { key: "h" }, w).effects).toContainEqual({
        run: "layout.resize-panel",
        args: { id, direction: "left", px: 24 },
      });
      const stacked = { ...w, paneNavigation: { pane: "p", panel: { adjacent: true, direction: "down" as const } } };
      expect(actions(step(tick.model, { key: "k" }, stacked))).toEqual(["layout.resize-panel"]);
      const done = step(tick.model, { command: "switch-mode" }, w);
      expect(done.model.resize).toBeNull();
      expect(done.model.field).toBe(field);
      expect(actions(done)).toEqual([]);
      expect(actions(step(tick.model, { key: "x" }, { ...w, focused: { ...w.focused, space: "other" } }))).toEqual([]);
      stack.active = ids.find((other) => other !== id);
      const lost = step(tick.model, { key: "h" }, w);
      expect(lost.model.resize).toBeNull();
      expect(actions(lost)).toEqual([]);
      stack.active = id;
    }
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
    const strip = step(hidden.model, { key: "u" }, w);
    expect(state(step(strip.model, { tick: true }, w).model, w).field).toBe("utilities");
  });
}

function split() {
  const w = world();
  return {
    ...w,
    panes: [
      { pane: "p", tab: "t", terminal: "one", zoomed: false },
      { pane: "q", tab: "t", terminal: "two", zoomed: false },
    ],
    paneNavigation: { pane: "p", visible: ["p", "q"] },
    focused: { ...w.focused, terminal: "one" },
  };
}

test("fullscreen follows the selected pane across typing, independent of hover and zoom", () => {
  const w = split();
  const pin = { kind: "pane", id: "p", tab: "t" } as const;
  const full = step(normal("main"), { key: "f" }, { ...w, paneNavigation: { ...w.paneNavigation, hover: "q" } });
  expect(state(full.model, w).fullscreen).toEqual(pin);
  expect(actions(full)).toEqual([]);
  expect(step(full.model, { key: "r" }, w).model.fullscreen).toBeUndefined();
  expect(step(full.model, { key: "s" }, w).model.fullscreen).toBeUndefined();
  const typing = step(full.model, { key: "i" }, w);
  expect(typing.model).toMatchObject({ mode: "type", fullscreen: pin });
  expect(step(typing.model, { key: "f" }, w).handled).toBe(false);
  const back = step(typing.model, { command: "switch-mode" }, { ...w, paneNavigation: null });
  expect(back.model).toMatchObject({ mode: "whistle", fullscreen: pin });
  expect(step(back.model, { key: "f" }, w).model.fullscreen).toBeUndefined();
  const moved = { ...w, paneNavigation: null, focused: { ...w.focused, pane: "q" } };
  const stale = step(full.model, { key: "x" }, moved);
  expect(actions(stale)).toEqual([]);
  expect(stale.model.fullscreen).toBeUndefined();
  expect(step(full.model, { tick: true }, { ...w, focused: null }).model.fullscreen).toBeUndefined();
  w.panes[0].zoomed = true;
  expect(step(normal("main"), { key: "f" }, w).model.fullscreen).toEqual(pin);
});

test("fullscreen is a remappable Normal action limited to panes and open utilities", () => {
  const w = split();
  for (const field of ["spaces", "agents", "tabs", "utilities", "panel", "tasks"]) {
    expect(step(normal(field), { key: "f" }, w).model.fullscreen).toBeUndefined();
  }
  for (const key of ["r", "v", "U"]) {
    const mode = step(normal("main"), { key }, w);
    expect(step(mode.model, { key: "f" }, w).model.fullscreen).toBeUndefined();
  }
  const cfg = { ...w, configFiles: { ...w.configFiles, bindings: '{"actions":{"fullscreen":["F"]}}' } };
  expect(step(normal("main"), { key: "f" }, cfg).model.fullscreen).toBeUndefined();
  const changed = step(normal("main"), { key: "F" }, cfg);
  expect(state(changed.model, cfg)).toMatchObject({ fullscreenKey: "F", fullscreen: { id: "p" } });
  const unbound = { ...w, configFiles: { ...w.configFiles, user: '{"map":{"f":null}}' } };
  const off = step(normal("main"), { key: "f" }, unbound);
  expect(off.model.fullscreen).toBeUndefined();
  expect(state(off.model, unbound).fullscreenKey).toBeUndefined();
});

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
  const changed = {
    focused: { ...w.focused, pane: "q", terminal: "two" },
    paneNavigation: { pane: "q" },
  };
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
  }
  expect(step(normal("utilities"), { key: "r" }, w).model.resize).toBeNull();
});

test("the Spaces edit action edits the Browser address from the frame and inside the utility", () => {
  const w = world();
  find(w.layout, "panel").hidden = false;
  find(w.layout, "panel-body").active = "browser";
  const frame = step(normal("panel"), { tick: true }, w).model;
  const content = step(frame, { key: "enter" }, w).model;
  for (const model of [frame, content]) {
    expect(actions(step(model, { key: "e" }, w))).toEqual(["nix-browser.edit:s"]);
    expect(state(model, w).navigation?.edit).toBe("e");
  }
  const bindings = JSON.stringify({ actions: { edit: ["E"] } });
  const changed = { ...w, configFiles: { defaults: mappings, user: null, bindings } };
  const remapped = step(frame, { tick: true }, changed).model;
  expect(actions(step(remapped, { key: "E" }, changed))).toEqual(["nix-browser.edit:s"]);
  expect(actions(step(remapped, { key: "e" }, changed))).toEqual([]);
  find(w.layout, "panel-body").active = "tasks";
  expect(actions(step(frame, { key: "e" }, w))).toEqual([]);
  expect(state(frame, w).navigation?.edit).toBe("");
});

// Native focus belongs in the private desktop suite. Feed Utility's focus commands here,
// checking the public mode separately from the terminal gate.
test("a mouse launch returns to Browser in Whistle only on explicit release", () => {
  const w = world();
  find(w.layout, "panel").hidden = false;
  find(w.layout, "panel-body").active = "browser";
  const typing = step(start(), { command: "utility-input:browser" }, w).model;
  const leave = (command: string) => step(typing, { command }, w);
  expect(state(leave("utility-blur:browser").model, w)).toMatchObject({ mode: "type", field: null });
  expect(state(leave("utility-release:tasks").model, w).utilityInput).toBe("browser");
  expect(state(leave("utility-release:browser").model, w)).toMatchObject({ mode: "whistle", field: "browser" });
});

test("a live browser uses panel motion after leaving TYPE and accepts Insert from the frame", () => {
  const w = world();
  find(w.layout, "panel").hidden = false;
  find(w.layout, "panel-body").active = "browser";
  const live = (direction: "right" | "down") => ({
    ...w,
    spaces: [{ id: "s", tabs: [{ id: "t" }] }],
    spaceRows: ["s"],
    paneNavigation: { pane: "p", panel: { adjacent: true, direction, nativeBrowser: true } },
  });
  const frame = normal("panel");
  expect(actions(step(frame, { key: "i" }, live("right")))).toEqual(["browser.open"]);
  const typing = step(frame, { command: "utility-input:browser" }, w).model;
  const back = step(typing, { command: "utility-release:browser" }, w).model;
  const move = (key: string, direction: "right" | "down") => step(back, { key }, live(direction)).model.field;
  expect(move("h", "right")).toBe("main");
  expect(move("k", "right")).toBe("utilities");
  expect(move("k", "down")).toBe("main");
  expect(move("h", "down")).toBe("spaces");
  // When the native window closes, navigation belongs to the address and settings again.
  expect(actions(step(back, { key: "h" }, w))).toEqual(["nix-browser.keynav-left"]);
});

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

const desktopDefaults = desktopKeys(null, "linux");
type BarOverrides = Partial<World & Kept>;
type PrView = NonNullable<World["prView"]>;

function barLabel(field: string, context: BarOverrides = {}, model: Partial<Model> = {}, prView: PrView | null = null) {
  const w = {
    ...split(),
    shared: {
      [entryKey(fieldKey("sheet-side", { part: "agents", selectionField: "agents" }))]: { v: 3 },
      [entryKey("utilities")]: { v: 3 },
    },
    desktop: { ...desktopDefaults, cancel: "Esc", entry: "Ctrl+Space" },
    flash: null,
    last: null,
    viewport: null,
    folder: "nix-whistle-ui",
    spaces: [
      { id: "s", tabs: [{ id: "t" }] },
      { id: "s2", tabs: [{ id: "t2" }] },
    ],
    spaceRows: ["s", "s2"],
    spaceGroups: [{ path: "/project", sessions: ["s", "s2"] }],
    ...context,
  };
  find(w.layout, "panel").hidden = false;
  find(w.layout, "panel-body").active = "prs";
  const configured = step(normal(field), { tick: true }, w).model;
  const whistle = state({ ...configured, resize: null, visual: undefined, field, ...model }, w);
  const world = {
    ...w,
    size: { width: 380, height: 22 },
    shared: { "nix-whistle.pr-view": prView, "whistle-ui.seen": null },
  };
  const { bar } = ui({ whistle, events: null, hints: null, config: null }, world).model;
  assert(bar);
  const { label } = bar;
  expect(label.length).toBeLessThanOrEqual(36);
  return label;
}

test("the bar identifies a custom block from the same field snapshot as the driver", () => {
  const { layout } = split();
  const block = find(layout, "agents");
  block.id = "side-list";
  const { mod, props } = contentOf(block);
  const key = entryKey(fieldKey(mod, props));
  expect(barLabel(block.id, { layout, shared: { [key]: { v: 3, label: "Build jobs" } } })).toBe("Build jobs");
  expect(barLabel(block.id, { layout, shared: {} })).toBe("Agents");
});

test("the bar distinguishes panes, lists, utility frames and borrowed input", () => {
  expect(barLabel("main", {}, { mode: "type" })).toBe("Terminal");
  expect(barLabel("main")).toBe("i type · h j k l move · f fullscreen");
  expect(barLabel("agents")).toBe("j/k agents · n new");
  expect(barLabel("agents", { selectedAgentRow: "group" })).toBe("j/k agents · Enter open · n new");
  expect(barLabel("agents", { selectedAgentRow: "row", selectedAgent: "t1" })).toBe("j/k agents · Enter open · n new");
  expect(barLabel("tabs")).toBe("h/l tabs · n new · v select");
  expect(barLabel("spaces")).toBe("j/k sessions · n new · e edit");
  expect(barLabel("spaces", { project: "/project" })).toContain("v G x review 2 sessions");
  expect(barLabel("spaces", { project: "/project", foldedProjects: ["/project"] })).toBe("Tab expand · n new session");
  expect(barLabel("utilities")).toBe("h/l tools · Enter toggle");
  expect(barLabel("panel")).toBe("Enter open · f fullscreen · r resize");
  const desktop = { ...desktopDefaults, cancel: "F5", entry: "Ctrl+G" };
  expect(barLabel("prs", { desktop }, { utilityInput: "prs" })).toContain("F5 or Ctrl+G to navigate");
});

const prLabel = (page: string, view: Partial<PrView> = {}, context: BarOverrides = {}) =>
  barLabel("prs", context, {}, { page, lines: 0, ...view });

test("PR hints follow the current page, file browser and selected diff row", () => {
  expect(prLabel("list")).toBe("j/k PRs · Enter open · v select");
  expect(prLabel("confirm", { action: "return", row: "missing" })).not.toContain("Enter");
  expect(prLabel("detail", { action: "return" })).toContain("Enter back");
  expect(prLabel("detail", { action: "loading" })).not.toContain("files");
  expect(prLabel("list", { action: "retry" })).toContain("Enter retry");
  expect(prLabel("detail")).toBe("f files · r review · i comment");
  expect(prLabel("detail", { action: "merge" })).toContain("m merge");
  expect(prLabel("files", { row: "file" })).toBe("j/k files · Enter diff · f browse");
  expect(prLabel("files", { row: "tabs" })).toContain("h/l tabs · Enter switch");
  expect(prLabel("files", { row: "back" })).toContain("Enter Conversation");
  expect(prLabel("files", { row: "heading" })).not.toContain("Enter diff");
  expect(prLabel("browse")).toBe("j/k files · i filter · Enter open");
  expect(prLabel("browse", { action: "batches" })).toContain("h/l batch");
  expect(prLabel("diff")).toBe("[ ] files · v select · f browse");
  expect(prLabel("diff", { hunks: true })).toContain("{ } hunks");
  expect(prLabel("diff", { row: "thread" })).toContain("Enter thread");
  expect(prLabel("diff", { row: "back" })).toContain("Enter back");
  expect(prLabel("diff", { row: "heading" })).not.toContain("select");
  expect(prLabel("stack", { action: "extend" })).toContain("G j Enter add to stack");
  expect(
    prLabel(
      "stack",
      { action: "extend" },
      {
        configFiles: {
          defaults: mappings,
          bindings: '{"movement":{"down":["z"],"pick":["w"]},"normal":{"last":["L"]}}',
        },
      },
    ),
  ).toContain("L z w add to stack");
  expect(
    prLabel(
      "stack",
      { action: "extend" },
      {
        configFiles: { defaults: mappings, user: '{"map":{"G":null}}' },
      },
    ),
  ).not.toContain("add to stack");
  expect(prLabel("confirm-action")).toContain("Esc cancel");
  expect(prLabel("confirm-action", { row: "commit" })).toContain("i edit");
});

test("Resize, Visual Line and PR hints honor remaps, fallback aliases and unbinds", () => {
  const bindings = JSON.stringify({
    movement: { type: ["w"] },
    actions: { create: ["q"] },
    resize: { left: [",", "h"], right: [".", "l"] },
    review: { "next-file": [".", "]"], comment: ["y"] },
  });
  const configFiles = { defaults: mappings, bindings, user: '{"map":{".":null,"f":null,"v":null}}' };
  const keys = { configFiles };
  expect(barLabel("main", keys)).toContain("w type");
  const blocked = { defaults: mappings, bindings: "{", nativeStrokes: ["i"] };
  expect(barLabel("main", { configFiles: blocked })).not.toContain("i type");
  const flash = { text: "Key unavailable", until: 10, sequence: "null" };
  expect(barLabel("main", { last: 0, flash })).toBe(flash.text);
  expect(barLabel("tabs", keys)).toBe("h/l tabs · q new · V select");
  expect(barLabel("main", keys, { resize: { kind: "pane", id: "p", px: 200 } })).toBe(",/j/k/. dividers · w type");
  expect(barLabel("spaces", keys, { resize: { kind: "sidebar", id: "sidebar", px: 250 } })).toBe(
    ",/. sidebar · w type",
  );
  const visual: Model["visual"] = { kind: "tab", rows: ["a", "b"], anchor: 0, cursor: 1 };
  expect(barLabel("tabs", keys, { visual })).toBe("2 tabs · h/l extend · x close");
  expect(prLabel("diff", {}, keys)).toBe("[ ] files · V select · r review");
  expect(prLabel("diff", { lines: 2 }, keys)).toBe("2 lines · j/k extend · y comment");
  expect(prLabel("list", { pulls: 2 })).toContain("m merge");
  expect(prLabel("list", { pulls: 0 })).toContain("Space restore");
});
