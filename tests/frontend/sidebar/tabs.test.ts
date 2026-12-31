import type Tabs from "../../../defaults/mods/sheet-tabs/main.ts";
import type NewMenu from "../../../defaults/mods/new-menu/main.ts";
import { tabLabel as label } from "../../../defaults/shared/desktop/agent-labels.ts";
import { element } from "../fixtures/elements";
import type { Element } from "../fixtures/elements";
import type { Windowless } from "../fixtures/mount";
import { mountInstalled } from "../fixtures/mount";
import { afterAll, beforeEach, expect, setSystemTime, test } from "bun:test";

type TabsView<Host> = Omit<Tabs, "render" | "utilities"> & {
  utilities: Windowless<Tabs["utilities"], Host>;
  render(...args: Parameters<Tabs["render"]>): Element;
};
type MenuView = Omit<NewMenu, "render"> & { render(): Element };
const commands: Array<string> = [];
const store: Record<string, string> = {};
const values = {
  View: class {},
  div: element,
  svg: element,
  image: element,
  h_flex: element,
  ScrollHandle: { new: () => ({ scroll_to_item() {} }) },
  spaces: () => [
    {
      id: "s1",
      active: true,
      tabs: [
        { id: "t1", name: "a" },
        { id: "t2", name: "b", active: true },
        { id: "t3", name: "c" },
      ],
    },
  ],
  panes: () => [],
  run(command: string) {
    commands.push(command);
  },
  openOverlay() {},
  theme: () => ({}),
  window: () => null,
  shared: () => null,
  layout: () => null,
  settings: () => ({ zoom: 1 }),
  localStorage: {
    getItem: (key: string) => store[key] ?? null,
    setItem(key: string, value: string) {
      store[key] = value;
    },
  },
};
let now = 1_000_000;
function wheel() {
  const sheet = sheetTabs(["t1", "t2", "t3"], undefined, { spaces: values.spaces, run: values.run });
  const handler = sheet.render().handler("on_scroll_wheel");
  return (y: number, touch_phase = "moved", lines?: number, ms = 8) => {
    now += ms;
    setSystemTime(new Date(now));
    handler({ delta: { x: 0, y }, delta_lines: lines === undefined ? undefined : { x: 0, y: lines }, touch_phase });
  };
}
beforeEach(() => {
  commands.length = 0;
  delete store.panels;
});
// Bun runs every test file in one process: give the later ones the real clock.
afterAll(() => setSystemTime());

test("a short touchpad swipe switches one tab", () => {
  const send = wheel();
  for (let i = 0; i < 12; i++) {
    send(-6);
  }
  expect(commands).toEqual(["tab.next"]);
});

test("a nudge below the threshold switches nothing", () => {
  const send = wheel();
  for (let i = 0; i < 3; i++) {
    send(-5);
  }
  expect(commands).toEqual([]);
});

test("each notch of a smooth-scrolling mouse switches one tab", () => {
  const send = wheel();
  // macOS smooths one notch into about 28 events of 1 px.
  for (let i = 0; i < 28; i++) {
    send(-1, "moved", undefined, 10);
  }
  send(-1, "moved", undefined, 700);
  for (let i = 0; i < 27; i++) {
    send(-1, "moved", undefined, 10);
  }
  expect(commands).toEqual(["tab.next", "tab.next"]);
});

test("a long swipe keeps switching, a tab per 60 px", () => {
  const send = wheel();
  // 20 px for the first tab, then 60 px each: 400 px is seven tabs.
  for (let i = 0; i < 40; i++) {
    send(10, "moved", undefined, 40);
  }
  expect(commands).toEqual(Array(7).fill("tab.prev"));
});

test("a fast flick shows each tab it passes for at least 100 ms", () => {
  const send = wheel();
  // 1200 px within 240 ms: enough for twenty tabs, time for three.
  for (let i = 0; i < 30; i++) {
    send(-40);
  }
  expect(commands).toEqual(["tab.next", "tab.next", "tab.next"]);
});

test("a pause or a turn starts a new gesture", () => {
  const send = wheel();
  for (let i = 0; i < 12; i++) {
    send(-6);
  }
  send(-30, "moved", undefined, 400);
  for (let i = 0; i < 4; i++) {
    send(-5);
  }
  for (let i = 0; i < 12; i++) {
    send(6, "moved", undefined, 20);
  }
  expect(commands).toEqual(["tab.next", "tab.next", "tab.prev"]);
});

test("each wheel notch switches one tab", () => {
  const send = wheel();
  send(-20, "moved", -1);
  send(-20, "moved", -1);
  send(2, "moved", 0.1);
  expect(commands).toEqual(["tab.next", "tab.next", "tab.prev"]);
});

const claude = { program: { name: "Claude Code", key: "claude", agent: true }, title: "my-task" };

test("opening an agent from the + menu leaves the tab label free to follow the shell and the next agent", async () => {
  const launches: Array<{ name?: string; space: string; argv: Array<string> }> = [];
  const globals = {
    ...values,
    v_flex: element,
    keys: () => [],
    props: () => ({}),
    closeOverlay() {},
    run(command: string, args: (typeof launches)[number]) {
      expect(command).toBe("tab.new");
      launches.push(args);
    },
  };
  const cx = { focus_handle: () => ({ focus() {} }), stop_propagation() {}, spawn() {} };
  const menu = mountInstalled<MenuView, typeof cx>("mods/new-menu/main.js", globals, { methods: ["init", "render"] });
  menu.init({}, cx);
  menu.agents = [
    {
      ...claude.program,
      icon: null,
      tint: false,
      tile: null,
      color: null,
      shell: false,
      run: ["claude"],
      installed: true,
    },
  ];
  const root: Element = menu.render();
  root.get("claude").handler("on_click")();
  const press = root.handler("on_key_down");
  press({ key: "1", modifiers: {} }, cx);
  press({ key: "1", modifiers: {}, is_held: true }, cx);

  expect(launches).toHaveLength(2);
  for (const launch of launches) {
    expect(launch.space).toBe("s1");
    expect(launch.argv).toEqual(["claude"]);
    const tab = { name: launch.name || "2", named: Boolean(launch.name) };
    expect(label(tab, { program: claude.program })).toBe("Claude Code");
    expect(label(tab, { program: { name: "bash" } })).toBe("bash");
    expect(label(tab, { program: { key: "codex", name: "Codex", agent: true } })).toBe("Codex");
  }
});

test("a tab Herdr named after its agent follows the agent's session title", () => {
  expect(label({ name: "Claude Code", named: true }, claude)).toBe("my-task");
  expect(label({ name: "", named: false }, claude)).toBe("my-task");
  expect(label({ name: "", named: false }, { ...claude, title: "✦ [web] login" })).toBe("[web] login");
  expect(label({ name: "Claude Code", named: true }, { ...claude, title: "renamed-task" })).toBe("renamed-task");
});

test("an empty OSC title published as the terminal address keeps the program label", () => {
  for (const terminal of ["t2", "remote/t2"]) {
    const lead = { ...claude, terminal, title: terminal };
    expect(label({ name: "2", named: false }, lead)).toBe("Claude Code");
    expect(label({ name: "Claude Code", named: true }, lead)).toBe("Claude Code");
    expect(label({ name: "fix login", named: true }, lead)).toBe("fix login");
    expect(label({ name: "2", named: false }, { ...lead, title: "renamed-task" })).toBe("renamed-task");
  }
});

test("a name the person gave stays", () => {
  expect(label({ name: "fix login", named: true }, claude)).toBe("fix login");
});

test("a title that says nothing new keeps the tab's own name", () => {
  expect(label({ name: "Claude Code", named: true }, { ...claude, title: "Claude Code" })).toBe("Claude Code");
  expect(label({ name: "Claude Code", named: true }, { ...claude, title: "me@build-box" })).toBe("Claude Code");
  expect(label({ name: "", named: false }, { ...claude, title: "" })).toBe("Claude Code");
  expect(label({ name: "", named: false }, { ...claude, title: "~/src/api" })).toBe("Claude Code");
  expect(label({ name: "", named: false }, { ...claude, title: "✦ /tmp" })).toBe("Claude Code");
});

test("a shell's title never replaces its tab's name", () => {
  const shell = { program: { name: "zsh", key: "zsh" }, title: "vim notes.md" };
  expect(label({ name: "", named: false }, shell)).toBe("zsh");
  expect(label({ name: "notes", named: true }, shell)).toBe("notes");
  expect(label({ name: "", named: false }, undefined)).toBe("Terminal");
});

test("a delayed utility close cannot cross sessions, toggle a replacement or require an enabled icon", () => {
  const space = { id: "s", active: true };
  const body = { active: "prs", children: [{ id: "prs" }, { id: "tasks" }, { id: "browser", hidden: true }] };
  const sheet = sheetTabs([], undefined, {
    spaces: () => [space],
    run: values.run,
    shared: (key: string) => (key === "whistle" ? { mode: "whistle", field: "prs" } : null),
    findNode: (_root: object, id: string) => (id === "panel-body" ? body : id === "panel" ? { hidden: false } : null),
  });
  const { send } = sheet;
  sheet.render();
  send("close-utility:tasks:s");
  space.id = "another";
  send("close-utility:prs:s");
  space.id = "s";
  body.active = "tasks";
  send("close-utility:prs:s");
  expect(commands).toEqual([]);
  body.active = "browser"; // The stack shows the first visible child instead.
  send("close-utility:prs:s");
  expect(commands).toEqual(["layout.hide"]);
});

test("utility motion publishes before paint and activation rechecks the icon, session and visibility", () => {
  const space = { id: "s", active: true, tabs: [] };
  const body = {
    active: "prs",
    children: ["prs", "tasks", "browser"].map((id) => ({
      id,
      hidden: false,
      content: { mod: id === "browser" ? "nix-browser" : id, props: { selectionField: id } },
    })),
  };
  const data = new Map<string, unknown>([
    ["keynav", { active: "utilities" }],
    ["whistle", { sticky: true, mode: "whistle" }],
  ]);
  const changes: Array<string> = [];
  const sheet = sheetTabs([], undefined, {
    spaces: () => [space],
    props: () => ({ selectionField: "tabs" }),
    window: () => ({ platform: "linux" }),
    shared: (key: string) => data.get(key),
    setShared: (key: string, value: unknown) => data.set(key, value),
    rowHover: () => ({ retain() {} }),
    findNode: (_root: object, id: string) => (id === "panel-body" ? body : id === "panel" ? { hidden: true } : null),
    run(command: string, args?: { child: string }) {
      if (command === "layout.select" && args) {
        changes.push(args.child);
      } else {
        commands.push(command);
      }
    },
  });
  const { send } = sheet;
  sheet.render();
  send("keynav-last");
  expect(data.get("nix-whistle.selected-utility")).toBe("browser");
  const pick = "keynav-pick:browser:s";
  body.children[2].hidden = true;
  send(pick);
  send("utility-browser:s");
  sheet.render();
  send(pick);
  body.children[2].hidden = false;
  sheet.render();
  send(pick);
  send("keynav-last");
  space.id = "other";
  send(pick);
  sheet.render();
  send(pick);
  send("utility-browser:s");
  send("keynav-pick:browser");
  expect(changes).toEqual([]);
  send("keynav-pick:browser:other");
  send("utility-prs:other");
  send("utility-tasks");
  send("keynav-pick"); // Existing personal drivers still use the bare command.
  expect(changes).toEqual(["browser", "prs", "tasks", "tasks"]);
  const reveal = ["layout.show", "nix-whistle.field:panel"];
  expect(commands).toEqual([...reveal, "browser.open", ...reveal, ...reveal, ...reveal]);
  Object.assign(space, { machine: "remote" });
  sheet.render();
  send("utility-browser:other");
  expect(commands.filter((command) => command === "browser.open")).toHaveLength(1);
});

test("overflow keeps the outlined tab when a different tab exits, and falls back when it exits", () => {
  const ids = ["a", "b", "c", "d"];
  for (const [remaining, expected] of [
    [["b", "c", "d"], "c"],
    [["a", "b"], "b"],
  ] as const) {
    const sheet = sheetTabs(ids, ids);
    const press = (root: Element, key: string) => root.handler("on_key_down")({ key }, sheet.cx);
    const root = sheet.render();
    press(root, "down");
    press(root, "down");
    press(sheet.render([...remaining]), "enter");
    expect(sheet.picked).toEqual([expected]);
  }
});

test("overflow ignores a delayed click after a tab exits", () => {
  const sheet = sheetTabs(["a", "b"], ["a", "b"]);
  const click = sheet.render().get("hidden-tab-a").handler("on_click");
  sheet.render(["b"]);
  click({}, sheet.cx);
  expect(sheet.picked).toEqual([]);
  expect(sheet.closed).toEqual([]);
});

test("overflow releases the keyboard when its last candidate disappears", () => {
  const sheet = sheetTabs(["a", "active"], ["a"]);
  expect(sheet.render().findById("hidden-tab-a")).toBeDefined();
  expect(sheet.closed).toEqual([]);
  const empty = sheet.render(["active"]);
  expect(sheet.closed).toEqual(["overflow"]);
  expect(empty.calls.on_key_down).toBeUndefined();
  expect(sheet.picked).toEqual([]);
});

function sheetTabs(tabIds: Array<string>, hidden?: Array<string>, extra = {}) {
  let ids = tabIds;
  const viewport = { width: 0, x: 0 };
  const scrolledTo: Array<number> = [];
  const picked: Array<string> = [];
  const closed: Array<string> = [];
  const overlays: Array<Array<string>> = [];
  const scroll = {
    scroll_to_item: (index: number) => scrolledTo.push(index),
    offset: () => ({ x: viewport.x }),
    viewport_size: () => ({ width: viewport.width }),
  };
  const path = { move_to: () => path, line_to: () => path, close: () => path, build() {} };
  const globals = {
    ...values,
    v_flex: element,
    spaces: () => (ids.length ? [{ active: true, tabs: ids.map((id) => ({ id, named: true, name: id })) }] : []),
    props: () => ({ hidden, overlay: "overflow" }),
    checking: () => false,
    fieldOutline: () => (el: Element) => el,
    closeOverlay: (id: string) => closed.push(id),
    run: (_command: string, { id }: { id: string }) => picked.push(id),
    openOverlay: ({ props }: { props: { hidden: Array<string> } }) => overlays.push(props.hidden),
    ScrollHandle: { new: () => scroll },
    PathBuilder: { fill: () => path },
    Background: { linear_gradient() {} },
    globalThis: { window: { paint_path: element } },
    SIDEBAR: { id: "sidebar" },
    findNode: () => null,
    rememberWidth() {},
    sidebarMode: () => "rail",
    ...extra,
  };
  const pending = new Set<() => void>();
  const cx = {
    spawn() {},
    focus_handle: () => ({ focus() {} }),
    notify() {},
    stop_propagation() {},
    timer: {
      after(_ms: number, callback: (context: unknown) => void) {
        const fire = () => {
          pending.delete(fire);
          callback(cx);
        };
        pending.add(fire);
        return { cancel: () => pending.delete(fire) };
      },
    },
  };
  const view = mountInstalled<TabsView<typeof cx>, typeof cx>("mods/sheet-tabs/main.js", globals, {
    methods: ["render", "init"],
    override(id) {
      if (id === "./shared/desktop/sidebar.js") {
        return { findNode: globals.findNode, rememberWidth: globals.rememberWidth, SIDEBAR: globals.SIDEBAR };
      }
      if (id === "./shared/input/field-outline.js") {
        return { fieldOutline: globals.fieldOutline, rowHover: () => ({ retain() {} }) };
      }
    },
  });
  view.init(undefined, cx);
  return {
    send: (command: string) => view.utilities.navigate(command, cx),
    edges: () => view.row.viewport.edges,
    render: (tabs = ids): Element => {
      ids = tabs;
      return view.render(cx);
    },
    measureOnce: () => {
      // Timers scheduled during this paint run on the next one.
      const frame = Array.from(pending);
      for (const fire of frame) {
        fire();
      }
    },
    pending,
    cx,
    viewport,
    scroll,
    scrolledTo,
    picked,
    closed,
    overlays,
  };
}

test("a drag follows its target by ID after another tab exits", () => {
  const space = values.spaces()[0];
  const moves: Array<unknown> = [];
  const sheet = sheetTabs([], undefined, {
    spaces: () => [space],
    run: (command: string, args: unknown) => moves.push([command, args]),
  });
  const first = sheet.render();
  first.get("tab-t1").handler("on_mouse_down:left")({}, sheet.cx);
  space.tabs.splice(1, 1);
  first.get("tab-t3").handler("on_mouse_up:left")({}, sheet.cx);
  expect(moves).toEqual([["tab.move", { id: "t1", index: 2 }]]);
  first.get("tab-t1").handler("on_mouse_down:left")({}, sheet.cx);
  space.tabs.shift();
  first.get("tab-t3").handler("on_mouse_up:left")({}, sheet.cx);
  expect(moves).toHaveLength(1);
});

test("a close button cannot close a tab after it stops being active", () => {
  const tabs = values.spaces()[0].tabs;
  const sheet = sheetTabs([], undefined, { spaces: () => [{ id: "s", active: true, tabs }], run: values.run });
  const old = sheet.render().get("close-t2").handler("on_click");
  tabs[1].active = false;
  tabs[0].active = true;
  old({}, sheet.cx);
  expect(commands).toEqual([]);
  sheet.render().get("close-t1").handler("on_click")({}, sheet.cx);
  expect(commands).toEqual(["tab.close"]);
});

test("a delayed panel click cannot reverse a change already reflected in a new paint", () => {
  const body = { active: "prs", children: [{ id: "prs", content: { mod: "prs" } }] };
  const panel = { hidden: true };
  const sheet = sheetTabs([], undefined, {
    spaces: () => [{ id: "s", active: true, tabs: [] }],
    window: () => ({ platform: "linux" }),
    findNode: (_root: object, id: string) => (id === "panel-body" ? body : id === "panel" ? panel : null),
    run: values.run,
  });
  const old = sheet.render().get("panel-prs").handler("on_click");
  panel.hidden = false;
  const current = sheet.render().get("panel-prs").handler("on_click");
  old({}, sheet.cx);
  expect(commands).toEqual([]);
  current({}, sheet.cx);
  expect(commands).toEqual(["layout.hide"]);
});

test("a queued strip close cannot follow the previous icon or reopen a hidden panel", () => {
  const body = {
    active: "prs",
    children: ["prs", "tasks"].map((id) => ({ id, content: { mod: id, props: { selectionField: id } } })),
  };
  const panel = { hidden: false };
  const sheet = sheetTabs([], undefined, {
    spaces: () => [{ id: "s", active: true }],
    window: () => ({ platform: "linux" }),
    shared: (key: string) => (key === "keynav" ? { active: "utilities" } : null),
    run: values.run,
    findNode: (_root: object, id: string) => (id === "panel-body" ? body : id === "panel" ? panel : null),
  });
  const { send } = sheet;
  sheet.render();
  const close = "keynav-close:prs:s";
  send("keynav-right");
  send(close);
  send("keynav-current");
  send("keynav-close:prs:other");
  panel.hidden = true;
  sheet.render();
  send(close);
  expect(commands).toEqual([]);
  panel.hidden = false;
  sheet.render();
  send(close);
  expect(commands).toEqual(["layout.hide"]);
});

const clickMore = (root: Element, side: string, count: number) => {
  const button = root.get(`more-${side}`);
  expect(button.calls.accessibility_label).toEqual([`${count} more tabs`]);
  button.handler("on_click")();
};

test("closing and moving tabs keeps overflow counts and popup targets tied to each tab", () => {
  const sheet = sheetTabs(["a", "b", "c", "d"]);
  const size = (root: Element, id: string, width: number) => {
    const handler = root.get(id).handler("on_size_change");
    handler({ width }, sheet.cx);
  };
  const root = sheet.render();
  for (const [id, width] of [
    ["a", 90],
    ["b", 70],
    ["c", 25],
    ["d", 35],
  ] as const) {
    size(root, `tab-slot-${id}`, width);
  }
  Object.assign(sheet.viewport, { x: 120, width: 100 });
  sheet.measureOnce();
  clickMore(sheet.render(), "left", 2);
  expect(sheet.overlays.at(-1)).toEqual(["b", "a"]);

  sheet.render(["b", "c", "d"]);
  sheet.viewport.x = 30;
  sheet.measureOnce();
  const closed = sheet.render();
  expect(closed.findById("more-right")).toBeUndefined();
  clickMore(closed, "left", 1);
  expect(sheet.overlays.at(-1)).toEqual(["b"]);

  sheet.render(["b", "d", "c"]);
  sheet.viewport.x = 0;
  sheet.measureOnce();
  const moved = sheet.render();
  expect(moved.findById("more-left")).toBeUndefined();
  clickMore(moved, "right", 2);
  expect(sheet.overlays.at(-1)).toEqual(["d", "c"]);
});

test("overflow follows the selected tab when its scroll lands after the first measurement", () => {
  const tabs = ["a", "b", "c"].map((id) => ({ id, named: true, name: id, active: id === "a" }));
  const sheet = sheetTabs([], undefined, { spaces: () => [{ active: true, tabs }] });
  const root = sheet.render();
  for (const { id } of tabs) {
    const resize = root.get(`tab-slot-${id}`).handler("on_size_change");
    resize({ width: 100 }, sheet.cx);
  }
  sheet.viewport.width = 150;
  sheet.measureOnce();
  expect(sheet.edges()).toEqual({ left: [], right: ["b", "c"] });
  expect(sheet.pending.size).toBe(0);

  tabs[0].active = false;
  tabs[2].active = true;
  sheet.render();
  expect(sheet.scrolledTo.at(-1)).toBe(2);
  sheet.measureOnce();
  expect(sheet.pending.size).toBe(1);
  // A scroll alone does not fire a resize event.
  sheet.viewport.x = 150;
  sheet.measureOnce();
  expect(sheet.edges()).toEqual({ left: ["b", "a"], right: [] });
  expect(sheet.pending.size).toBe(0);

  // If the request never lands, stop checking and keep reporting the actual viewport.
  tabs[0].active = true;
  tabs[2].active = false;
  sheet.render();
  const requests = sheet.scrolledTo.length;
  for (let i = 0; i < 10; i++) {
    sheet.measureOnce();
  }
  expect(sheet.pending.size).toBe(0);
  expect(sheet.scrolledTo).toHaveLength(requests);
  expect(sheet.edges()).toEqual({ left: ["b", "a"], right: [] });
});

test("an empty or collapsed strip leaves no retry timer and measures again when laid out", () => {
  const sheet = sheetTabs([]);
  const resize = (root: Element, width: number) => {
    const handler = root.get("tab-scroll").handler("on_size_change");
    handler({ width }, sheet.cx);
  };
  resize(sheet.render(), 0);
  expect(sheet.pending.size).toBe(0);

  const collapsed = sheet.render(["a"]);
  expect(sheet.pending.size).toBe(1);
  sheet.measureOnce();
  expect(sheet.pending.size).toBe(0);

  const tabResized = collapsed.get("tab-slot-a").handler("on_size_change");
  tabResized({ width: 100 }, sheet.cx);
  sheet.viewport.width = 50;
  resize(collapsed, 50);
  sheet.measureOnce();
  expect(sheet.render().findById("more-right")).toBeDefined();

  resize(sheet.render(), 30);
  expect(sheet.pending.size).toBe(1);
  sheet.render([]);
  expect(sheet.pending.size).toBe(0);
});

test("a long overflow menu scrolls to the keyboard selection in both directions", () => {
  const ids = Array.from({ length: 12 }, (_, i) => `tab-${i}`);
  const sheet = sheetTabs(ids, ids);
  const root = sheet.render();
  const list = root.findById("hidden-tab-list");
  expect(list?.calls.track_scroll).toEqual([sheet.scroll]);
  expect(list?.nodes.map((row) => row.calls.id[0])).toEqual(ids.map((id) => `hidden-tab-${id}`));
  const press = root.handler("on_key_down");
  for (const key of ["up", "down", "down", "up", "up", "enter"]) {
    press({ key }, sheet.cx);
  }
  expect(sheet.scrolledTo).toEqual([11, 0, 1, 0, 11]);
  expect(sheet.picked).toEqual(["tab-11"]);
});
