import type Picker from "../../../defaults/mods/picker/main.ts";
import type { Windowless } from "../fixtures/mount";
import { mountInstalled } from "../fixtures/mount";
import type { Element } from "../fixtures/elements";
import { element } from "../fixtures/elements";
import { expect, test } from "bun:test";

type KeyHandler = (event: object, host: typeof cx) => void;

class Input {
  handlers: Record<string, KeyHandler> = {};
  on(name: string, handler: KeyHandler) {
    this.handlers[name] = handler;
  }
  value() {
    return "";
  }
  focus() {}
}

type PickerView = Omit<Picker, "render" | "input" | "keys"> & {
  render(): Element;
  input: Input;
  keys: Windowless<Picker["keys"], typeof cx>;
};

interface Space {
  id: string;
  name: string;
  active?: boolean;
  status?: string;
  tabs: Array<{ id: string; name: string; active?: boolean }>;
}

const commands: Array<Array<unknown>> = [];
let testSpaces: Array<Space> = [];
let closed = 0;
let managed = false;
let aliases: Record<string, Array<string>> | undefined;
const values = {
  View: class {},
  div: element,
  svg: element,
  v_flex: element,
  h_flex: element,
  Input: { new: element },
  InputState: { new: () => new Input() },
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
  layout: () => null,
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
  const view = mountInstalled<PickerView, typeof cx>("mods/picker/main.js", values, {
    methods: ["render", "init"],
  });
  view.init({}, cx);
  view.machines = Array.from({ length: machines }, (_, i) => `machine-${i}`);
  return view;
}
function measure(view: ReturnType<typeof picker>, height: number) {
  const list = view.render().get("pk-list");
  expect(list).toBeDefined();
  list.handler("on_size_change")({ width: 500, height: height * 1.2 }, cx);
}

test("picker reveals keyboard selection in its measured, constrained list", () => {
  for (const [machines, height] of [
    [12, 144],
    [0, 48],
  ]) {
    const view = picker(machines);
    measure(view, height);
    let tree = view.render();
    tree.get("picker").handler("on_key_down")({ key: "up" }, cx);
    tree = view.render();
    const id = machines ? `pk-space-machine-${machines - 1}` : "pk-space-here";
    const selected = tree.get(id);
    expect(selected.calls.top[0]).toBe(height - 32);
    expect(selected.calls.bottom[0]).toBe(0);
    const list = tree.get("pk-list");
    expect(list.calls.h[0]).toBeLessThanOrEqual(320);
    list.handler("on_scroll_wheel")({ delta: { y: -1000 } }, cx);
    expect(view.render().findById(id)).toBeDefined();
    tree.get("picker").handler("on_key_down")({ key: "down" }, cx);
    const first = view.render().get("pk-new");
    expect(first.calls.top[0]).toBeGreaterThanOrEqual(0);
    expect(first.calls.bottom[0]).toBeGreaterThanOrEqual(0);
  }
});

test("picker: Type keeps text and native submit; only physical arrows wrap in Normal", () => {
  const view = picker(1, true);
  commands.length = 0;
  const key = (key: string, extra = {}) => view.render().get("picker").handler("on_key_down")({ key, ...extra }, cx);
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

const space = (id: string, status = "working") => ({ id, status, name: id, tabs: [{ id, name: id }] });

test("picker ignores a delayed click on an exited tab", () => {
  const view = picker(0, true);
  commands.length = 0;
  testSpaces = [space("one"), space("two")];
  const click = view.render().get("pk-one").handler("on_click");
  testSpaces = [space("two")];
  click({}, cx);
  expect(commands).toEqual([]);
});

test("picker: status changes cannot redirect activation or close to the replacement at the old index", () => {
  for (const action of ["submit", "enter", "close"]) {
    const view = picker(0, true);
    commands.length = 0;
    testSpaces = [space("one"), space("two")];
    if (action !== "submit") {
      view.keys.move("filter", cx);
    }
    view.render();
    testSpaces = [space("one"), space("two", "blocked")];
    const key = view.render().get("picker").handler("on_key_down");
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
  before.get("picker").handler("on_key_down")({ key: "d", modifiers: { control: true } }, cx);
  view.input.handlers.submit({}, cx);
  view.render();
  view.input.handlers.submit({}, cx);
  expect(commands).toEqual([]);
  expect(closed).toBe(0);
  view.render().get("picker").handler("on_key_down")({ key: "down" }, cx);
  view.input.handlers.submit({}, cx);
  expect(commands).toEqual([["tab.new"]]);
});

test("picker: Ctrl+D is local to tab results and never closes a creation row", () => {
  const view = picker(0);
  testSpaces = [{ id: "s", name: "s", status: "working", tabs: [{ id: "t", name: "t" }] }];
  commands.length = 0;
  const close = () =>
    view.render().get("picker").handler("on_key_down")({ key: "d", modifiers: { control: true } }, cx);
  view.render().get("picker").handler("on_key_down")({ key: "down" }, cx);
  close();
  expect(closed).toBe(0);
  view.render().get("picker").handler("on_key_down")({ key: "up" }, cx);
  for (const extra of [
    { is_held: true },
    { modifiers: { control: true, shift: true } },
    { modifiers: { control: true, alt: true } },
  ]) {
    view.render().get("picker").handler("on_key_down")({ key: "d", modifiers: { control: true }, ...extra }, cx);
  }
  expect(commands).toEqual([]);
  expect(closed).toBe(0);
  close();
  expect(closed).toBe(1);
  expect(commands).toEqual([["tab.close", { id: "t" }]]);
});

test("picker space choices explicitly target this computer or the selected machine", () => {
  commands.length = 0;
  for (const id of ["here", "cloud"]) {
    const view = picker();
    view.machines = ["cloud"];
    view
      .render()
      .get("pk-space-" + id)
      .handler("on_click")({}, cx);
  }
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
  tree.get("picker").handler("on_key_down")({ key: "down" }, cx);
  tree = view.render();
  expect(tree.get("pk-earlier").calls.bg).toEqual(["selected"]);
  expect(tree.findById("pk-quiet-tab")).toBeUndefined();
  view.input.handlers.submit({}, cx);
  tree = view.render();
  expect(view.showEarlier).toBe(true);
  expect(closed).toBe(0);
  expect(commands).toEqual([]);
  expect(tree.get("pk-earlier").calls.bg).toEqual(["selected"]);
  tree.get("picker").handler("on_key_down")({ key: "down" }, cx);
  tree = view.render();
  expect(tree.get("pk-quiet-tab").calls.bg).toEqual(["selected"]);
  tree.get("picker").handler("on_key_down")({ key: "up" }, cx);
  view.render();
  view.input.handlers.submit({}, cx);
  tree = view.render();
  expect(view.showEarlier).toBe(false);
  expect(tree.get("pk-earlier").calls.bg).toEqual(["selected"]);
  expect(tree.findById("pk-quiet-tab")).toBeUndefined();
  tree.get("picker").handler("on_key_down")({ key: "down" }, cx);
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
  view.render().get("pk-earlier").handler("on_click")({}, cx);
  let tree = view.render();
  expect(view.showEarlier).toBe(true);
  expect(tree.get("pk-earlier").calls.bg).toEqual(["selected"]);
  expect(closed).toBe(0);
  tree.get("picker").handler("on_key_down")({ key: "down" }, cx);
  tree = view.render();
  expect(tree.get("pk-quiet-tab").calls.bg).toEqual(["selected"]);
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
    view.render().get("picker").handler("on_key_down")({ key }, cx);
  }
  expect(commands).toEqual([]);
  expect(closed).toBe(0);
  expect(view.render().findById("pk-empty")).toBeDefined();
  view.input.value = () => "";
  view.input.handlers.change({}, cx);
  expect(view.render().findById("pk-new")).toBeDefined();
  expect(view.render().findById("pk-space-machine-0")).toBeDefined();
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
    expect(tree.get(`pk-${id}`).calls.bg).toEqual(["selected"]);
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
  expect(tree.get("pk-quiet-tab").calls.bg).toEqual(["selected"]);
  expect(tree.get("pk-earlier").labels).toContain("earlier: 1 quiet session ▴");
  tree.get("picker").handler("on_key_down")({ key: "up" }, cx);
  view.render();
  view.input.handlers.submit({}, cx);
  tree = view.render();
  expect(tree.get("pk-earlier").labels).toContain("earlier: 1 quiet session ▾");
  expect(tree.get("pk-earlier").calls.bg).toEqual(["selected"]);
  expect(tree.findById("pk-quiet-tab")).toBeUndefined();
  expect(tree.findById("pk-new")).toBeUndefined();
  view.input.handlers.submit({}, cx);
  tree = view.render();
  expect(tree.get("pk-earlier").labels).toContain("earlier: 1 quiet session ▴");
  expect(tree.findById("pk-quiet-tab")).toBeDefined();
  expect(tree.get("pk-earlier").calls.bg).toEqual(["selected"]);
  expect(closed).toBe(0);
  expect(commands).toEqual([]);
  tree.get("picker").handler("on_key_down")({ key: "down" }, cx);
  view.render();
  view.input.handlers.submit({}, cx);
  expect(commands).toEqual([["tab.select", { id: "quiet-tab" }]]);
  expect(closed).toBe(1);
});

test("editing a query reveals quiet matches again; clearing restores the original fold", () => {
  for (const expanded of [false, true]) {
    const view = picker(0);
    testSpaces = [{ id: "quiet", name: "quiet", tabs: [{ id: "quiet-tab", name: "quiet tab" }] }];
    const toggle = () => view.render().get("pk-earlier").handler("on_click")({}, cx);
    const filter = (query: string) => {
      view.input.value = () => query;
      view.input.handlers.change({}, cx);
      return view.render().findById("pk-quiet-tab");
    };
    if (expanded) {
      toggle();
    }
    expect(filter("qu")).toBeDefined();
    toggle();
    expect(view.render().findById("pk-quiet-tab")).toBeUndefined();
    expect(filter("qui")?.calls.bg).toEqual(["selected"]);
    expect(Boolean(filter(""))).toBe(expanded);
  }
});

test("picker preserves small pixel touchpad deltas", () => {
  const view = picker();
  const list = view.render().get("pk-list");
  for (const delta of [-1, -3.9, -4]) {
    view.scroll = 0;
    list.handler("on_scroll_wheel")({ delta: { y: delta } }, cx);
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
  for (const [name, avatar] of [
    ["⚙️ ops", "⚙️"],
    ["✌🏻 peace", "✌🏻"],
    ["plain", "P"],
  ]) {
    const head = tree.find((node) => node.labels.includes(name));
    expect(head?.nodes[0].labels).toEqual([avatar]);
    expect(head?.nodes[0].calls.bg).toBeUndefined();
  }
});

test("the configured close-tab chord works during filtering and ignores repeats", () => {
  const view = picker(0, true, { "close-tab": ["ctrl-y"] });
  commands.length = 0;
  testSpaces = [{ id: "s", name: "s", status: "working", tabs: [{ id: "t", name: "t" }] }];
  const key = view.render().get("picker").handler("on_key_down");
  key({ key: "d", modifiers: { control: true } }, cx);
  key({ key: "y", modifiers: {} }, cx);
  key({ key: "y", modifiers: { control: true }, is_held: true }, cx);
  expect(commands).toEqual([]);
  key({ key: "y", modifiers: { control: true } }, cx);
  expect(commands).toEqual([["tab.close", { id: "t" }]]);
});
