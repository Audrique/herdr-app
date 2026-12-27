import { mountInstalled } from "../fixtures/mount";
import type Tabs from "../../../defaults/mods/sheet-tabs/main.ts";
import type { AgentPins } from "../../../defaults/mods/sheet-side/agents/pins.ts";
import { formatShortcut } from "../../../defaults/shared/input/shortcut.ts";
import { expect, test } from "bun:test";

const hiddenPanel = { id: "panel", type: "container", hidden: true };
function harness() {
  const data = new Map<string, string>();
  const tasks: Array<Promise<void>> = [];
  const labels: Array<Array<string>> = [];
  const actions: Array<unknown> = [];
  const after = new Map<number, Array<(context: unknown) => void>>();
  const delay = Promise.withResolvers<void>();
  const globals = {
    View: class {},
    checking: () => false,
    props: () => null,
    ScrollHandle: { new: () => ({}) },
    localStorage: {
      getItem: (key: string) => data.get(key),
      setItem: (key: string, value: string) => data.set(key, value),
    },
    run: (...args: Array<unknown>) => actions.push(args),
    hc: async (args: Array<string>) => {
      labels.push(args);
      await delay.promise;
      return { code: 0 };
    },
  };
  const cx = {
    notify() {},
    spawn(fn: (context: unknown) => Promise<void>) {
      tasks.push(fn(cx));
    },
    timer: {
      every() {},
      after(ms: number, fn: (context: unknown) => void) {
        after.set(ms, [...(after.get(ms) ?? []), fn]);
      },
    },
  };
  return {
    data,
    labels,
    actions,
    cx,
    release: delay.resolve,
    pins: () =>
      mountInstalled<AgentPins, typeof cx>("mods/sheet-side/agents/pins.js", globals, {
        name: "AgentPins",
        methods: ["toggle", "visible"],
      }),
    tabs() {
      const view = mountInstalled<Tabs, typeof cx>("mods/sheet-tabs/main.js", globals, {
        methods: ["init", "syncPanel"],
      });
      view.init({}, cx);
      return view;
    },
    expire(ms: number) {
      const callbacks = after.get(ms) ?? [];
      after.delete(ms);
      for (const call of callbacks) {
        call(cx);
      }
    },
    async settled() {
      await Promise.all(tasks.splice(0));
    },
  };
}

test("menus and help share platform labels, modifier priority and fallback for unknown strokes", () => {
  const chord = "secondary-shift-PageDown ctrl--";
  expect(formatShortcut(chord, false)).toBe("Ctrl ⇧ Page Down, Ctrl -");
  expect(formatShortcut(chord, true)).toBe("⇧⌘Page Down, ⌃-");
  expect(formatShortcut("ctrl-Shift ctrl-X cmd-escape", false)).toBe("Ctrl ⇧, Ctrl ⇧ X, Super Esc");
  expect(formatShortcut("foo-bar alt-pageup", true)).toBe("foo-bar, ⌥Page Up");
  expect(formatShortcut(undefined, true)).toBe("");
});

test("the first space uses layout clicks over a previously saved panel", () => {
  const h = harness();
  h.data.set("panels", '{"s1":"tasks","s2":"automations"}');
  h.tabs().syncPanel({ id: "s1" }, hiddenPanel, null, ["tasks", "automations"], h.cx);
  expect(h.actions).toEqual([]);
  expect(JSON.parse(h.data.get("panels") ?? "null")).toEqual({ s1: null, s2: "automations" });
});

test("a reset that interrupts panel restoration records the final closed state", () => {
  const h = harness();
  h.data.set("panels", '{"s2":"tasks"}');
  const tabs = h.tabs();
  tabs.syncPanel({ id: "s1" }, hiddenPanel, null, ["tasks"], h.cx);
  tabs.syncPanel({ id: "s2" }, hiddenPanel, null, ["tasks"], h.cx);
  expect(h.actions.at(-1)).toEqual(["layout.show", { id: "panel" }]);
  tabs.syncPanel({ id: "s2" }, hiddenPanel, null, ["tasks"], h.cx);
  h.expire(1000);
  tabs.syncPanel({ id: "s2" }, hiddenPanel, null, ["tasks"], h.cx);
  expect(JSON.parse(h.data.get("panels") ?? "null")).toEqual({ s1: null, s2: null });
});

test("closing a panel that is unavailable in this layout preserves its saved choice", () => {
  const h = harness();
  h.data.set("panels", '{"s2":"prs"}');
  const tabs = h.tabs();
  const body = { id: "panel-body", type: "stack", active: "tasks", children: [{ id: "tasks", type: "mod" }] };
  tabs.syncPanel({ id: "s1" }, { ...hiddenPanel, hidden: false }, body, ["tasks"], h.cx);
  tabs.syncPanel({ id: "s2" }, { ...hiddenPanel, hidden: false }, body, ["tasks"], h.cx);
  expect(h.actions).toEqual([["layout.hide", { id: "panel" }]]);
  tabs.syncPanel({ id: "s2" }, hiddenPanel, null, ["tasks"], h.cx);
  expect(JSON.parse(h.data.get("panels") ?? "null")).toEqual({ s1: "tasks", s2: "prs" });
});

test("expiring optimistic feedback cannot drop an unpin queued behind a slow pin", async () => {
  const h = harness();
  const list = h.pins();
  const agent = { address: "cloud/t1", pinned: false };
  list.toggle(agent, h.cx);
  list.toggle(agent, h.cx);
  h.expire(4000);
  expect(h.labels).toEqual([["label", "cloud/t1", "herdr.pinned=1"]]);
  h.release();
  await h.settled();
  expect(h.labels).toEqual([
    ["label", "cloud/t1", "herdr.pinned=1"],
    ["label", "cloud/t1", "herdr.pinned="],
  ]);
});

test("a click after feedback expires follows the pin state shown by the row", async () => {
  const h = harness();
  const list = h.pins();
  const agent = { address: "cloud/t1", pinned: true };
  list.toggle(agent, h.cx);
  h.expire(4000);
  list.toggle(agent, h.cx);
  h.release();
  await h.settled();
  expect(h.labels).toEqual([
    ["label", "cloud/t1", "herdr.pinned="],
    ["label", "cloud/t1", "herdr.pinned="],
  ]);
});

test("a confirmed pin follows Core again as soon as the label is observed", async () => {
  const h = harness();
  const pins = h.pins();
  const agent = { address: "t1", pinned: false };
  pins.toggle(agent, h.cx);
  expect(pins.visible(agent).pinned).toBe(true);
  h.release();
  await h.settled();
  expect(pins.visible(agent).pinned).toBe(true);
  expect(pins.visible({ ...agent, pinned: true }).pinned).toBe(true);
  expect(pins.visible(agent).pinned).toBe(false);
});
