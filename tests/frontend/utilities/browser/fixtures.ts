import { expect } from "bun:test";
import type Browser from "../../../../defaults/addons/nix-browser/main.ts";
import { mountInstalled } from "../../fixtures/mount";

export const size = { width: 400, height: 500 };

export const origin = { x: 0, y: 0 };

export const modifiers = { control: false, alt: false, platform: false, function: false, shift: false };

export const click = {
  position: origin,
  local_position: { x: 30, y: 25 },
  bounds: { ...size, ...origin },
  modifiers,
  click_count: 1,
  button: "left" as const,
};

export const key = { key: "j", key_char: "j", keystroke: "j", modifiers };

export function harness(chrome = false, platform = "linux", storage = new Map<string, string>()) {
  const browser = { id: "browser", type: "block", content: { mod: "nix-browser" } };
  const stack = { type: "stack", active: "browser", children: [{ id: "files", type: "block" }, browser] };
  const root = { hidden: false, children: [stack] };
  const space = { active: true, id: "s", machine: null as string | null };
  const host = {
    checking: false,
    visible: true,
    platform,
    focus: "",
    back: 0,
    typing: false,
    browser: undefined as Record<string, Array<string>> | undefined,
  };
  const focused = { pane: "p", shown: null as string | null };
  const handoffs: Array<unknown> = [];
  const native: Array<Array<unknown>> = [];
  const listeners = new Map<string, (event: object, cx: unknown) => void>();
  const calls: Array<[string, Array<string>, object?]> = [];
  const writes: Array<[string, string]> = [];
  const state = { live: chrome, seq: 0, frame: 1, size, error: "", url: "http://localhost:3000/" };
  let value = "localhost:3000",
    wake: () => void,
    command: (name: string) => void,
    exit: (result: { code: number }) => void;
  const cx = {
    focus_handle: () => ({
      focus: () => {
        host.focus = "page";
      },
      is_focused: () => host.focus === "page",
    }),
    spawn: (fn: (context: unknown) => Promise<void>) => fn(cx),
    notify() {},
    stop_propagation() {},
    sleep: () =>
      new Promise<void>((resolve) => {
        wake = resolve;
      }),
  };
  const images: Array<string> = [];
  const el: object = new Proxy(
    {},
    {
      get: (_, method) =>
        method === "when"
          ? (condition: boolean, apply: (node: object) => object) => (condition ? apply(el) : el)
          : () => el,
    },
  );
  const launches: Array<string> = [];
  let saved: unknown;
  const choices = [
    { title: "Configured browser", detail: "Current profile" },
    { browser: "chrome", profile: "Profile 3", title: "Google Chrome", detail: "Work · Profile 3" },
  ];
  const globals = {
    openBrowser: (url: string) => launches.push(url),
    browserChoices: async () => choices,
    setShared(key: string, value: unknown) {
      expect(key).toBe("browser");
      saved = value;
    },
    ScrollHandle: { new: () => ({ scroll_to_item() {} }) },
    Scrollbar: { vertical: () => el },
    localStorage: {
      getItem: (key: string) => storage.get(key),
      setItem: (key: string, value: string) => storage.set(key, value),
      removeItem: (key: string) => storage.delete(key),
    },
    v_flex: () => el,
    h_flex: () => el,
    div: () => el,
    Input: { new: () => el },
    theme: () => ({}),
    image: (path: string) => {
      images.push(path);
      return el;
    },
    View: class {},
    props: () => ({ selectionField: "browser" }),
    nextCommand: () =>
      new Promise<string>((resolve) => {
        command = resolve;
      }),
    InputState: {
      new: () => ({
        on(name: string, handler: (event: object, cx: unknown) => void) {
          listeners.set(name, handler);
        },
        set_selected_range() {},
        value: () => value,
        set_value: (s: string) => {
          value = s;
        },
        focus: () => {
          host.focus = "address";
          listeners.get("focus")?.({}, cx);
        },
      }),
    },
    focused: () => focused,
    run: (command: string, args: object) => {
      if (command === "browser.open") {
        native.push([command, args]);
      }
      if (command === "nix-whistle.utility-input:browser") {
        host.typing = true;
      }
      if (command === "nix-whistle.utility-blur:browser") {
        host.typing = false;
      }
      if (command === "nix-whistle.field:panel") {
        host.back++;
      }
      if (command === "pane.focus" || command === "terminal.show") {
        host.focus = "pane";
        handoffs.push([command, args]);
      }
    },
    checking: () => host.checking,
    window: () => host,
    layout: () => root,
    spaces: () => [space],
    shared: (key: string) =>
      key === "browser"
        ? saved
        : key === "layout"
          ? "main"
          : {
              enabled: true,
              sticky: true,
              field: "browser",
              mode: "whistle",
              desktop: { browser: host.browser },
              utilityInput: host.typing ? "browser" : null,
            },
    appHome: () => "/synthetic",
    exec: (...args: [string, Array<string>, object?]) => {
      calls.push(args);
      return new Promise((resolve) => {
        exit = resolve;
      });
    },
    readTextFile: async () => JSON.stringify(state),
    writeTextFile: async (path: string, text: string, expected: string) => {
      expect(expected).toBe("");
      writes.push([path, text]);
    },
  };
  const view = mountInstalled<Browser, typeof cx>("addons/nix-browser/main.js", globals, {
    methods: ["init", "open", "navigate", "render"],
    override(id) {
      if (id === "./shared/input/field-outline.js") {
        return { fieldOutline: () => (el: unknown) => el };
      }
      if (id === "./shared/input/dialog-keys.js") {
        return { dialogOutline: (el: unknown) => el };
      }
    },
  });
  view.init({}, cx);
  view.size = size;
  return {
    view,
    cx,
    host,
    focused,
    native,
    saved: () => saved,
    launches,
    submit: () => listeners.get("submit")?.({}, cx),
    lifecycle: async (name: string) => {
      command(`native-${name}`);
      await Bun.sleep(0);
    },
    handoffs,
    stack,
    root,
    space,
    calls,
    writes,
    state,
    images,
    move: (key: string) => view.navigate(key, cx),
    command: async (name: string) => {
      command(`keynav-${name}`);
      await Bun.sleep(0);
    },
    wake: () => wake(),
    exit: (code: number) => exit({ code }),
  };
}

export function previewHarness(chrome = false) {
  const h = harness(chrome);
  h.move("last");
  h.move("pick");
  return h;
}
