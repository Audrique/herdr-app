import { expect, test } from "bun:test";
import assert from "node:assert/strict";
import { harness, modifiers, previewHarness } from "./fixtures";

// Evaluate the actual View with in-memory host boundaries. No desktop, home,
// command, timer or Core access in the default Bun suite.
test("native browsing launches only on activation and never hands the preview address or events to the host", async () => {
  const storage = new Map<string, string>();
  const h = harness(true, "linux", storage);
  h.view.render();
  h.move("last");
  h.move("up");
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
  expect(h.view.selected).toBe("address");
  expect(storage.size).toBe(0);
  const restored = harness(false, "linux", storage);
  restored.view.render();
  expect(restored.view.selected).toBe("address");
  expect(restored.native).toEqual([]);
  restored.move("first");
  restored.move("right");
  restored.move("pick");
  await Bun.sleep(0);
  expect(storage.size).toBe(0);
  expect(restored.launches).toEqual(["http://localhost:3000"]);
  expect(restored.calls).toBeEmpty();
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
  const h = previewHarness();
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
  const h = previewHarness();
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

test("Preview follows the live browser map without eating page keys or repeating actions", async () => {
  const h = previewHarness();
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
  const h = previewHarness();
  h.view.open(h.cx);
  h.exit(127);
  await Bun.sleep(0);
  expect(h.view.warning).toContain("Node.js 22+");
  expect(h.view.warning).toContain("google-chrome");
  expect(h.view.session).toBeNull();
  expect(h.calls).toHaveLength(1);
});
