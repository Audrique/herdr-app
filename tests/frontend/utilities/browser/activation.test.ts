import { expect, test } from "bun:test";
import { harness } from "./fixtures";

test("edit from the frame goes straight to the address and cannot target a replacement session", async () => {
  const h = harness();
  h.host.field = "panel";
  await h.command("edit:old");
  expect(h.host.typing).toBeFalse();
  await h.command("edit:s");
  expect(h.host.focus).toBe("address");
  expect(h.host.typing).toBeTrue();
  expect(h.launches).toBeEmpty();
  h.focused.shown = "helper";
  h.submit();
  expect(h.handoffs).toEqual([["terminal.show", { pane: "p", terminal: "helper" }]]);
  expect(h.host.typing).toBeFalse();
});

test("native focus owns typing and edit asks only the attached window for its address", async () => {
  const h = harness();
  h.view.input.set_value("example.org");
  await h.lifecycle("shown");
  expect(h.view.input.value()).toBe("");
  await h.lifecycle("focus");
  expect(h.host.typing).toBeTrue();
  await h.command("edit:s");
  await h.command("keynav-pick");
  h.submit();
  expect(h.native).toBeEmpty();
  expect(h.launches).toBeEmpty();
  await h.lifecycle("blur");
  await h.command("edit:s");
  expect(h.launches).toBeEmpty();
  await h.command("keynav-type");
  expect(h.native).toEqual([["edit"], ["browser.open", undefined]]);
  await h.lifecycle("closed");
  expect(h.view.selected).toBe("address");
  expect(h.host.typing).toBeFalse();
  expect(h.saved()).toBeUndefined();
});

test("settings are collapsed, escape backs out one level and edit dismisses a pending picker", async () => {
  const h = harness();
  h.move("right");
  h.move("pick");
  expect(h.view.settings).toBe("main:s");
  h.move("pick");
  expect(h.view.preferences.choosing).toBeTrue();
  await h.command("edit:s");
  expect(h.view.preferences.choosing).toBeFalse();
  expect(h.view.settings).toBeUndefined();
  expect(h.host.focus).toBe("address");
  h.view.leave(h.cx);
  h.move("last");
  h.move("pick");
  h.move("cancel");
  expect(h.view.settings).toBeUndefined();
  expect(h.host.back).toBe(0);
  h.move("cancel");
  expect(h.host.back).toBe(1);
});

for (const platform of ["macos", "windows"]) {
  test(`${platform} edits in the native toolbar and never launches when hidden, checked or remote`, async () => {
    const h = harness(platform);
    h.view.render();
    expect(h.native).toEqual([]);
    await h.command("edit:s");
    h.move("pick");
    await h.lifecycle("shown");
    await h.command("edit:s");
    expect(h.native).toEqual([["browser.open", undefined], ["browser.open", undefined], ["edit"]]);
    h.host.checking = true;
    h.move("type");
    h.host.checking = false;
    h.root.hidden = true;
    await h.command("edit:s");
    h.root.hidden = false;
    h.space.machine = "remote";
    h.move("pick");
    expect(h.native).toHaveLength(3);
    expect(h.launches).toBeEmpty();
  });
}
