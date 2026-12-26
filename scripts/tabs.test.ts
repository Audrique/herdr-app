import { withOptions } from "./view-fixture";
import { stackActive } from "../defaults/shared/visibility.ts";
import { availableUtilities } from "../defaults/addons/nix-whistle/utilities.ts";
import { formatShortcut } from "../defaults/shared/shortcut.ts";
import { keyName, keyLabel } from "../defaults/addons/nix-whistle/keynames.ts";
import { frontend } from "./frontend";
import { afterAll, beforeEach, expect, setSystemTime, test } from "bun:test";

// Exercise the shipped tab bars without a window or a core.
type Handler = (event: unknown) => void;
class Element {
  nodes: Array<Element> = [];
  calls: Record<string, Array<unknown>> = {};
  findById(id: string): Element | undefined {
    if (this.calls.id?.[0] === id) {
      return this;
    }
    for (const child of this.nodes) {
      const found = child?.findById?.(id);
      if (found) {
        return found;
      }
    }
  }
  constructor() {
    const proxy: Element = new Proxy(this, {
      get: (target, key: string) =>
        key in target
          ? Reflect.get(target, key)
          : (...args: Array<unknown>) => {
              if (key === "child") {
                target.nodes.push(args[0] as Element);
              } else if (key === "children") {
                target.nodes.push(...(args[0] as Array<Element>));
              } else if (key === "when") {
                if (args[0]) {
                  (args[1] as (el: Element) => void)(proxy);
                }
              } else {
                target.calls[key] = args;
              }
              return proxy;
            },
    });
    return proxy;
  }
}
const source = frontend("mods/sheet-tabs/main.ts");
const dialog = ["shared/selection.ts", "shared/dialog-keys.ts"]
  .map(frontend)
  .join("\n")
  .replaceAll(/^import [^;]+;/gm, "")
  .replaceAll(/^export /gm, "");
const element = () => new Element();
const commands: Array<string> = [];
const store: Record<string, string> = {};
const values: Record<string, unknown> = {
  keyName,
  keyLabel,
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
  const handler = sheet.render().calls.on_scroll_wheel[0] as Handler;
  return (y: number, touch_phase = "moved", lines?: number, ms = 8) => {
    now += ms;
    setSystemTime(new Date(now));
    handler({ delta: { x: 0, y }, delta_lines: lines === undefined ? undefined : { x: 0, y: lines }, touch_phase });
  };
}
beforeEach(() => {
  commands.length = 0;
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

const label = new Function(
  "View",
  `${source.replaceAll(/^import [^;]+;/gm, "").replace("export default class Tabs", "class Tabs")}; return label;`,
)(class {});

const claude = { program: { name: "Claude Code", key: "claude", agent: true }, title: "my-task" };

test("opening an agent from the + menu leaves the tab label free to follow the shell and the next agent", async () => {
  const menuSource = frontend("mods/new-menu/main.ts");
  const launches: Array<{ name?: string; space: string; argv: Array<string> }> = [];
  const globals = {
    ...values,
    formatShortcut,
    v_flex: element,
    keys: () => [],
    dialogOutline: (el: Element) => el,
    props: () => ({}),
    closeOverlay() {},
    run(command: string, args: (typeof launches)[number]) {
      expect(command).toBe("tab.new");
      launches.push(args);
    },
  };
  const bindings = withOptions(globals);
  const Menu = new Function(
    ...Object.keys(bindings),
    dialog +
      "\n" +
      menuSource.replaceAll(/^import [^;]+;/gm, "").replace("export default class NewMenu", "return class NewMenu"),
  )(...Object.values(bindings));
  const menu = new Menu();
  const cx = { focus_handle: () => ({ focus() {} }), stop_propagation() {}, spawn() {} };
  menu.init({}, cx);
  menu.agents = [{ ...claude.program, run: ["claude"], installed: true }];
  const root: Element = menu.render();
  (root.findById("claude")!.calls.on_click[0] as () => void)();
  const press = root.calls.on_key_down[0] as (event: object, context: typeof cx) => void;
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
  const globals = {
    View: class {},
    spaces: () => [space],
    stackActive,
    shared: () => null,
    layout: () => ({}),
    findNode: (_root: object, id: string) => (id === "panel-body" ? body : { hidden: false }),
  };
  const Tabs = new Function(
    ...Object.keys(globals),
    source.replaceAll(/^import [^;]+;/gm, "").replace("export default class Tabs", "return class Tabs"),
  )(...Object.values(globals));
  const tabs = new Tabs();
  const changes: Array<unknown> = [];
  tabs.choosePanel = (_owner: object, id: unknown) => changes.push(id);
  tabs.utilities = [];
  tabs.space = space.id;
  tabs.openUtility = "prs";
  tabs.navigate("close-utility:tasks:s", {});
  space.id = "another";
  tabs.navigate("close-utility:prs:s", {});
  space.id = "s";
  body.active = "tasks";
  tabs.navigate("close-utility:prs:s", {});
  expect(changes).toEqual([]);
  body.active = "browser"; // The stack shows the first visible child instead.
  tabs.navigate("close-utility:prs:s", {});
  expect(changes).toEqual([null]);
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
  const sheet = sheetTabs([], undefined, {
    spaces: () => [space],
    props: () => ({ selectionField: "tabs" }),
    window: () => ({ platform: "linux" }),
    shared: (key: string) => data.get(key),
    setShared: (key: string, value: unknown) => data.set(key, value),
    rowHover: () => ({ retain() {} }),
    findNode: (_root: object, id: string) => (id === "panel-body" ? body : id === "panel" ? { hidden: true } : null),
    run: (command: string) => commands.push(command),
  });
  const changes: Array<string> = [];
  sheet.view.choosePanel = (_owner: object, id: string) => changes.push(id);
  const send = (command: string) => sheet.view.navigate(command, sheet.cx);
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
  expect(commands).toEqual(Array(4).fill("nix-whistle.field:panel"));
});

test("overflow keeps the outlined tab when a different tab exits, and falls back when it exits", () => {
  const ids = ["a", "b", "c", "d"];
  for (const [remaining, expected] of [
    [["b", "c", "d"], "c"],
    [["a", "b"], "b"],
  ] as const) {
    const sheet = sheetTabs(ids, ids);
    const press = (root: Element, key: string) =>
      (root.calls.on_key_down[0] as (event: { key: string }, cx: unknown) => void)({ key }, sheet.cx);
    const root = sheet.render();
    press(root, "down");
    press(root, "down");
    press(sheet.render([...remaining]), "enter");
    expect(sheet.picked).toEqual([expected]);
  }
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
    availableUtilities,
    stackActive,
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
  const bindings = withOptions(globals);
  const SheetTabs = new Function(
    ...Object.keys(bindings),
    dialog + "\n" + source.replaceAll(/^import [^;]+;/gm, "").replace("export default class Tabs", "return class Tabs"),
  )(...Object.values(bindings));
  const view = new SheetTabs();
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
  view.init(undefined, cx);
  return {
    view,
    render: (tabs = ids): Element => {
      ids = tabs;
      return view.render(cx);
    },
    measureOnce: () => {
      for (const fire of [...pending]) {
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
    findNode: (_root: object, id: string) => (id === "panel-body" ? body : panel),
  });
  const changes: Array<string | null> = [];
  Object.assign(sheet.view, {
    utility: "prs",
    openUtility: "prs",
    utilities: ["prs", "tasks"],
    iconsVisible: true,
    choosePanel: (_owner: object, id: string | null) => changes.push(id),
  });
  const send = (command: string) => sheet.view.navigate(command, sheet.cx);
  const close = "keynav-close:prs:s";
  send("keynav-right");
  send(close);
  send("keynav-current");
  send("keynav-close:prs:other");
  panel.hidden = true;
  sheet.view.openUtility = null;
  send(close);
  expect(changes).toEqual([]);
  panel.hidden = false;
  sheet.view.openUtility = "prs";
  send(close);
  expect(changes).toEqual([null]);
});

test("closing and moving tabs keeps overflow counts and popup targets tied to each tab", () => {
  const sheet = sheetTabs(["a", "b", "c", "d"]);
  const size = (root: Element, id: string, width: number) => {
    const handler = root.findById(id)!.calls.on_size_change[0] as (size: { width: number }, cx: unknown) => void;
    handler({ width }, sheet.cx);
  };
  const clickMore = (root: Element, side: string, count: number) => {
    const button = root.findById(`more-${side}`)!;
    expect(button.calls.accessibility_label).toEqual([`${count} more tabs`]);
    (button.calls.on_click[0] as () => void)();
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
    const resize = root.findById(`tab-slot-${id}`)!.calls.on_size_change[0] as (
      size: { width: number },
      cx: unknown,
    ) => void;
    resize({ width: 100 }, sheet.cx);
  }
  sheet.viewport.width = 150;
  sheet.measureOnce();
  expect(sheet.view.edges).toEqual({ left: [], right: ["b", "c"] });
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
  expect(sheet.view.edges).toEqual({ left: ["b", "a"], right: [] });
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
  expect(sheet.view.edges).toEqual({ left: ["b", "a"], right: [] });
});

test("an empty or collapsed strip leaves no retry timer and measures again when laid out", () => {
  const sheet = sheetTabs([]);
  const resize = (root: Element, width: number) => {
    const handler = root.findById("tab-scroll")!.calls.on_size_change[0] as (
      size: { width: number },
      cx: unknown,
    ) => void;
    handler({ width }, sheet.cx);
  };
  resize(sheet.render(), 0);
  expect(sheet.pending.size).toBe(0);

  const collapsed = sheet.render(["a"]);
  expect(sheet.pending.size).toBe(1);
  sheet.measureOnce();
  expect(sheet.pending.size).toBe(0);

  const tabResized = collapsed.findById("tab-slot-a")!.calls.on_size_change[0] as (
    size: { width: number },
    cx: unknown,
  ) => void;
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
  const press = root.calls.on_key_down[0] as (event: { key: string }, cx: unknown) => void;
  for (const key of ["up", "down", "down", "up", "up", "enter"]) {
    press({ key }, sheet.cx);
  }
  expect(sheet.scrolledTo).toEqual([11, 0, 1, 0, 11]);
  expect(sheet.picked).toEqual(["tab-11"]);
});
