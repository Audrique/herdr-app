import { listMachines } from "../defaults/shared/core-results.ts";
import { withOptions } from "./view-fixture";
import { keyName, keyLabel } from "../defaults/addons/nix-whistle/keynames.ts";
import { frontend } from "./frontend";
import { expect, test } from "bun:test";

// Exercise the shipped view and its event handlers without a window or a core.
// Size callbacks use physical pixels, while element dimensions use zoomed units.
class Element {
  nodes: Array<Element> = [];
  calls: Record<string, Array<any>> = {};
  constructor() {
    const proxy: Element = new Proxy(this, {
      get: (target, key: string) =>
        key in target
          ? (target as any)[key]
          : (...args: Array<any>) => {
              if (key === "child") {
                target.nodes.push(args[0]);
              } else if (key === "children") {
                target.nodes.push(...args[0]);
              } else if (key === "when") {
                if (args[0]) {
                  args[1](proxy);
                }
              } else if (key === "on_key_down") {
                target.calls[key] = [(event: object, cx: unknown) => args[0]({ modifiers: {}, ...event }, cx)];
              } else {
                target.calls[key] = args;
              }
              return proxy;
            },
    });
    return proxy;
  }
}
const source = frontend("mods/picker/main.ts");
const element = () => new Element();
const commands: Array<Array<unknown>> = [];
let testSpaces: Array<any> = [];
let closed = 0;
let managed = false;
let aliases: Record<string, Array<string>> | undefined;
const values = {
  keyName,
  keyLabel,
  View: class {},
  div: element,
  svg: element,
  v_flex: element,
  h_flex: element,
  Input: { new: element },
  InputState: {
    new: () => ({
      handlers: {} as Record<string, any>,
      on(name: string, handler: any) {
        this.handlers[name] = handler;
      },
      focus() {},
    }),
  },
  agents: () => [],
  spaces: () => testSpaces,
  terminals: () => [],
  theme: () => ({ hover: "hover", selected: "selected" }),
  settings: () => ({ zoom: 1.2 }),
  props: () => ({ overlay: "picker" }),
  shared: (key: string) =>
    key === "layout"
      ? "main"
      : key === "whistle"
        ? { sticky: managed, enabled: true, desktop: { dialog: aliases } }
        : {},
  dialogMode: () => ({}),
  renderBar: element,
  setShared() {},
  closeOverlay() {
    closed++;
  },
  openOverlay() {},
  run(...args: Array<unknown>) {
    commands.push(args);
  },
  hc() {},
};
// Use the shipped navigation logic, including selection at list boundaries.
const dialog = ["shared/selection.ts", "shared/dialog-keys.ts"]
  .map(frontend)
  .join("\n")
  .replaceAll(/^import [^;]+;/gm, "")
  .replaceAll(/^export /gm, "");
const bindings = { ...withOptions(values), listMachines };
const Picker = new Function(
  ...Object.keys(bindings),
  dialog +
    "\n" +
    source.replaceAll(/^import [^;]+;/gm, "").replace("export default class Picker", "return class Picker"),
)(...Object.values(bindings));
const cx = {
  notify() {},
  stop_propagation() {},
  timer: { after() {} },
  focus_handle: () => ({ focus() {} }),
  spawn() {},
};
function picker(machines = 12, whistle = false, overrides?: Record<string, Array<string>>) {
  aliases = overrides;
  managed = whistle;
  testSpaces = [];
  closed = 0;
  const view = new Picker();
  view.init({}, cx);
  view.machines = Array.from({ length: machines }, (_, i) => `machine-${i}`);
  return view;
}
function find(root: Element, id: string): Element {
  if (root?.calls?.id?.[0] === id) {
    return root;
  }
  for (const child of root?.nodes ?? []) {
    const found = find(child, id);
    if (found) {
      return found;
    }
  }
  return undefined as any;
}
function measure(view: any, height: number) {
  const list = find(view.render(), "pk-list");
  expect(list).toBeDefined();
  list.calls.on_size_change[0]({ width: 500, height: height * 1.2 }, cx);
}

test("picker reveals keyboard selection in its measured, constrained list", () => {
  for (const [machines, height] of [
    [12, 144],
    [0, 48],
  ]) {
    const view = picker(machines);
    measure(view, height);
    let tree = view.render();
    find(tree, "picker").calls.on_key_down[0]({ key: "up" }, cx);
    tree = view.render();
    const selected = find(tree, machines ? `pk-space-machine-${machines - 1}` : "pk-space-here");
    expect(selected.calls.top[0]).toBe(height - 32);
    expect(selected.calls.bottom[0]).toBe(0);
    const list = find(tree, "pk-list");
    expect(list.calls.h[0]).toBeLessThanOrEqual(320);
    list.calls.on_scroll_wheel[0]({ delta: { y: -1000 } }, cx);
    expect(find(view.render(), selected.calls.id[0])).toBeDefined();
    find(tree, "picker").calls.on_key_down[0]({ key: "down" }, cx);
    const first = find(view.render(), "pk-new");
    expect(first.calls.top[0]).toBeGreaterThanOrEqual(0);
    expect(first.calls.bottom[0]).toBeGreaterThanOrEqual(0);
  }
});

test("picker: Type keeps text and native submit; only physical arrows wrap in Normal", () => {
  const view = picker(1, true);
  commands.length = 0;
  const key = (key: string, extra = {}) => find(view.render(), "picker").calls.on_key_down[0]({ key, ...extra }, cx);
  for (const k of ["j", "g", "g", "$", "enter"]) {
    key(k);
  }
  expect(view.at).toBe(0);
  expect(commands).toEqual([]);
  key("up");
  expect(view.at).toBe(2);
  expect(view.keys.typing).toBe(true);
  view.keys.move("filter", cx);
  key("j");
  expect(view.at).toBe(2);
  key("down");
  key("k");
  expect(view.at).toBe(0);
  key("g", { modifiers: { shift: true } });
  key("enter", { is_held: true });
  expect(commands).toEqual([]);
  key("enter");
  expect(commands).toEqual([["space.new", { machine: "machine-0" }]]);
});

test("picker: status changes cannot redirect activation or close to the replacement at the old index", () => {
  for (const action of ["submit", "enter", "close"]) {
    const view = picker(0, true);
    commands.length = 0;
    const space = (id: string, status = "working") => ({ id, status, name: id, tabs: [{ id, name: id }] });
    testSpaces = [space("one"), space("two")];
    if (action !== "submit") {
      view.keys.move("filter", cx);
    }
    view.render();
    testSpaces = [space("one"), space("two", "blocked")];
    const key = find(view.render(), "picker").calls.on_key_down[0];
    expect(view.at).toBe(1);
    if (action === "submit") {
      view.input.handlers.submit({}, cx);
    } else if (action === "enter") {
      key({ key: "enter" }, cx);
    } else {
      key({ key: "d", modifiers: { control: true } }, cx);
    }
    expect(commands).toEqual([[action === "close" ? "tab.close" : "tab.select", { id: "one" }]]);
  }
});

test("picker: losing a result cannot select or create something else until the cursor moves", () => {
  const view = picker(0, true);
  commands.length = 0;
  testSpaces = [{ id: "s", name: "s", status: "working", tabs: [{ id: "t", name: "t" }] }];
  const before = view.render();
  testSpaces = [];
  find(before, "picker").calls.on_key_down[0]({ key: "d", modifiers: { control: true } }, cx);
  view.input.handlers.submit({}, cx);
  view.render();
  view.input.handlers.submit({}, cx);
  expect(commands).toEqual([]);
  expect(closed).toBe(0);
  find(view.render(), "picker").calls.on_key_down[0]({ key: "down" }, cx);
  view.input.handlers.submit({}, cx);
  expect(commands).toEqual([["tab.new"]]);
});

test("picker: Ctrl+D is local to tab results and never closes a creation row", () => {
  const view = picker(0);
  testSpaces = [{ id: "s", name: "s", status: "working", tabs: [{ id: "t", name: "t" }] }];
  commands.length = 0;
  const close = () =>
    find(view.render(), "picker").calls.on_key_down[0]({ key: "d", modifiers: { control: true } }, cx);
  find(view.render(), "picker").calls.on_key_down[0]({ key: "down" }, cx);
  close();
  expect(closed).toBe(0);
  find(view.render(), "picker").calls.on_key_down[0]({ key: "up" }, cx);
  for (const extra of [
    { is_held: true },
    { modifiers: { control: true, shift: true } },
    { modifiers: { control: true, alt: true } },
  ]) {
    find(view.render(), "picker").calls.on_key_down[0]({ key: "d", modifiers: { control: true }, ...extra }, cx);
  }
  expect(commands).toEqual([]);
  expect(closed).toBe(0);
  close();
  expect(closed).toBe(1);
  expect(commands).toEqual([["tab.close", { id: "t" }]]);
});

test("picker space choices explicitly target this computer or the selected machine", () => {
  const view = picker();
  commands.length = 0;
  view.go({ kind: "space", machine: null });
  view.go({ kind: "space", machine: "cloud" });
  expect(commands).toEqual([
    ["space.new", { machine: "" }],
    ["space.new", { machine: "cloud" }],
  ]);
});

test("picker arrows reach earlier and Enter unfolds without closing or losing selection", () => {
  const view = picker(0);
  testSpaces = [
    {
      id: "busy",
      name: "busy",
      status: "working",
      tabs: [{ id: "busy-tab", name: "busy tab", active: true }],
      active: true,
    },
    { id: "quiet", name: "quiet", tabs: [{ id: "quiet-tab", name: "quiet tab" }] },
  ];
  commands.length = 0;
  let tree = view.render();
  expect(view.at).toBe(0);
  find(tree, "picker").calls.on_key_down[0]({ key: "down" }, cx);
  tree = view.render();
  expect(find(tree, "pk-earlier").calls.bg).toEqual(["selected"]);
  expect(find(tree, "pk-quiet-tab")).toBeUndefined();
  view.input.handlers.submit({}, cx);
  tree = view.render();
  expect(view.showEarlier).toBe(true);
  expect(closed).toBe(0);
  expect(commands).toEqual([]);
  expect(find(tree, "pk-earlier").calls.bg).toEqual(["selected"]);
  find(tree, "picker").calls.on_key_down[0]({ key: "down" }, cx);
  tree = view.render();
  expect(find(tree, "pk-quiet-tab").calls.bg).toEqual(["selected"]);
  find(tree, "picker").calls.on_key_down[0]({ key: "up" }, cx);
  view.render();
  view.input.handlers.submit({}, cx);
  tree = view.render();
  expect(view.showEarlier).toBe(false);
  expect(find(tree, "pk-earlier").calls.bg).toEqual(["selected"]);
  expect(find(tree, "pk-quiet-tab")).toBeUndefined();
  find(tree, "picker").calls.on_key_down[0]({ key: "down" }, cx);
  view.render();
  view.input.handlers.submit({}, cx);
  expect(commands).toEqual([["tab.new"]]);
  expect(closed).toBe(1);
});

test("picker clicking earlier keeps selection on the toggle when rows shift", () => {
  const view = picker(0);
  testSpaces = [{ id: "quiet", name: "quiet", tabs: [{ id: "quiet-tab", name: "quiet tab" }] }];
  view.render();
  view.at = 2;
  find(view.render(), "pk-earlier").calls.on_click[0]({}, cx);
  let tree = view.render();
  expect(view.showEarlier).toBe(true);
  expect(find(tree, "pk-earlier").calls.bg).toEqual(["selected"]);
  expect(closed).toBe(0);
  find(tree, "picker").calls.on_key_down[0]({ key: "down" }, cx);
  tree = view.render();
  expect(find(tree, "pk-quiet-tab").calls.bg).toEqual(["selected"]);
});

test("an unmatched search never launches a tab or session; clearing restores creation actions", () => {
  const view = picker(1);
  testSpaces = [{ id: "quiet", name: "quiet", tabs: [{ id: "quiet-tab", name: "quiet tab" }] }];
  commands.length = 0;
  view.input.value = () => "no-such-tab";
  view.input.handlers.change({}, cx);
  view.input.handlers.submit({}, cx);
  view.keys.typing = false;
  for (const key of ["down", "up", "enter"]) {
    find(view.render(), "picker").calls.on_key_down[0]({ key }, cx);
  }
  expect(commands).toEqual([]);
  expect(closed).toBe(0);
  expect(find(view.render(), "pk-empty")).toBeDefined();
  view.input.value = () => "";
  view.input.handlers.change({}, cx);
  expect(find(view.render(), "pk-new")).toBeDefined();
  expect(find(view.render(), "pk-space-machine-0")).toBeDefined();
});

test("picker search selects the first matching tab before earlier", () => {
  for (const busyMatches of [false, true]) {
    const view = picker(0);
    testSpaces = [
      {
        id: "busy",
        name: "busy",
        status: "working",
        tabs: [{ id: "busy-tab", name: busyMatches ? "match busy" : "busy tab" }],
      },
      { id: "quiet", name: "quiet", tabs: [{ id: "quiet-tab", name: "match quiet" }] },
    ];
    commands.length = 0;
    view.render();
    view.input.value = () => "match";
    view.input.handlers.change({}, cx);
    const tree = view.render();
    const id = busyMatches ? "busy-tab" : "quiet-tab";
    expect(find(tree, `pk-${id}`).calls.bg).toEqual(["selected"]);
    view.input.handlers.submit({}, cx);
    expect(commands).toEqual([["tab.select", { id }]]);
    expect(closed).toBe(1);
  }
});

test("filtered Earlier shows its actual fold and toggles matching rows without leaving the picker", () => {
  const view = picker(0);
  testSpaces = [{ id: "quiet", name: "quiet", tabs: [{ id: "quiet-tab", name: "quiet tab" }] }];
  commands.length = 0;
  view.input.value = () => "quiet tab";
  view.input.handlers.change({}, cx);
  let tree = view.render();
  expect(find(tree, "pk-quiet-tab").calls.bg).toEqual(["selected"]);
  expect(find(tree, "pk-earlier").nodes).toContain("earlier: 1 quiet session ▴");
  find(tree, "picker").calls.on_key_down[0]({ key: "up" }, cx);
  view.render();
  view.input.handlers.submit({}, cx);
  tree = view.render();
  expect(find(tree, "pk-earlier").nodes).toContain("earlier: 1 quiet session ▾");
  expect(find(tree, "pk-earlier").calls.bg).toEqual(["selected"]);
  expect(find(tree, "pk-quiet-tab")).toBeUndefined();
  expect(find(tree, "pk-new")).toBeUndefined();
  view.input.handlers.submit({}, cx);
  tree = view.render();
  expect(find(tree, "pk-earlier").nodes).toContain("earlier: 1 quiet session ▴");
  expect(find(tree, "pk-quiet-tab")).toBeDefined();
  expect(find(tree, "pk-earlier").calls.bg).toEqual(["selected"]);
  expect(closed).toBe(0);
  expect(commands).toEqual([]);
  find(tree, "picker").calls.on_key_down[0]({ key: "down" }, cx);
  view.render();
  view.input.handlers.submit({}, cx);
  expect(commands).toEqual([["tab.select", { id: "quiet-tab" }]]);
  expect(closed).toBe(1);
});

test("editing a query reveals quiet matches again; clearing restores the original fold", () => {
  for (const expanded of [false, true]) {
    const view = picker(0);
    testSpaces = [{ id: "quiet", name: "quiet", tabs: [{ id: "quiet-tab", name: "quiet tab" }] }];
    const toggle = () => find(view.render(), "pk-earlier").calls.on_click[0]({}, cx);
    const filter = (query: string) => {
      view.input.value = () => query;
      view.input.handlers.change({}, cx);
      return find(view.render(), "pk-quiet-tab");
    };
    if (expanded) {
      toggle();
    }
    expect(filter("qu")).toBeDefined();
    toggle();
    expect(find(view.render(), "pk-quiet-tab")).toBeUndefined();
    expect(filter("qui").calls.bg).toEqual(["selected"]);
    expect(Boolean(filter(""))).toBe(expanded);
  }
});

test("picker preserves small pixel touchpad deltas", () => {
  const view = picker();
  const list = find(view.render(), "pk-list");
  for (const delta of [-1, -3.9, -4]) {
    view.scroll = 0;
    list.calls.on_scroll_wheel[0]({ delta: { y: delta } }, cx);
    expect(view.scroll).toBe(-delta);
  }
});

test("picker heads use the complete emoji without a color marker and keep the space label", () => {
  const view = picker(0);
  testSpaces = [
    { id: "gear", name: "⚙️ ops", status: "working", tabs: [{ id: "gear-tab", name: "notes" }] },
    { id: "peace", name: "✌🏻 peace", status: "working", tabs: [{ id: "peace-tab", name: "notes" }] },
    { id: "plain", name: "plain", status: "working", tabs: [{ id: "plain-tab", name: "build" }] },
  ];
  const tree = view.render();
  const head = (text: string, root: Element = tree): Element | undefined => {
    if (root?.nodes?.includes(text as any)) {
      return root;
    }
    for (const child of root?.nodes ?? []) {
      const found = head(text, child);
      if (found) {
        return found;
      }
    }
  };
  const gear = head("⚙️ ops")!;
  expect(gear).toBeDefined();
  expect(gear.nodes[0].nodes).toEqual(["⚙️"]);
  expect(gear.nodes[0].calls.bg).toBeUndefined();
  const peace = head("✌🏻 peace")!;
  expect(peace.nodes[0].nodes).toEqual(["✌🏻"]);
  expect(peace.nodes[0].calls.bg).toBeUndefined();
  const plain = head("plain")!;
  expect(plain.nodes[0].nodes).toEqual(["P"]);
  expect(plain.nodes[0].calls.bg).toBeUndefined();
});

test("the configured close-tab chord works during filtering and ignores repeats", () => {
  const view = picker(0, true, { "close-tab": ["ctrl-y"] });
  commands.length = 0;
  testSpaces = [{ id: "s", name: "s", status: "working", tabs: [{ id: "t", name: "t" }] }];
  const key = find(view.render(), "picker").calls.on_key_down[0];
  key({ key: "d", modifiers: { control: true } }, cx);
  key({ key: "y", modifiers: {} }, cx);
  key({ key: "y", modifiers: { control: true }, is_held: true }, cx);
  expect(commands).toEqual([]);
  key({ key: "y", modifiers: { control: true } }, cx);
  expect(commands).toEqual([["tab.close", { id: "t" }]]);
});
