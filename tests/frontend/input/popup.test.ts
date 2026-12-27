import { mountInstalled } from "../fixtures/mount";
import { Element } from "../fixtures/elements";
import type Confirm from "../../../defaults/mods/confirm/main.ts";
import type Menu from "../../../defaults/mods/menu/main.ts";
import type { SidebarMenu } from "../../../defaults/mods/sheet-side/menus.ts";
import type { DialogKeys } from "../../../defaults/shared/input/dialog-keys.ts";
import dialogDefaults from "../../../src/keys/dialog.json";
import { expect, test } from "bun:test";

interface Session {
  id: string;
  name: string;
  machine: string | null;
  active?: boolean;
  tabs: Array<{ id: string; panes: number; name?: string; active?: boolean }>;
}

interface Popups {
  prompt: object;
  confirm: Pick<Confirm, "review" | "scroll">;
  menu: Pick<Menu, "list">;
  "new-menu": { agents: Array<{ key: string; name: string; installed: boolean; run: Array<string> }> };
  "sheet-side": Pick<SidebarMenu, "list" | "git" | "coreMachines">;
}

type Popup<Name extends keyof Popups> = Popups[Name] & {
  init?(props: object, cx: object): void;
  render(theme?: object): Element;
  keys: {
    field: string | null;
    popup(element: Element, options: Parameters<DialogKeys["popup"]>[1]): void;
  };
};

function sessions() {
  return {
    selection: { kind: "session", rows: ["local", "cloud/one", "other"], anchor: 1, cursor: 0 } as {
      rows: Array<string>;
      anchor: number;
      cursor: number;
      kind?: string;
      focused?: string;
      tab?: string;
      skipped?: Array<string>;
    },
    terminals: [] as Array<{ address: string; parent?: string; state: string }>,
    spaces: [
      { id: "local", name: "One", tabs: [{ id: "a", panes: 2 }], machine: null },
      { id: "cloud/one", name: "Two", tabs: [{ id: "b", panes: 1 }], machine: "cloud" },
    ] as Array<Session>,
    panes: [
      { tab: "a", pane: "p", terminal: "t1" },
      { tab: "a", pane: "q", terminal: null },
      { tab: "b", pane: "r", terminal: "cloud/t1" },
    ],
    machines: [
      { name: null, layout: "ready" },
      { name: "cloud", layout: "ready" },
    ],
  };
}

function isHandler(value: unknown): value is (event: object, cx: object) => void {
  return typeof value === "function";
}

// Run the actual views and bindings. Track keyboard ownership independently
// from DialogKeys.typing so a stale native input focus can't pass unnoticed.
function popup<Name extends keyof Popups>(
  name: Name,
  managed = true,
  tab = name === "sheet-side" ? "machines" : "tab",
  batch?: ReturnType<typeof sessions>,
  dialog: Record<string, Array<string>> = dialogDefaults,
) {
  const calls: Array<unknown> = [];
  const space = { id: "s", active: true, machine: null as string | null };
  type Handler = (event: object, context: typeof cx) => void;
  const actions = new Map<string, Handler>();
  function action(name: string, event = {}) {
    const fn = actions.get(name);
    if (!fn) {
      throw new Error(`Not bound: ${name}`);
    }
    fn(event, cx);
  }
  let focus = "";
  let retry: () => void;
  let stopped = false;
  const cx = {
    notify() {},
    spawn() {}, // Supply delayed discoveries explicitly.
    stop_propagation() {
      stopped = true;
    },
    focus_handle: () => ({
      focus() {
        focus = "root";
      },
      is_focused: () => focus === "root",
    }),
    timer: {
      after(_ms: number, fn: () => void) {
        retry = fn;
      },
    },
  };
  let value = "";
  const input = {
    on: (id: string, fn: Handler) => actions.set(id, fn),
    focus() {
      focus = "input";
      action("focus");
    },
    value: () => value,
  };
  const element = () =>
    new Element((name, [first, second]) => {
      if (name === "on_action" && typeof first === "string" && isHandler(second)) {
        actions.set(first, second);
      }
      if (name === "on_key_down" && isHandler(first)) {
        actions.set("key", first);
      }
    });
  const host = {
    View: class {},
    div: element,
    h_flex: element,
    v_flex: element,
    svg: element,
    image: element,
    ScrollHandle: { new: () => ({ scroll_to_item() {} }) },
    Input: { new: element },
    InputState: { new: () => input },
    dialogMode: (typing: boolean) => ({ badge: typing ? "TYPE" : "WHISTLE", color: "#49627a", height: 24 }),
    theme: () => ({}),
    shared: (key: string) =>
      key === "layout" ? "main" : key === "whistle" ? { sticky: managed, enabled: true, desktop: { dialog } } : null,
    spaces: () => batch?.spaces ?? [space],
    machines: () => batch?.machines ?? [],
    terminals: () => batch?.terminals ?? [],
    panes: () => batch?.panes ?? [],
    notify: ({ title }: { title: string }) => calls.push(["notify", title]),
    setShared: (key: string, value: unknown) => calls.push([key, value]),
    openOverlay: (spec: object) => calls.push(["open", spec]),
    props: () => ({
      overlay: name,
      selection: batch?.selection,
      command: { name: "command", args: { id: 1 } },
      tab,
      target: { id: 1, space: "s" },
    }),
    keys: () => [],
    window: () => ({}),
    closeOverlay: (id: string) => calls.push(["close", id]),
    run: (id: string, args: object) => calls.push([id, args]),
  };
  const sidebar = name === "sheet-side";
  const view = mountInstalled<Popup<Name>>(sidebar ? "mods/sheet-side/menus.js" : `mods/${name}/main.js`, host, {
    methods: ["render"],
    name: sidebar ? "SidebarMenu" : "default",
    args: sidebar ? [{ menu: tab, space: "s" }, cx] : [],
    override(id) {
      if (id === "./shared/input/field-outline.js") {
        return { dialogMode: host.dialogMode };
      }
    },
  });
  view.init?.({}, cx);
  view.render({});
  return {
    calls,
    view,
    footer() {
      const bottom = view.render({}).nodes.at(-1);
      const bar = bottom?.nodes[0];
      const badge = bar?.nodes[0];
      return [bottom?.calls.h?.[0], bar?.calls.id?.[0], badge?.calls.id?.[0], badge?.labels[0]];
    },
    space,
    focus: () => focus,
    retry: () => retry(),
    edit(text: string) {
      value = text;
      actions.get("change")?.({}, cx);
    },
    action,
    hasAction: (name: string) => actions.has(name),
    element,
    key(key: string, extra = {}) {
      stopped = false;
      action("key", { key, modifiers: {}, ...extra });
      return stopped;
    },
  };
}

test("prompt: layout actions and Tab leave native editing; only plain i on Name can resume", () => {
  const p = popup("prompt");
  expect(p.focus()).toBe("input");
  for (const key of ["h", "j", "g", "g", "0", "$", "i", "enter"]) {
    expect(p.key(key)).toBe(false);
  }
  expect(p.calls).toEqual([]);
  p.action("nix-whistle.mode:whistle");
  p.retry();
  expect(p.focus()).toBe("root");
  p.key("j");
  p.key("j");
  expect(p.view.keys.field).toBe("pm-save");
  p.key("0");
  p.key("h");
  p.key("i");
  expect(p.view.keys.field).toBe("pm-cancel");
  expect(p.focus()).toBe("root");
  p.action("dialog.previous");
  for (const extra of [{ is_held: true }, { modifiers: { shift: true } }, { modifiers: { control: true } }]) {
    p.key("i", extra);
  }
  expect(p.focus()).toBe("root");
  p.key("i");
  expect(p.focus()).toBe("input");
  p.edit("edited");
  p.action("dialog.previous");
  expect(p.focus()).toBe("root");
  expect(p.view.keys.field).toBe("pm-save");
  p.key("enter");
  expect(p.calls).toEqual([
    ["close", "prompt"],
    ["command", { id: 1, name: "edited" }],
  ]);
});

test("ordinary popups leave overlay.close to the synchronous host action", () => {
  for (const name of ["prompt", "confirm", "menu"] as const) {
    expect(popup(name).hasAction("overlay.close")).toBe(false);
  }
});

test("prompt: native submit owns Enter; Escape and Cancel never submit", () => {
  const p = popup("prompt");
  p.edit("edited");
  p.key("enter");
  p.action("submit");
  expect(p.calls).toEqual([
    ["close", "prompt"],
    ["command", { id: 1, name: "edited" }],
  ]);
  for (const cancel of ["escape", "enter"]) {
    const d = popup("prompt");
    if (cancel === "enter") {
      d.action("dialog.next");
    }
    d.key(cancel);
    expect(d.calls).toEqual([["close", "prompt"]]);
  }
});

test("popup capabilities: hidden and temporarily read-only inputs cannot take focus", () => {
  const p = popup("prompt");
  p.action("nix-whistle.switch-mode");
  let busy = true;
  const rows = [["name"]];
  p.view.keys.popup(p.element(), { rows, editable: () => !busy });
  p.key("i");
  expect(p.focus()).toBe("root");
  busy = false;
  rows.pop();
  p.key("i");
  expect(p.focus()).toBe("root");
  rows.push(["name"]);
  p.key("i");
  expect(p.focus()).toBe("input");
});

test("confirm: horizontal edges clamp, vertical motion and repeat cannot confirm", () => {
  const d = popup("confirm");
  for (const key of ["h", "h", "j", "k", "i"]) {
    d.key(key);
  }
  d.key("enter", { is_held: true });
  expect(d.calls).toEqual([]);
  d.key("enter");
  expect(d.calls).toEqual([["close", "confirm"]]);
  const yes = popup("confirm");
  yes.action("dialog.next");
  expect(yes.view.keys.field).toBe("no");
  yes.key("4", { key_char: "$", modifiers: { shift: true } });
  yes.key("enter");
  expect(yes.calls).toEqual([
    ["close", "confirm"],
    ["command", { id: 1 }],
  ]);
});

test("agent review deduplicates selected subtrees, checks every descendant and honors skips", () => {
  const batch = sessions();
  batch.selection = { kind: "agent", rows: ["kid", "root", "other"], anchor: 2, cursor: 0 };
  batch.terminals = [
    { address: "root", state: "live" },
    { address: "kid", parent: "root", state: "live" },
    { address: "grandchild", parent: "kid", state: "live" },
    { address: "other", state: "live" },
  ];
  const show = () => popup("confirm", true, "tab", batch);
  const review = show();
  expect(review.view.review?.total).toBe(4);
  review.key("enter");
  expect(review.calls.slice(1)).toEqual([
    [
      "terminal.kill",
      { terminal: "root", include_placed: true, confirmed: ["root", true, ["grandchild", "kid", "root"]] },
    ],
    ["terminal.kill", { terminal: "other", include_placed: true, confirmed: ["other", true, ["other"]] }],
  ]);
  batch.selection.skipped = ["kid"];
  expect(show().view.review).toBeUndefined();
  batch.selection.skipped = [];
  const stale = show();
  batch.terminals.push({ address: "new", state: "live", parent: "other" });
  stale.key("enter");
  expect(stale.calls).toEqual([
    ["close", "confirm"],
    ["notify", "No agents closed"],
  ]);
});

test("pane review respects skips, rechecks every terminal and promotes only a complete tab", () => {
  const batch = sessions();
  const tab = { id: "a", name: "Work", active: true, panes: 3 };
  const space = { ...batch.spaces[0], active: true, tabs: [tab, { id: "other", panes: 1 }] };
  batch.spaces = [space];
  batch.panes.push({ tab: "a", pane: "z", terminal: "t3" }, { tab: "other", pane: "keep", terminal: "t4" });
  batch.selection = {
    kind: "pane",
    focused: "local",
    tab: "a",
    rows: ["p", "q", "z"],
    anchor: 2,
    cursor: 0,
    skipped: ["q"],
  };
  const show = () => popup("confirm", true, "tab", batch);
  const review = show();
  review.key("enter");
  expect(review.calls.slice(1)).toEqual(
    [
      ["z", "t3"],
      ["p", "t1"],
    ].map(([pane, term]) => [
      "pane.close",
      {
        pane,
        confirmed: [
          "pane.close",
          pane,
          "local",
          `One · tab Work · ${term}\nPanes: 1 · Terminals to end: 1`,
          [["a", pane, term]],
        ],
      },
    ]),
  );
  const stale = show();
  batch.panes[0].terminal = "different";
  stale.key("enter");
  expect(stale.calls).toEqual([
    ["close", "confirm"],
    ["notify", "No panes closed"],
  ]);
  batch.selection.skipped = [];
  expect(show().view.review?.commands.map((c) => c.name)).toEqual(["tab.close"]);
  space.tabs.pop();
  expect(show().view.review?.commands.map((c) => c.name)).toEqual(["space.close"]);
});

test("tab review closes right-to-left, checks pane scope and escalates all tabs to one session", () => {
  const batch = sessions();
  const ids = ["a", "b", "c"];
  batch.selection = { kind: "tab", focused: "local", rows: ids, anchor: 0, cursor: 1 };
  Object.assign(batch.selection, { project: null });
  batch.spaces = [
    { ...batch.spaces[0], active: true, tabs: ids.map((id, i) => ({ id, name: String(i + 1), panes: 1 })) },
  ];
  batch.panes = ids.map((tab) => ({ tab, pane: `p${tab}`, terminal: `t${tab}` }));
  const show = () => popup("confirm", true, "tab", batch);
  const review = show();
  review.key("enter");
  expect(review.calls.slice(1)).toEqual(
    ["b", "a"].map((id) => [
      "tab.close",
      {
        id,
        confirmed: [
          "tab.close",
          id,
          "local",
          `One · tab ${ids.indexOf(id) + 1}\nPanes: 1 · Terminals to end: 1`,
          [[id, `p${id}`, `t${id}`]],
        ],
      },
    ]),
  );
  const stale = show();
  batch.panes[1].terminal = "different";
  stale.key("enter");
  expect(stale.calls.at(-1)).toEqual(["notify", "No tabs closed"]);
  batch.selection.cursor = 2;
  const all = show();
  expect(all.view.review?.closesSession).toBeTrue();
  all.key("enter");
  expect(all.calls.slice(1)).toEqual([["space.close", expect.objectContaining({ id: "local" })]]);
});

test("one session review sends only the pinned native close scopes, even after reordering", () => {
  const batch = sessions();
  const d = popup("confirm", true, "tab", batch);
  expect(d.view.review?.total).toBe(2);
  expect(d.view.review?.rows).toEqual([
    { id: "local", name: "One", machine: null, tabs: 1, panes: 2, terminals: 1 },
    { id: "cloud/one", name: "Two", machine: "cloud", tabs: 1, panes: 1, terminals: 1 },
  ]);
  batch.spaces.reverse();
  d.key("enter", { is_held: true });
  expect(d.calls).toEqual([]);
  d.key("enter");
  d.key("enter");
  expect(d.calls).toEqual([
    ["close", "confirm"],
    [
      "space.close",
      {
        id: "local",
        confirmed: [
          "space.close",
          "local",
          "local",
          "One · tabs: 1\nPanes: 2 · Terminals to end: 1",
          [
            ["a", "p", "t1"],
            ["a", "q", null],
          ],
        ],
      },
    ],
    [
      "space.close",
      {
        id: "cloud/one",
        confirmed: [
          "space.close",
          "cloud/one",
          "cloud/one",
          "Two · tabs: 1\nPanes: 1 · Terminals to end: 1",
          [["b", "r", "cloud/t1"]],
        ],
      },
    ],
  ]);
});

test("reviewing a long selection never moves the action or changes the close targets", () => {
  const batch = sessions();
  for (let i = 0; i < 10; i++) {
    const id = `item-${i}`;
    batch.spaces.push({ id, name: "Repeated", machine: null, tabs: [{ id, panes: 1 }] });
    batch.panes.push({ tab: id, pane: id, terminal: id });
  }
  const rows = batch.spaces.map((s) => s.id);
  Object.assign(batch.selection, { rows, anchor: 0, cursor: rows.length - 1, skipped: ["item-3"] });
  const d = popup("confirm", true, "tab", batch);
  const seen: Array<number> = [];
  if (!d.view.scroll) {
    throw new Error("Missing review scroll");
  }
  d.view.scroll.scroll_to_item = (index: number) => seen.push(index);
  expect(d.view.review?.total).toBe(11);
  expect(d.view.review?.rows.map((item: { id: string }) => item.id)).toEqual(rows.filter((id) => id !== "item-3"));
  for (const key of ["k", "down", "j", "pagedown", "pagedown", "up", "pageup"]) {
    expect(d.key(key)).toBe(true);
  }
  expect(seen).toEqual([0, 1, 2, 7, 10, 9, 4]);
  expect(d.view.keys.field).toBe("yes");
  d.key("h");
  d.key("k");
  d.key("j");
  d.key("pagedown");
  expect(d.view.keys.field).toBe("no");
  expect(d.calls).toEqual([]);
  d.key("enter");
  expect(d.calls).toEqual([["close", "confirm"]]);
});

test("a repeated session id cannot submit multiple close requests", () => {
  const batch = sessions();
  batch.selection.rows = ["local", "local"];
  const d = popup("confirm", true, "tab", batch);
  expect(d.view.keys.field).toBe("no");
  d.key("enter");
  expect(d.calls).toEqual([["close", "confirm"]]);
});

test("cancel, missing sessions and changes to any reviewed target leave the entire batch alone", () => {
  const cancelled = popup("confirm", true, "tab", sessions());
  cancelled.key("escape");
  expect(cancelled.calls).toEqual([["close", "confirm"]]);
  const missing = sessions();
  missing.spaces.pop();
  const unavailable = popup("confirm", true, "tab", missing);
  unavailable.key("enter");
  expect(unavailable.calls).toEqual([["close", "confirm"]]);
  for (const change of ["replaced", "added", "removed", "offline", "renamed", "moved"]) {
    const batch = sessions();
    const d = popup("confirm", true, "tab", batch);
    if (change === "replaced") {
      batch.panes[2].terminal = "cloud/new";
    }
    if (change === "added") {
      batch.spaces[1].tabs[0].panes++;
      batch.panes.push({ tab: "b", pane: "new", terminal: "cloud/new" });
    }
    if (change === "removed") {
      batch.spaces.pop();
    }
    if (change === "offline") {
      batch.machines[1].layout = "unavailable";
    }
    if (change === "renamed") {
      batch.spaces[0].name = "Changed";
    }
    if (change === "moved") {
      batch.spaces[1].machine = null;
    }
    d.key("enter");
    expect(d.calls).toEqual([
      ["close", "confirm"],
      ["notify", "No sessions closed"],
    ]);
  }
});

test("popup lists: page size is opt-in and a live cursor clamps before another paint", () => {
  const p = popup("prompt");
  let at = 0;
  p.view.keys.popup(p.element(), {
    list: {
      count: 8,
      page: 5,
      index: () => at,
      select: (next: number) => {
        at = next;
      },
    },
  });
  p.key("pagedown");
  expect(at).toBe(5);
  p.key("pagedown");
  expect(at).toBe(7);
  p.key("pageup");
  p.key("pageup");
  expect(at).toBe(0);
});

test("context menu: only an in-range item activates; a fresh render restores a visible cursor", () => {
  const d = popup("menu");
  d.view.list.at = 4;
  d.key("enter");
  expect(d.calls).toEqual([]);
  d.view.render();
  expect(d.view.list.at).toBe(2);
  d.key("g");
  d.key("g");
  d.key("enter");
  expect(d.calls).toEqual([
    ["close", "menu"],
    ["tab.rename", { id: 1 }],
  ]);
});

test("agent sort is a sidebar choice and keeps selection in the popup", () => {
  const d = popup("sheet-side", true, "sort");
  expect(d.view.list.at).toBe(0);
  d.key("j");
  d.key("enter");
  expect(d.calls).toEqual([
    ["agents.sort", "grouped"],
    ["close", "sheet-side"],
  ]);
});

test("a disappearing worktree action cannot be replaced with Close", () => {
  for (const repaint of [false, true]) {
    const d = popup("sheet-side", true, "space");
    d.view.git = "linked";
    d.view.render({});
    d.key("j");
    d.view.git = undefined;
    if (repaint) {
      d.view.render({});
    }
    d.key("enter");
    expect(d.calls).toEqual([]);
  }
});

test("the main sidebar keeps Close selected when worktree actions arrive", () => {
  for (const repaint of [false, true]) {
    const d = popup("sheet-side", true, "space");
    d.key("j");
    d.view.git = "linked";
    if (repaint) {
      d.view.render({});
    }
    d.key("enter");
    expect(d.calls).toEqual([
      ["close", "sheet-side"],
      ["space.close", { id: "s" }],
    ]);
  }
});

test("the machines popup keeps its target or waits for movement when it disappears", () => {
  for (const removed of [false, true]) {
    const d = popup("sheet-side", true, "machines");
    d.view.coreMachines = [{ name: "work" }];
    d.view.render({});
    d.key("j");
    d.view.coreMachines = [{ name: "other" }, ...(removed ? [] : [{ name: "work" }])];
    d.view.render({});
    d.key("enter");
    expect(d.calls).toEqual(
      removed
        ? []
        : [
            ["close", "sheet-side"],
            ["space.new", { machine: "work" }],
          ],
    );
  }
});

test("Escape dismisses the sidebar menu without changing the session", () => {
  const d = popup("sheet-side", true, "space");
  d.key("j");
  d.action("overlay.close");
  expect(d.calls).toEqual([["close", "sheet-side"]]);
});

test("New never launches a cached agent or a substitute shell after discovery removes the choice", () => {
  for (const repaint of [false, true]) {
    const d = popup("new-menu");
    d.view.agents = [{ key: "pi", name: "Pi", installed: true, run: ["pi"] }];
    d.view.render();
    d.key("j");
    d.view.agents[0] = { ...d.view.agents[0], installed: false };
    if (repaint) {
      d.view.render();
    }
    d.key("enter");
    expect(d.calls).toEqual([]);
    d.view.render();
    d.key("j");
    d.key("enter");
    expect(d.calls).toEqual([
      ["close", "new-menu"],
      ["tab.new", { space: "s" }],
    ]);
  }
});

test("New won't run a changed launch command or carry a machine's choices into another session", () => {
  for (const repaint of [false, true]) {
    const d = popup("new-menu");
    const pi = { key: "pi", name: "Pi", installed: true, run: ["pi"] };
    d.view.agents = [pi];
    d.view.render();
    d.key("j");
    d.view.agents = [{ ...pi, run: ["pi", "--new"] }];
    if (repaint) {
      d.view.render();
    }
    d.key("enter");
    expect(d.calls).toEqual([]);
    d.space.id = "other";
    d.space.machine = "remote";
    if (repaint) {
      d.view.render();
    } else {
      d.key("1");
    }
    expect(d.calls).toEqual([["close", "new-menu"]]);
  }
});

test("context menu: repeats read the live index, arrows clamp, and Normal jumps are local", () => {
  const d = popup("menu");
  for (const key of ["down", "down", "down"]) {
    expect(d.key(key)).toBe(true);
  }
  expect(d.view.list.at).toBe(2);
  d.key("g");
  d.key("g", { is_held: true });
  expect(d.view.list.at).toBe(2);
  d.key("g");
  d.key("k");
  expect(d.view.list.at).toBe(0);
  d.key("j");
  d.key("enter");
  expect(d.calls).toEqual([
    ["close", "menu"],
    ["tab.new", { space: "s" }],
  ]);
  const plain = popup("menu", false);
  expect(plain.key("j")).toBe(false);
  expect(plain.key("down", { modifiers: { alt: true } })).toBe(false);
  expect(plain.view.list.at).toBe(0);
  plain.key("down");
  expect(plain.view.list.at).toBe(1);
});

test("popup mode stays in the last full bar while native focus enters and leaves inputs", () => {
  const p = popup("prompt");
  const bar = [24, "whistle-ui", "whistle-ui-mode"];
  expect(p.footer()).toEqual([...bar, "TYPE"]);
  p.action("nix-whistle.mode:whistle");
  expect(p.footer()).toEqual([...bar, "WHISTLE"]);
  p.key("i");
  expect(p.footer()).toEqual([...bar, "TYPE"]);
  for (const name of ["menu", "new-menu", "confirm", "sheet-side"] as const) {
    expect(popup(name).footer()).toEqual([...bar, "WHISTLE"]);
  }
  expect(popup("prompt", false).footer()[1]).not.toBe("whistle-ui");
});

test("client dialog strokes apply only to the focused popup and never consume plain typed text", () => {
  const keys = { down: ["d"], edit: ["q"], pick: ["f8"], cancel: ["f5"], "agent-1": ["b"] };
  const p = popup("prompt", true, "tab", undefined, keys);
  for (const key of ["d", "q", "j", "enter"]) {
    expect(p.key(key)).toBe(false);
  }
  p.action("nix-whistle.mode:whistle");
  p.key("i");
  expect(p.focus()).toBe("root");
  p.key("q", { is_held: true });
  expect(p.focus()).toBe("root");
  p.key("q");
  expect(p.focus()).toBe("input");
  p.edit("edited");
  p.action("nix-whistle.mode:whistle");
  p.key("j");
  expect(p.view.keys.field).toBe("name");
  p.key("d");
  expect(p.view.keys.field).toBe("pm-save");
  p.key("enter");
  p.key("f8", { is_held: true });
  expect(p.calls).toEqual([]);
  p.key("f8");
  expect(p.calls.at(-1)).toEqual(["command", { id: 1, name: "edited" }]);

  const menu = popup("new-menu", true, "tab", undefined, keys);
  menu.view.agents = [{ key: "pi", name: "Pi", installed: true, run: ["pi"] }];
  menu.view.render();
  menu.key("1");
  menu.key("b", { is_held: true });
  expect(menu.calls).toEqual([]);
  menu.key("b");
  expect(menu.calls.at(-1)).toEqual(["tab.new", { space: "s", argv: ["pi"] }]);
});

test("an invalid selection never falls back to the dialog's single command", () => {
  for (const change of [{ kind: "unknown" }, { anchor: -1 }, { cursor: 2 }, { cursor: 0.5 }]) {
    const batch = sessions();
    Object.assign(batch.selection, change);
    const dialog = popup("confirm", true, "tab", batch);
    expect(dialog.view.keys.field).toBe("no");
    dialog.key("enter");
    expect(dialog.calls).toEqual([["close", "confirm"]]);
  }
});

test("a late pointer click cannot activate the action that moved into its row", () => {
  const dialog = popup("sheet-side", true, "space");
  dialog.view.git = "linked";
  const old = dialog.view.render({}).get("menu-item-worktree-new");
  dialog.view.git = undefined;
  dialog.view.render({});
  dialog.view.git = "linked";
  old.handler("on_click")();
  expect(dialog.calls).toEqual([]);
});
