import { withOptions } from "./view-fixture";
import { frontend } from "./frontend";
import { expect, test } from "bun:test";

// Run the shipped view and DialogKeys together; only the GPUI builder and host are stubbed.
const source = ["shared/selection.ts", "shared/dialog-keys.ts", "frame/history/main.ts"]
  .map(frontend)
  .join("\n")
  .replaceAll(/^import [^;]+;/gm, "")
  .replaceAll(/^export (default )?/gm, "");

const closed = [
  { id: 8, label: "Split", folder: "/work/app", count: 2 },
  { id: 3, label: "Shell", folder: "/work/docs", count: 1 },
];
const rows = [
  { id: 9, title: "Rename", enabled: true, action: "Undo" },
  { id: 8, title: "Kill", enabled: false, action: "Unavailable" },
  { id: 7, title: "Move", enabled: true, action: "Undo" },
];

function dialog(props: object, managed = false) {
  const calls: Array<unknown> = [];
  const scrolls: Array<number> = [];
  const cx = { focus_handle: () => ({ focus() {} }), notify() {}, stop_propagation() {} };
  type Handler = (event: object, context: typeof cx) => void;
  const actions = new Map<string, Handler>();
  const clicks = new Map<string, Handler>();
  const text: Array<string> = [];
  function element() {
    let id: string;
    const el: object = new Proxy(
      {},
      {
        get(_, method) {
          if (method === "id") {
            return (value: string) => {
              id = value;
              return el;
            };
          }
          if (method === "when") {
            return (on: boolean, apply: (node: object) => object) => (on ? apply(el) : el);
          }
          if (method === "child") {
            return (value: unknown) => {
              if (typeof value === "string") {
                text.push(value);
              }
              return el;
            };
          }
          if (method === "on_click") {
            return (fn: Handler) => {
              clicks.set(id, fn);
              return el;
            };
          }
          if (method === "on_action") {
            return (name: string, fn: Handler) => {
              actions.set(name, fn);
              return el;
            };
          }
          if (method === "on_key_down") {
            return (fn: Handler) => {
              actions.set("key", fn);
              return el;
            };
          }
          return () => el;
        },
      },
    );
    return el;
  }
  const host = {
    View: class {},
    div: element,
    h_flex: element,
    v_flex: element,
    ScrollHandle: { new: () => ({ scroll_to_item: (index: number) => scrolls.push(index) }) },
    shared: (key: string) => (key === "layout" ? "main" : { sticky: managed, enabled: managed }),
    dialogMode: () => ({}),
    renderBar: element,
    props: () => ({ overlay: "history", ...props }),
    theme: () => ({}),
    closeOverlay: (id: string) => calls.push(["close", id]),
    run: (name: string, args: object) => calls.push([name, args]),
  };
  const bindings = withOptions(host);
  const History = new Function(...Object.keys(bindings), `${source}\nreturn History;`)(...Object.values(bindings));
  const view = new History();
  view.init({}, cx);
  function render() {
    text.length = 0;
    actions.clear();
    clicks.clear();
    view.render();
  }
  render();
  return {
    calls,
    clicks,
    text,
    scrolls,
    key(...keys: Array<string>) {
      for (const key of keys) {
        const handler = actions.get(key.startsWith("dialog.") ? key : "key");
        if (!handler) {
          throw new Error(`Missing handler for ${key}`);
        }
        handler({ key }, cx);
        render();
      }
    },
    click(id: string) {
      const handler = clicks.get(id);
      if (!handler) {
        throw new Error(`Missing button ${id}`);
      }
      handler({}, cx);
      render();
    },
  };
}

test("Recent actions skips unavailable rows and retains the undo target across tabs", () => {
  const d = dialog({ rows, closed });
  expect(d.clicks.has("action-8")).toBe(false);
  d.key("down", "dialog.next", "right", "dialog.previous");
  expect(d.scrolls[0]).toBe(2);
  expect(d.text).toContain("Enter  Undo · Move");
  d.key("enter");
  expect(d.calls).toEqual([
    ["close", "history"],
    ["app.undo", { entry: 7 }],
  ]);
});

test("Tab opens newest first; Enter reopens fresh shells without picking an agent", () => {
  const d = dialog({ closed });
  d.key("tab");
  expect(d.text.indexOf("Split")).toBeLessThan(d.text.indexOf("Shell"));
  expect(d.text).toContain("2 panes · /work/app");
  expect(d.text.join(" ")).toContain("Fresh shells, no command replay");
  d.key("enter");
  expect(d.calls).toEqual([
    ["close", "history"],
    ["app.reopen", { entry: 8 }],
  ]);
});

test("Recently Closed supports managed navigation and resets to Reopen on row or tab changes", () => {
  const d = dialog({ closed, recentlyClosed: true }, true);
  d.key("l", "j", "l", "l", "dialog.previous", "dialog.next", "enter");
  expect(d.calls).toEqual([
    ["close", "history"],
    ["app.reopen", { entry: 3 }],
  ]);
});

test("only single panes offer explicit Pi and Codex conversation pickers", () => {
  const split = dialog({ closed: closed.slice(0, 1), recentlyClosed: true });
  expect(split.text).not.toContain("Pi…");
  expect(split.text).not.toContain("Codex…");
  split.key("right", "enter");
  expect(split.calls).toEqual([
    ["close", "history"],
    ["app.forget_closed", { entry: 8 }],
  ]);

  const pi = dialog({ closed, recentlyClosed: true });
  pi.key("right", "down", "right", "enter");
  expect(pi.calls).toEqual([
    ["close", "history"],
    ["app.reopen", { entry: 3, agent: "pi" }],
  ]);

  const codex = dialog({ closed });
  codex.click("tab-closed");
  codex.click("closed-3-2");
  expect(codex.calls).toEqual([
    ["close", "history"],
    ["app.reopen", { entry: 3, agent: "codex" }],
  ]);
});

test("missing closed data still allows switching and closing without dispatch", () => {
  const d = dialog({ rows });
  d.click("tab-closed");
  expect(d.text).toContain("No recently closed layouts.");
  d.key("down", "right", "enter");
  expect(d.calls).toEqual([["close", "history"]]);
});

test("h and l cross History pages at their shared edge and still move between row actions", () => {
  const d = dialog({ rows, closed }, true);
  d.key("l", "l", "h", "h", "l", "enter");
  expect(d.calls).toEqual([
    ["close", "history"],
    ["app.reopen", { entry: 8 }],
  ]);
});
