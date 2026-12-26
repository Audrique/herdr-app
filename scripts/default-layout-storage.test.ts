import { withOptions } from "./view-fixture";
import { formatShortcut } from "../defaults/shared/shortcut.ts";
import { frontend } from "./frontend";
import { expect, test } from "bun:test";
import { stackActive } from "../defaults/shared/visibility.ts";

async function load(mod: string, file: string, name: string, bindings = {}) {
  const source = frontend(`mods/${mod}/${file}`)
    .replaceAll(/^import [^;]+;/gm, "")
    .replaceAll(/^export (default )?/gm, "");
  return new Function(...Object.keys(bindings), source + "\nreturn " + name)(...Object.values(bindings));
}

async function harness() {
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
  const AgentList = await load("sheet-side", "agents.ts", "AgentList", globals);
  const Tabs = await load("sheet-tabs", "main.ts", "Tabs", withOptions({ ...globals, stackActive }));
  return {
    data,
    labels,
    actions,
    cx,
    release: delay.resolve,
    agents: () => new AgentList(cx, true),
    tabs() {
      const view = new Tabs();
      view.init();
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

test("the first space uses layout clicks over a previously saved panel", async () => {
  const h = await harness();
  h.data.set("panels", '{"s1":"tasks","s2":"automations"}');
  h.tabs().syncPanel({ id: "s1" }, { hidden: true }, {}, ["tasks", "automations"], h.cx);
  expect(h.actions).toEqual([]);
  expect(JSON.parse(h.data.get("panels")!)).toEqual({ s1: null, s2: "automations" });
});

test("a reset that interrupts panel restoration records the final closed state", async () => {
  const h = await harness();
  h.data.set("panels", '{"s2":"tasks"}');
  const tabs = h.tabs();
  tabs.syncPanel({ id: "s1" }, { hidden: true }, {}, ["tasks"], h.cx);
  tabs.syncPanel({ id: "s2" }, { hidden: true }, {}, ["tasks"], h.cx);
  expect(h.actions.at(-1)).toEqual(["layout.show", { id: "panel" }]);
  tabs.syncPanel({ id: "s2" }, { hidden: true }, {}, ["tasks"], h.cx);
  h.expire(1000);
  tabs.syncPanel({ id: "s2" }, { hidden: true }, {}, ["tasks"], h.cx);
  expect(JSON.parse(h.data.get("panels")!)).toEqual({ s1: null, s2: null });
});

test("closing a panel that is unavailable in this layout preserves its saved choice", async () => {
  const h = await harness();
  h.data.set("panels", '{"s2":"prs"}');
  const tabs = h.tabs();
  const body = { active: "tasks", children: [{ id: "tasks" }] };
  tabs.syncPanel({ id: "s1" }, { hidden: false }, body, ["tasks"], h.cx);
  tabs.syncPanel({ id: "s2" }, { hidden: false }, body, ["tasks"], h.cx);
  expect(h.actions).toEqual([["layout.hide", { id: "panel" }]]);
  tabs.syncPanel({ id: "s2" }, { hidden: true }, {}, ["tasks"], h.cx);
  expect(JSON.parse(h.data.get("panels")!)).toEqual({ s1: "tasks", s2: "prs" });
});

test("expiring optimistic feedback cannot drop an unpin queued behind a slow pin", async () => {
  const h = await harness();
  const list = h.agents();
  const agent = { address: "cloud/t1", pinned: false };
  list.togglePin(agent, h.cx);
  list.togglePin(agent, h.cx);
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
  const h = await harness();
  const list = h.agents();
  const agent = { address: "cloud/t1", pinned: true };
  list.togglePin(agent, h.cx);
  h.expire(4000);
  list.togglePin(agent, h.cx);
  h.release();
  await h.settled();
  expect(h.labels).toEqual([
    ["label", "cloud/t1", "herdr.pinned="],
    ["label", "cloud/t1", "herdr.pinned="],
  ]);
});
