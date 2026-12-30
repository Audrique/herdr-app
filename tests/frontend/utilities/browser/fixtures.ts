import { expect } from "bun:test";
import type Browser from "../../../../defaults/addons/nix-browser/main.ts";
import { mountInstalled } from "../../fixtures/mount";

export function harness(platform = "linux", storage = new Map<string, string>()) {
  const browser = { id: "browser", type: "block", content: { mod: "nix-browser" } };
  const stack = { type: "stack", active: "browser", children: [{ id: "files", type: "block" }, browser] };
  const root = { hidden: false, children: [stack] };
  const space = { active: true, id: "s", machine: null as string | null };
  const host = {
    checking: false,
    visible: true,
    platform,
    focus: "",
    field: "browser",
    back: 0,
    typing: false,
    browser: undefined as Record<string, Array<string>> | undefined,
  };
  const focused = { pane: "p", shown: null as string | null };
  const handoffs: Array<unknown> = [];
  const native: Array<Array<unknown>> = [];
  const listeners = new Map<string, (event: object, cx: unknown) => void>();
  let value = "localhost:3000",
    command: (name: string) => void;
  const cx = {
    spawn: (fn: (context: unknown) => Promise<void>) => fn(cx),
    notify() {},
    stop_propagation() {},
  };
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
    editBrowserAddress: () => native.push(["edit"]),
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
      if (command === "nix-whistle.utility-blur:browser" || command === "nix-whistle.utility-release:browser") {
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
              field: host.field,
              mode: "whistle",
              desktop: { browser: host.browser },
              utilityInput: host.typing ? "browser" : null,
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
    move: (key: string) => view.navigate(key, cx),
    command: async (name: string) => {
      command(name);
      await Bun.sleep(0);
    },
  };
}
