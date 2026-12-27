import { expect, test } from "bun:test";
import {
  address,
  keyEvent,
  pointer,
  readPreviewState,
  sessionKey,
  viewport,
} from "../../../../defaults/addons/nix-browser/panel.ts";
import { readBatch, readMessage, resultFor } from "../../../../defaults/addons/nix-browser/protocol.mts";
import { click, key, modifiers, origin, size } from "./fixtures";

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
