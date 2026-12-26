import { frontend } from "./frontend";
import { afterAll, expect, test } from "bun:test";
import { randomBytes } from "node:crypto";
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  readlinkSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  address,
  keyEvent,
  pointer,
  readPreviewState,
  sessionKey,
  shown,
  viewport,
} from "../defaults/addons/nix-browser/panel.ts";
import type Browser from "../defaults/addons/nix-browser/main.ts";
import { mountView, withOptions } from "./view-fixture";
import assert from "node:assert/strict";
import { isObject, readBatch, readMessage, resultFor } from "../defaults/addons/nix-browser/protocol.mts";
import { keyLabel, keyName } from "../defaults/addons/nix-whistle/keynames.ts";

const size = { width: 400, height: 500 };
const origin = { x: 0, y: 0 };
const modifiers = { control: false, alt: false, platform: false, function: false, shift: false };
const click = {
  position: origin,
  local_position: { x: 30, y: 25 },
  bounds: { ...size, ...origin },
  modifiers,
  click_count: 1,
  button: "left" as const,
};
const key = { key: "j", key_char: "j", keystroke: "j", modifiers };

test("a mailbox acknowledges only valid preview states, bounded inputs and frame sizes", () => {
  const empty = { live: false, seq: 0, frame: 0, url: "", error: "" };
  expect(readPreviewState(JSON.stringify(empty))).toEqual(empty);
  for (const patch of [{ frame: 1 }, { seq: -1 }, { frame: 1, size: { width: 2000, height: 1 } }, { live: "yes" }]) {
    expect(() => readPreviewState(JSON.stringify({ ...empty, ...patch }))).toThrow();
  }
  const action = { action: "open", data: "https://site.test" } as const;
  const batch = { seq: 1, size, events: [action] };
  expect(readBatch(JSON.stringify(batch))).toEqual(batch);
  for (const events of [[{}], [{ action: "open", data: 42 }], Array.from({ length: 129 }, () => action)]) {
    expect(() => readBatch(JSON.stringify({ ...batch, events }))).toThrow();
  }
});

test("DevTools ignores unrelated events and rejects malformed frames, history and target IDs", () => {
  expect(readMessage('{"method":"Runtime.consoleAPICalled"}')).toBeUndefined();
  expect(() => readMessage('{"method":"Page.screencastFrame","params":{"sessionId":1}}')).toThrow();
  expect(readMessage('{"method":"Page.loadEventFired","sessionId":"own"}')).toMatchObject({
    sessionId: "own",
    event: { method: "Page.loadEventFired" },
  });
  expect(resultFor("Target.createTarget", { targetId: "own" })).toEqual({ targetId: "own" });
  expect(() => resultFor("Target.createTarget", { targetId: 12 })).toThrow();
  expect(() => resultFor("Page.getNavigationHistory", { currentIndex: 0, entries: [{ id: 1 }] })).toThrow();
});

test("addresses default to HTTPS for DNS names, HTTP and an explicit port for loopback", () => {
  expect(address("github.com")).toBe("https://github.com");
  expect(address(" HTTP://Demo.Test/Case?x=1#y ")).toBe("http://demo.test/Case?x=1#y");
  expect(address("cdn.example.test:443?q=@")).toBe("https://cdn.example.test:443?q=@");
  expect(address(" LOCALHOST:3000/Case?x=1 ")).toBe("http://localhost:3000/Case?x=1");
  expect(address("https://[::1]:444/#preview")).toBe("https://[::1]:444/#preview");
  expect(address("127.0.0.1:80")).toBe("http://127.0.0.1:80");
  for (const value of [
    "",
    "localhost",
    "localhost:0",
    "127.0.0.1:65536",
    "localhost:0001",
    "127.1:3000",
    "https://127.0.0.1/",
    "[::ffff:7f00:1]:80",
    "2130706433:80",
    "0x7f.0.0.1",
    "http://10.0.0.1/",
    "printer.local",
    "a.localhost",
    "site.home.arpa",
    "https://a.internal",
    "a..test",
    "//example.test/",
    "example.test:65536",
    "example.test:22",
    "example.test/u rl",
    "https://@example.test",
    "user:pass@example.test",
    String.raw`https://example.test\@other.test`,
    "data:text/html,test",
    "ftp://example.test",
    "file:///x",
    "javascript:alert(1)",
    "http://user@localhost:80",
    "localhost:80@other",
    String.raw`localhost:80\@other`,
    "localhost:80/a\nb",
    `localhost:80/${"a".repeat(4096)}`,
  ]) {
    expect(address(value)).toBeUndefined();
  }
});

test("only web origins share a session key; loopback is pinned by scheme, host and port", () => {
  expect(sessionKey("https://example.test")).toBe("web");
  expect(sessionKey("http://other.test:80/path")).toBe("web");
  expect(sessionKey("https://localhost.example.test/path")).toBe("web");
  for (const origin of ["http://localhost:3000", "https://localhost:3000", "http://127.0.0.1:80", "http://[::1]:443"]) {
    expect(sessionKey(`${origin}/path?q=a#b`)).toBe(origin);
    expect(sessionKey(`${origin}?q=a`)).toBe(origin);
  }
});

test("pointer respects letterboxing, scroll direction and maximum viewport; normal keys reach Chromium", () => {
  expect(viewport({ width: 2560, height: 1500 })).toEqual({ width: 1280, height: 750 });
  const move = { ...click, bounds: { ...origin, width: 1000, height: 1000 }, local_position: { x: 200, y: 100 } };
  expect(pointer("mousePressed", move, size)).toMatchObject({ x: 50, y: 50, button: "left", buttons: 1 });
  expect(pointer("mouseWheel", { ...move, touch_phase: "moved", delta: { x: 0, y: -40 } }, size)).toMatchObject({
    deltaY: 20,
  });
  expect(keyEvent(key, false)).toMatchObject({ code: "KeyJ", text: "j", type: "keyDown" });
  expect(keyEvent(key, true)).toMatchObject({ text: "", type: "keyUp" });
  expect(
    keyEvent({ key: "left", keystroke: "shift-left", modifiers: { ...modifiers, shift: true } }, false),
  ).toMatchObject({
    key: "ArrowLeft",
    modifiers: 8,
  });
});

// Evaluate the actual View with in-memory host boundaries. No desktop, home,
// command, timer or Core access in the default Bun suite.
function harness(chrome = false, platform = "linux", storage = new Map<string, string>()) {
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
  const globals = {
    address,
    keyEvent,
    pointer,
    readPreviewState,
    sessionKey,
    shown,
    viewport,
    keyName,
    keyLabel,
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
    managed: () => true,
    nextCommand: () =>
      new Promise<string>((resolve) => {
        command = resolve;
      }),
    fieldOutline: () => (el: unknown) => el,
    dialogOutline: (el: unknown) => el,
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
      key === "layout"
        ? "main"
        : {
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
  const source = ["shared/utility.ts", "addons/nix-browser/main.ts"]
    .map(frontend)
    .join("\n")
    .replaceAll(/^import [^;]+;/gm, "")
    .replace("export class Utility", "class Utility")
    .replace("export default class", "return class");
  const view = mountView<Browser, typeof cx>(source, withOptions(globals), "init", "open", "navigate", "render");
  view.init({}, cx);
  view.size = size;
  return {
    view,
    cx,
    host,
    focused,
    native,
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

test("native browsing launches only on activation and never hands the preview address or events to the host", async () => {
  const storage = new Map<string, string>();
  const h = harness(true, "linux", storage);
  h.view.render();
  h.move("down");
  expect(h.view.selected).toBe("persistent");
  expect(h.native).toEqual([]);
  h.move("pick");
  expect(h.native).toEqual([["browser.open", undefined]]);
  await h.lifecycle("shown");
  await h.lifecycle("focus");
  expect(h.host.typing).toBe(true);
  h.view.open(h.cx);
  await h.command("type");
  expect(h.calls).toEqual([]);
  expect(h.writes).toEqual([]);
  expect(h.native).toHaveLength(1);
  await h.lifecycle("blur");
  expect(h.host.typing).toBe(false);
  await h.command("type");
  expect(h.native).toHaveLength(2);
  await h.lifecycle("closed");
  expect([...storage]).toEqual([["launchMode", "persistent"]]);
  const restored = harness(false, "linux", storage);
  restored.view.render();
  expect(restored.view.selected).toBe("persistent");
  expect(restored.native).toEqual([]);
  restored.move("up");
  restored.move("right");
  restored.move("pick");
  expect(storage.size).toBe(0);
  expect(restored.calls).toHaveLength(1);
});

for (const platform of ["macos", "windows"]) {
  test(`${platform} offers only explicit native browsing and hidden, checked or remote panels do not launch`, () => {
    const h = harness(false, platform);
    h.view.render();
    expect(h.native).toEqual([]);
    h.view.open(h.cx);
    expect(h.calls).toEqual([]);
    h.move("pick");
    expect(h.native).toHaveLength(1);
    h.host.checking = true;
    h.move("type");
    h.host.checking = false;
    h.root.hidden = true;
    h.view.persistent();
    h.root.hidden = false;
    h.space.machine = "remote";
    h.view.persistent();
    h.space.machine = null;
    h.host.platform = "unsupported";
    h.view.persistent();
    expect(h.native).toHaveLength(1);
  });
}

test("Whistle selects controls without editing; checks, hidden copies and remote spaces never launch", () => {
  const h = harness();
  h.view.render();
  expect(h.view.selected).toBe("address");
  h.move("right");
  h.move("right");
  h.move("up");
  h.move("down");
  h.move("type");
  expect(h.view.selected).toBe("go");
  expect(h.host.typing).toBe(false);
  h.move("left");
  h.move("pick");
  expect(h.host).toMatchObject({ focus: "address", typing: true });
  for (const disabled of [
    { checking: true },
    { checking: false, visible: false },
    { visible: true, platform: "windows" },
  ]) {
    Object.assign(h.host, disabled);
    h.view.open(h.cx);
  }
  h.host.platform = "linux";
  h.stack.active = "files";
  h.view.open(h.cx);
  h.stack.active = "browser";
  h.root.hidden = true;
  h.view.open(h.cx);
  h.root.hidden = false;
  h.space.machine = "remote";
  h.view.open(h.cx);
  expect(h.calls).toHaveLength(0);
  expect(h.writes).toHaveLength(0);
});

test("Browser Normal scrolls the loaded page and reserves TYPE for the page and address", async () => {
  const h = harness();
  h.move("page-down");
  h.move("right");
  h.move("pick");
  await Bun.sleep(0);
  h.view.leave(h.cx);
  const session = h.view.session;
  assert.ok(session);
  h.move("page-down");
  h.move("page-up");
  expect(session.events).toEqual(
    [250, -250].map((deltaY) => ({
      action: "mouse",
      data: { type: "mouseWheel", x: 200, y: 250, deltaX: 0, deltaY, modifiers: 0 },
    })),
  );
  h.move("up");
  for (const id of ["reload", "forward", "back"]) {
    h.move("left");
    h.move("type");
    expect(h.view.selected).toBe(id);
    expect(h.host.typing).toBe(false);
  }
  h.move("pick");
  expect(session.events.at(-1)?.action).toBe("back");
  h.move("last");
  h.move("type");
  expect(h.host).toMatchObject({ focus: "page", typing: true });
  h.view.close();
});

test("a pending native focus transfer cannot capture Escape after leaving Browser TYPE", async () => {
  const h = harness();
  h.view.open(h.cx);
  await Bun.sleep(0);
  expect(h.host).toMatchObject({ focus: "page", typing: true });
  h.view.leave(h.cx);
  expect(h.handoffs).toEqual([["pane.focus", { pane: "p" }]]);

  // The host queues pane.focus. The next poll can still see the old page focus.
  h.host.focus = "page";
  h.wake();
  await Bun.sleep(0);
  await h.command("cancel");
  expect(h.host).toMatchObject({ back: 1, typing: false });

  // Once focus has transferred, a dialog restoring page focus must work normally.
  h.host.focus = "pane";
  h.wake();
  await Bun.sleep(0);
  h.host.focus = "page";
  h.wake();
  await Bun.sleep(0);
  expect(h.host.typing).toBe(true);

  // Re-entering explicitly also works before the next poll.
  h.view.leave(h.cx);
  h.move("type");
  expect(h.host).toMatchObject({ focus: "page", typing: true });
  h.wake();
  await Bun.sleep(0);
  expect(h.host.typing).toBe(true);
  h.view.close();
});

test("explicit Go reuses web history but never the same session for localhost", async () => {
  const h = harness();
  h.view.input.set_value("github.com");
  h.view.open(h.cx);
  await Bun.sleep(0);
  expect(h.writes[0][1]).toContain("https://github.com");
  const session = h.view.session;
  assert.ok(session);
  h.view.input.set_value("example.com");
  h.view.open(h.cx);
  expect(h.calls).toHaveLength(1);
  expect(session.events.at(-1)).toEqual({ action: "open", data: "https://example.com" });
  h.view.input.set_value("localhost:3000");
  h.view.open(h.cx);
  expect(h.calls).toHaveLength(2);
  expect(h.writes).toContainEqual([`${session.dir}/stop`, "1"]);
  h.view.close();
});

test("ordinary Go uses the live session for web navigation but never for local previews", async () => {
  const h = harness(true);
  h.move("right");
  h.move("right");
  expect(h.view.selected).toBe("go");
  expect(h.calls).toHaveLength(0);
  h.view.input.set_value("site.test/inbox");
  h.state.url = "https://site.test/inbox";
  h.move("pick");
  await Bun.sleep(0);
  expect(h.calls[0][1].at(-1)).toBe("web");
  expect(h.view.session?.live).toBe(true);
  expect(JSON.stringify(h.calls)).not.toContain("inbox");
  expect(h.writes[0][1]).toContain("https://site.test/inbox");
  h.view.input.set_value("another.test");
  h.view.open(h.cx);
  expect(h.view.session?.events).toEqual([{ action: "open", data: "https://another.test" }]);
  expect(h.calls).toHaveLength(1);
  h.space.id = "another";
  h.wake();
  await Bun.sleep(0);
  expect(h.view.session).toBeNull();
  expect(h.view.input.value()).toBe("");
  expect(h.writes.at(-1)?.[0]).toEndWith("/stop");
  h.view.input.set_value("localhost:3000");
  h.view.open(h.cx);
  expect(h.calls[1][1].at(-1)).toBe("local");
  h.view.close();
});

test("successive frames keep the previous image underneath and never reuse a watched or cached path", async () => {
  const h = harness();
  h.view.open(h.cx);
  await Bun.sleep(0);
  const mailbox = `.nix-browser-${h.view.session?.id}`;
  // Cross the old six-slot wrap, then skip a frame between polls.
  let previous = 1;
  for (const frame of [2, 3, 4, 5, 6, 7, 9]) {
    h.state.frame = frame;
    h.wake();
    await Bun.sleep(0);
    h.images.length = 0;
    h.view.render();
    expect(h.images).toEqual([`${mailbox}/${previous}.jpg`, `${mailbox}/${frame}.jpg`]);
    previous = frame;
  }
  h.view.close();
});

test("switch and close retire only their mailbox; Ctrl+Space restores Browser Normal before the frame", async () => {
  const h = harness();
  h.view.open(h.cx);
  await Bun.sleep(0);
  expect(h.calls).toHaveLength(1);
  expect(JSON.stringify(h.calls)).not.toContain("localhost");
  expect(h.writes[0][1]).toContain("http://localhost:3000");
  const session = h.view.session;
  assert.ok(session);
  h.view.key(key, h.cx, false);
  h.focused.shown = "machine/helper";
  h.view.key({ key: "space", modifiers: { ...modifiers, control: true }, keystroke: "ctrl-space" }, h.cx, false);
  expect(h.handoffs).toEqual([["terminal.show", { pane: "p", terminal: "machine/helper" }]]);
  expect(session.events).toHaveLength(1);
  expect(session.events[0]).toMatchObject({ action: "key", data: { text: "j" } });
  expect(h.host).toMatchObject({ back: 0, focus: "pane", typing: false });
  expect(h.view.selected).toBe("page");
  h.move("up");
  expect(h.view.selected).toBe("address");
  h.move("down");
  expect(h.view.selected).toBe("page");
  h.move("cancel");
  expect(h.host.back).toBe(1);
  h.view.render();
  expect(h.images).toEqual([`.nix-browser-${session.id}/1.jpg`]);
  h.images.length = 0;
  h.space.id = "another";
  h.view.render();
  expect(h.images).toHaveLength(0);
  h.move("type");
  h.view.mouse("mousePressed", click, h.cx);
  expect(h.host).toMatchObject({ focus: "pane", typing: false });
  h.wake();
  await Bun.sleep(0);
  expect(h.view.session).toBeNull();
  expect(h.writes.at(-1)).toEqual([`${session.dir}/stop`, "1"]);
  h.view.input.set_value("localhost:4000");
  h.view.open(h.cx);
  const second = h.view.session;
  assert.ok(second);
  expect(second.dir).not.toBe(session.dir);
  h.view.close();
  expect(h.writes.at(-1)).toEqual([`${second.dir}/stop`, "1"]);
});

test("Preview follows the live browser map without eating page keys or repeating actions", async () => {
  const h = harness();
  h.view.open(h.cx);
  await Bun.sleep(0);
  const session = h.view.session;
  assert.ok(session);
  const press = (key: string, up = false, held = false) =>
    h.view.key({ key, keystroke: key, modifiers, is_held: held }, h.cx, up);
  h.host.browser = { address: ["f6"], leave: ["f7"], reload: ["f8", "f9"], back: ["f10"], forward: ["f11"] };
  press("f8");
  press("f8", true);
  press("f8", false, true);
  press("f9");
  press("f10");
  press("f11");
  expect(session.events.map((event) => event.action)).toEqual(["reload", "reload", "back", "forward"]);
  press("escape"); // disabled by the user
  press("enter");
  expect(h.host).toMatchObject({ focus: "page", typing: true });
  expect(
    session.events.slice(-2).map((event) => event.action === "key" && "key" in event.data && event.data.key),
  ).toEqual(["Escape", "Enter"]);
  press("f6");
  expect(h.host.focus).toBe("address");
  h.view.focusPage();
  press("f7");
  expect(h.host).toMatchObject({ focus: "pane", typing: false });
  h.host.browser = { cancel: ["f5"] };
  h.view.focusPage();
  press("f5");
  expect(h.host).toMatchObject({ focus: "pane", typing: false });
  h.view.close();
});

test("missing local runtime is actionable and does not retry", async () => {
  const h = harness();
  h.view.open(h.cx);
  h.exit(127);
  await Bun.sleep(0);
  expect(h.view.warning).toContain("Node.js 22+");
  expect(h.view.warning).toContain("google-chrome");
  expect(h.view.session).toBeNull();
  expect(h.calls).toHaveLength(1);
});

// Explicit opt-in only: exercise the private CDP pipe using synthetic pages,
// no app, display, user profile, agent, or inherited browser environment.
let dir: string;
if (process.env.HERDR_BROWSER_SMOKE === "1") {
  dir = mkdtempSync(join(tmpdir(), "browser-mod-"));
  afterAll(() => rmSync(dir, { recursive: true, force: true }));
  for (const name of ["chrome", "protocol", "preview"]) {
    writeFileSync(join(dir, `${name}.mjs`), frontend(`addons/nix-browser/${name}.mts`));
  }
}

function helper(preload = "", profile?: string, mode = "web") {
  const home = mkdtempSync(join(tmpdir(), "browser-test-"));
  const id = randomBytes(12).toString("hex");
  const box = join(home, `.nix-browser-${id}`);
  mkdirSync(join(home, "mods", "unrelated"), { recursive: true });
  const args = preload ? ["--import", `data:text/javascript,${encodeURIComponent(preload)}`] : [];
  if (profile) {
    writeFileSync(join(home, "settings.json"), JSON.stringify({ browser_use_chrome: true }));
  }
  const child = Bun.spawn(["node", ...args, join(dir, "preview.mjs"), home, id, mode], {
    env: { PATH: process.env.PATH, HOME: home, TMPDIR: home, CHROME_USER_DATA_DIR: profile },
    cwd: home,
    stdin: "ignore",
    stdout: "ignore",
    stderr: "ignore",
  });
  let seq = 0;
  let renew = 0;
  async function wait(ok: (s: ReturnType<typeof readPreviewState>) => boolean) {
    const deadline = Date.now() + 45_000;
    while (Date.now() < deadline) {
      if (child.exitCode !== null) {
        throw new Error(`Helper exited with code ${child.exitCode}`);
      }
      if (existsSync(join(box, "state"))) {
        const s = readPreviewState(readFileSync(join(box, "state"), "utf8"));
        if (s.seq === seq && ok(s)) {
          return s;
        }
        // Match the visible  Renew only an acknowledged batch, so
        // a slow startup cannot overwrite pending keystrokes or clicks.
        if (seq && s.seq === seq && Date.now() >= renew) {
          send();
        }
      }
      await Bun.sleep(25);
    }
    throw new Error(`Timed out at batch ${seq}: ${readFileSync(join(box, "state"), "utf8")}`);
  }
  function send(...events: Array<unknown>) {
    renew = Date.now() + 1000;
    writeFileSync(join(box, "input"), `${JSON.stringify({ seq: ++seq, size, events })}\n`);
  }
  async function close(code = 0) {
    try {
      if (!code && child.exitCode === null) {
        writeFileSync(join(box, "stop"), "1");
      }
      expect(await child.exited).toBe(code);
      expect(readdirSync(home).sort()).toEqual(profile ? ["mods", "settings.json"] : ["mods"]);
      expect(readdirSync(join(home, "mods"))).toEqual(["unrelated"]);
    } finally {
      if (child.exitCode === null) {
        child.kill();
      }
      await child.exited;
      rmSync(home, { recursive: true, force: true });
    }
  }
  return { box, send, wait, close };
}

test.if(process.env.HERDR_BROWSER_SMOKE === "1")(
  "live Chrome skips local previews, rejects unsafe URLs and never retries a denial",
  async () => {
    const profile = mkdtempSync(join(tmpdir(), "chrome-endpoint-"));
    const requests: Array<string> = [];
    const denied = Bun.serve({
      hostname: "127.0.0.1",
      port: 0,
      fetch(req): Response {
        requests.push(new URL(req.url).pathname);
        return new Response(null, { status: 403 });
      },
    });
    try {
      const local = helper("", profile, "local");
      expect((await local.wait(() => true)).live).toBe(false);
      await local.close();
      writeFileSync(join(profile, "DevToolsActivePort"), "9222\n//example.test");
      for (const [url, code] of [
        ["https://user@site.test/", 7],
        ["http://localhost:3000/", 7],
        ["https://site.test", 5],
      ] as const) {
        const h = helper("", profile);
        await h.wait(() => true);
        h.send({ action: "open", data: url });
        await h.close(code);
      }
      writeFileSync(join(profile, "DevToolsActivePort"), `${denied.port}\n/devtools/browser`);
      const h = helper("", profile);
      await h.wait(() => true);
      h.send({ action: "open", data: "https://site.test" });
      await h.close(5);
      expect(requests).toEqual(["/devtools/browser"]);
    } finally {
      await denied.stop(true);
      rmSync(profile, { recursive: true, force: true });
    }
  },
  45_000,
);

test.if(process.env.HERDR_BROWSER_SMOKE === "1")(
  "a new tab shares synthetic profile state and cleanup leaves the original Chrome tab alive",
  async () => {
    const home = mkdtempSync(join(tmpdir(), "chrome-live-"));
    const profile = join(home, "profile");
    const env = {
      PATH: process.env.PATH,
      HOME: home,
      TMPDIR: home,
      XDG_RUNTIME_DIR: home,
      FONTCONFIG_FILE: "/etc/fonts/fonts.conf",
    };
    const certificate = Bun.spawnSync(
      [
        "openssl",
        "req",
        "-x509",
        "-newkey",
        "rsa:2048",
        "-nodes",
        "-days",
        "1",
        "-subj",
        "/CN=site.test",
        "-keyout",
        "key",
        "-out",
        "cert",
      ],
      { cwd: home, env },
    );
    expect(certificate.exitCode).toBe(0);
    let seeded = false;
    const site = Bun.serve({
      hostname: "127.0.0.1",
      port: 0,
      tls: { key: Bun.file(join(home, "key")), cert: Bun.file(join(home, "cert")) },
      fetch(req): Response {
        const path = new URL(req.url).pathname;
        if (path === "/ready") {
          seeded = true;
        }
        if (path === "/leave") {
          return Response.redirect("https://outside.test/", 302);
        }
        return new Response(
          path === "/seed"
            ? `<script>localStorage.marker='shared';fetch('/ready')</script>`
            : `<body><input style="width:200px;height:80px" oninput="location.hash=this.value"><script>location.hash=localStorage.marker</script>`,
          { headers: { "content-type": "text/html" } },
        );
      },
    });
    // Disposable test Chrome has no approval UI. Substitute its unique test
    // endpoint only in this test process, never in the shipped connector.
    const chrome = Bun.spawn(
      [
        "google-chrome",
        "--headless=new",
        `--user-data-dir=${profile}`,
        "--remote-debugging-port=0",
        "--no-first-run",
        "--disable-background-networking",
        "--disable-gpu",
        "--ignore-certificate-errors",
        "--no-proxy-server",
        `--host-resolver-rules=MAP *.test 127.0.0.1:${site.port}, MAP * ~NOTFOUND`,
        "https://site.test/seed",
      ],
      { env, cwd: home, stdout: "ignore", stderr: "ignore" },
    );
    try {
      const deadline = Date.now() + 45_000;
      while (Date.now() < deadline && !seeded) {
        await Bun.sleep(25);
      }
      expect(seeded).toBe(true);
      const [port, path] = readFileSync(join(profile, "DevToolsActivePort"), "utf8").split("\n");
      const preload = `globalThis.WebSocket = class extends WebSocket { constructor(url) {
        if(url !== 'ws://127.0.0.1:${port}/devtools/browser') throw Error('unexpected connection');
        super(${JSON.stringify(`ws://127.0.0.1:${port}${path}`)});
      } };`;
      const h = helper(preload, profile);
      let ram: string;
      try {
        await h.wait(() => true);
        ram = readlinkSync(h.box);
        expect(ram).toStartWith("/dev/shm/herdr-browser-");
        expect(statSync(ram).mode & 0o777).toBe(0o700);
        h.send({ action: "open", data: "https://site.test/page" });
        const first = await h.wait((s) => s.frame > 0 && s.url.endsWith("#shared"));
        expect(readFileSync(join(ram, `${first.frame}.jpg`)).readUInt16BE()).toBe(0xff_d8);
        h.send(
          ...["mousePressed", "mouseReleased"].map((type) => ({
            action: "mouse",
            data: pointer(type, click, size),
          })),
          { action: "key", data: keyEvent(key, false) },
        );
        await h.wait((s) => s.url.endsWith("#j"));
        h.send({ action: "open", data: "https://site.test/leave" });
        await h.wait((s) => s.live && s.url.startsWith("https://outside.test/"));
      } finally {
        await h.close();
      }
      expect(existsSync(ram)).toBe(false);
      const pages = async () => {
        const tabs = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
        assert.ok(Array.isArray(tabs));
        return tabs.flatMap((t: unknown) =>
          isObject(t) && t.type === "page" && typeof t.url === "string" ? [t.url] : [],
        );
      };
      for (let i = 0; i < 80 && (await pages()).length > 1; i++) {
        await Bun.sleep(25);
      }
      expect(await pages()).toEqual(["https://site.test/seed"]);
    } finally {
      chrome.kill();
      await chrome.exited;
      await site.stop(true);
      rmSync(home, { recursive: true, force: true, maxRetries: 3 });
    }
  },
  120_000,
);

test.if(process.env.HERDR_BROWSER_SMOKE === "1")(
  "disposable headless helper paints, interacts, navigates and cleans up",
  async () => {
    let loads = 0,
      escaped = 0;
    const other = Bun.serve({
      hostname: "127.0.0.1",
      port: 0,
      fetch() {
        escaped++;
        return new Response("other");
      },
    });
    const server = Bun.serve({
      hostname: "127.0.0.1",
      port: 0,
      fetch(req): Response {
        const path = new URL(req.url).pathname;
        if (path === "/next") {
          loads++;
        }
        if (path === "/animate") {
          return new Response(
            "<style>body{animation:fade 1s infinite alternate}@keyframes fade{to{background:#123}}</style>",
            {
              headers: { "Content-Type": "text/html" },
            },
          );
        }
        return new Response(
          `<body style="height:2000px"><input style="width:180px;height:60px" oninput="location.hash=this.value">
      <img src="${other.url}"><img src="http://localhost:${other.port}/"><script>onscroll=()=>location.hash='scrolled'</script>`,
          { headers: { "Content-Type": "text/html" } },
        );
      },
    });
    const { box, send, wait, close } = helper();
    try {
      const url = server.url.href.replace("127.0.0.1", "localhost");
      expect((await wait(() => true)).frame).toBe(0);
      send({ action: "open", data: url });
      const first = await wait((s) => s.frame > 0 && s.url === url);
      expect(first.size).toEqual(size);
      expect(readFileSync(join(box, `${first.frame}.jpg`)).readUInt16BE()).toBe(0xff_d8);
      send(
        ...["mousePressed", "mouseReleased"].map((type) => ({
          action: "mouse",
          data: pointer(type, click, size),
        })),
        ...[false, true].map((up) => ({ action: "key", data: keyEvent(key, up) })),
      );
      await wait((s) => s.url.endsWith("#j"));
      send({
        action: "mouse",
        data: pointer("mouseWheel", { ...click, touch_phase: "moved", delta: { x: 0, y: -280 } }, size),
      });
      await wait((s) => s.url.endsWith("#scrolled"));
      send({ action: "open", data: `${url}next` });
      await wait((s) => s.url.endsWith("/next"));
      send({ action: "back" });
      await wait((s) => !s.url.endsWith("/next"));
      send({ action: "forward" });
      await wait((s) => s.url.endsWith("/next"));
      const before = loads;
      send({ action: "reload" });
      await wait(() => loads > before);
      send({ action: "resize", data: { width: 380, height: 470 } });
      const resized = await wait((s) => s.size?.width === 380);
      const jpeg = readFileSync(join(box, `${resized.frame}.jpg`));
      const sof = jpeg.indexOf(Buffer.from([0xff, 0xc0]));
      expect(sof).toBeGreaterThan(0);
      expect(jpeg.readUInt16BE(sof + 7)).toBe(380);
      expect(escaped).toBe(0);
      // Exercise more than a full retention window with real screencast frames.
      send({ action: "open", data: `${url}animate` });
      const animated = await wait((s) => s.frame >= resized.frame + 8 && s.url.endsWith("/animate"));
      expect(existsSync(join(box, `${resized.frame}.jpg`))).toBe(false);
      for (const n of [animated.frame - 1, animated.frame]) {
        expect(readFileSync(join(box, `${n}.jpg`)).readUInt16BE()).toBe(0xff_d8);
      }
      expect(readdirSync(box).filter((name) => name.endsWith(".jpg")).length).toBeLessThanOrEqual(6);
    } finally {
      await server.stop(true);
      await other.stop(true);
      await close();
    }
  },
  120_000,
);

test.if(process.env.HERDR_BROWSER_SMOKE === "1")(
  "web helper follows links, assets, redirects and history without reaching private destinations",
  async () => {
    const requests: Array<string> = [];
    const server = Bun.serve({
      hostname: "127.0.0.1",
      port: 0,
      fetch(req): Response {
        const path = `${req.headers.get("host")}${new URL(req.url).pathname}`;
        requests.push(path);
        if (path === "start.test/") {
          return Response.redirect("http://site.test/entry", 302);
        }
        if (path === "site.test/blocked") {
          return Response.redirect(server.url.href, 302);
        }
        if (path === "assets.test/app.js") {
          return new Response(`onload = () => location.replace('#ready')`, {
            headers: { "Content-Type": "text/javascript" },
          });
        }
        if (path === "site.test/entry") {
          return new Response(
            `<a href="http://next.test/page" style="display:block;height:80px">Next</a>
          <img src="${server.url}private"><img src="http://mixed.test/private">
          <img src="http://alias.test/private"><img src="http://site.test/blocked">
          <script src="http://assets.test/app.js"></script>`,
            { headers: { "Content-Type": "text/html" } },
          );
        }
        return new Response("synthetic");
      },
    });
    // Substitute DNS and TCP only inside the Node child. No real DNS,
    // outbound network, Chrome security override or shipped test bypass.
    const { send, wait, close } = helper(`
      import dns from 'node:dns/promises';
      import net from 'node:net';
      import { syncBuiltinESMExports } from 'node:module';
      const publicIP = '93.184.216.34';
      dns.lookup = async (host) => {
        if (host === 'mixed.test.') return [{address:publicIP}, {address:'169.254.169.254'}];
        if (host === 'alias.test.') return [{address:'127.0.0.1'}];
        return ['start.test.', 'site.test.', 'assets.test.', 'next.test.'].includes(host) ? [{address:publicIP}] : [];
      };
      const connect = net.connect;
      net.connect = ({host,port}) => {
        if (host !== publicIP || port !== 80) process.exit(6);
        return connect({host:'127.0.0.1', port:${server.port}});
      };
      syncBuiltinESMExports();
    `);
    try {
      await wait(() => true);
      send({ action: "open", data: "http://start.test" });
      const entry = "http://site.test/entry#ready";
      await wait((s) => s.frame > 0 && s.url === entry);
      expect(requests).toContain("assets.test/app.js");
      expect(requests).toContain("site.test/blocked");
      // Even if a caller gets the session switch wrong, open must not
      // reclassify this helper or forward URL credentials to a web origin.
      send({ action: "open", data: server.url.href }, { action: "open", data: "http://user@site.test/private" });
      await wait((s) => s.url === entry);
      send(
        ...["mousePressed", "mouseReleased"].map((type) => ({
          action: "mouse",
          data: pointer(type, click, size),
        })),
      );
      await wait((s) => s.url === "http://next.test/page");
      send({ action: "back" });
      await wait((s) => s.url === entry);
      send({ action: "forward" });
      await wait((s) => s.url === "http://next.test/page");
      send({ action: "open", data: "http://site.test/blocked" });
      await wait((s) => !!s.error);
      expect(requests.filter((r) => r.includes("private") || r.startsWith("127."))).toEqual([]);
    } finally {
      await server.stop(true);
      await close();
    }
  },
  120_000,
);

test.if(process.env.HERDR_BROWSER_SMOKE === "1")(
  "a missing preview owner still expires without a final callback",
  async () => {
    const idle = helper();
    await idle.wait(() => true);
    await idle.close(4);
  },
  20_000,
);
