import { expect, test } from "bun:test";
import assert from "node:assert/strict";
import { click, previewHarness, key, modifiers } from "./fixtures";

test("a pending native focus transfer cannot capture Escape after leaving Browser TYPE", async () => {
  const h = previewHarness();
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
  const h = previewHarness();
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
  const h = previewHarness(true);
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
  h.view.render();
  h.move("last");
  h.move("pick");
  h.view.input.set_value("localhost:3000");
  h.view.open(h.cx);
  expect(h.calls[1][1].at(-1)).toBe("local");
  h.view.close();
});

test("successive frames keep the previous image underneath and never reuse a watched or cached path", async () => {
  const h = previewHarness();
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
  const h = previewHarness();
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
  h.move("last");
  h.move("pick");
  h.view.input.set_value("localhost:4000");
  h.view.open(h.cx);
  const second = h.view.session;
  assert.ok(second);
  expect(second.dir).not.toBe(session.dir);
  h.view.close();
  expect(h.writes.at(-1)).toEqual([`${second.dir}/stop`, "1"]);
});
