import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";

// Run the actual views and bindings. Track keyboard ownership independently
// from DialogKeys.typing so a stale native input focus can't pass unnoticed.
function popup(name: "prompt" | "confirm" | "menu", managed = true, tab = "tab") {
  const calls: unknown[] = [];
  type Handler = (event: object, context: typeof cx) => void;
  const actions = new Map<string, Handler>();
  function action(name: string, event = {}) {
    const fn = actions.get(name);
    if (!fn) throw new Error(`Not bound: ${name}`);
    fn(event, cx);
  }
  let focus = "";
  let retry: () => void;
  let stopped = false;
  const cx = {
    notify() {},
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
  const input = {
    on: (id: string, fn: Handler) => actions.set(id, fn),
    focus() {
      focus = "input";
      action("focus");
    },
    value: () => "edited",
  };
  const element = () =>
    new Proxy(
      {},
      {
        get: (_, method, el) => (value: unknown, fn: Handler) => {
          if (method === "on_action") actions.set(String(value), fn);
          if (method === "on_key_down") actions.set("key", value as Handler);
          if (method === "when" && value) fn(el, cx);
          return el;
        },
      },
    );
  const host = {
    View: class {},
    div: element,
    h_flex: element,
    v_flex: element,
    svg: element,
    Input: { new: element },
    InputState: { new: () => input },
    dialogMode: () => ({}),
    renderDialogBadge: element,
    theme: () => ({}),
    shared: (key: string) => (key === "layout" ? "main" : { sticky: managed, enabled: true }),
    spaces: () => [],
    props: () => ({
      overlay: name,
      command: { name: "command", args: { id: 1 } },
      tab,
      target: { id: 1, space: "s" },
    }),
    keys: () => [],
    window: () => ({}),
    closeOverlay: (id: string) => calls.push(["close", id]),
    run: (id: string, args: object) => calls.push([id, args]),
  };
  const read = (path: string) =>
    readFileSync(new URL(`../defaults/${path}.js`, import.meta.url), "utf8").replace(/^import [^;]+;/gm, "");
  const source =
    read("shared/dialog-keys").replace(/^export /gm, "") +
    "\n" +
    read(`mods/${name}/main`).replace("export default class", "return class");
  const View = new Function(...Object.keys(host), source)(...Object.values(host));
  const view = new View();
  view.init({}, cx);
  view.render();
  return {
    calls,
    view,
    focus: () => focus,
    retry: () => retry(),
    action,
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
  for (const key of ["h", "j", "g", "g", "0", "$", "i", "enter"]) expect(p.key(key)).toBe(false);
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
  for (const extra of [{ is_held: true }, { modifiers: { shift: true } }, { modifiers: { control: true } }])
    p.key("i", extra);
  expect(p.focus()).toBe("root");
  p.key("i");
  expect(p.focus()).toBe("input");
  p.action("change");
  p.action("dialog.previous");
  expect(p.focus()).toBe("root");
  expect(p.view.keys.field).toBe("pm-save");
  p.key("enter");
  expect(p.calls).toEqual([
    ["close", "prompt"],
    ["command", { id: 1, name: "edited" }],
  ]);
});

test("prompt: native submit owns Enter; Escape, overlay.close and Cancel never submit", () => {
  const p = popup("prompt");
  p.action("change");
  p.key("enter");
  p.action("submit");
  expect(p.calls).toEqual([
    ["close", "prompt"],
    ["command", { id: 1, name: "edited" }],
  ]);
  for (const cancel of ["escape", "overlay.close", "enter"]) {
    const d = popup("prompt");
    if (cancel === "enter") d.action("dialog.next");
    if (cancel === "overlay.close") d.action(cancel);
    else d.key(cancel);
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
  for (const key of ["h", "h", "j", "k", "i"]) d.key(key);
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

test("popup lists: page size is opt-in and a live cursor clamps before another paint", () => {
  const p = popup("menu");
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
  d.view.at = 4;
  d.key("enter");
  expect(d.calls).toEqual([]);
  d.view.render();
  expect(d.view.at).toBe(2);
  d.key("g");
  d.key("g");
  d.key("enter");
  expect(d.calls).toEqual([
    ["close", "menu"],
    ["tab.rename", { id: 1 }],
  ]);
});

test("context menu: discovering a worktree never replaces the selected Close action", () => {
  for (const repaint of [false, true]) {
    const d = popup("menu", true, "space");
    d.key("j");
    d.view.git = "linked";
    if (repaint) d.view.render();
    d.key("enter");
    expect(d.calls).toEqual([
      ["close", "menu"],
      ["space.close", { id: 1 }],
    ]);
  }
});

test("context menu: repeats read the live index, arrows clamp, and Normal jumps are local", () => {
  const d = popup("menu");
  for (const key of ["down", "down", "down"]) expect(d.key(key)).toBe(true);
  expect(d.view.at).toBe(2);
  d.key("g");
  d.key("g", { is_held: true });
  expect(d.view.at).toBe(2);
  d.key("g");
  d.key("k");
  expect(d.view.at).toBe(0);
  d.key("j");
  d.key("enter");
  expect(d.calls).toEqual([
    ["close", "menu"],
    ["tab.new", { space: "s" }],
  ]);
  const plain = popup("menu", false);
  expect(plain.key("j")).toBe(false);
  expect(plain.key("down", { modifiers: { alt: true } })).toBe(false);
  expect(plain.view.at).toBe(0);
  plain.key("down");
  expect(plain.view.at).toBe(1);
});
