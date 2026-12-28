import { expect, test } from "bun:test";
import { harness } from "./fixtures";

test("upgrading from the embedded browser opens example.com in the regular profile", async () => {
  const storage = new Map([["launchMode", "persistent"]]);
  const h = harness(true, "linux", storage);
  h.view.render();
  expect(h.view.selected).toBe("address");
  expect(h.launches).toBeEmpty();
  h.move("pick");
  expect(h.host.typing).toBeTrue();
  h.view.input.set_value("example.com");
  h.submit();
  await Bun.sleep(0);
  expect(h.launches).toEqual(["https://example.com"]);
  expect(h.native).toBeEmpty();
  expect(h.calls).toBeEmpty();
  expect(storage.has("launchMode")).toBeFalse();
});

test("opening the launcher never starts a browser and submit only passes a web address or an empty launch", async () => {
  const h = harness();
  h.view.render();
  h.move("pick");
  expect(h.launches).toEqual([]);
  expect(h.host.typing).toBeTrue();
  for (const value of [
    "javascript:alert(1)",
    "--incognito",
    "file:///tmp/x",
    "https://user:pass@dev.test",
    "https://a.test/\nx",
  ]) {
    h.view.input.set_value(value);
    h.submit();
    expect(h.view.launcher.warning).toContain("address");
  }
  expect(h.launches).toEqual([]);
  for (const value of ["", "github.com", "127.0.0.1:8080/a?foo=1&b=2", "https://[::1]:4000/", "http://intranet:7070"]) {
    h.view.input.set_value(value);
    h.submit();
  }
  await Bun.sleep(0);
  expect(h.launches).toEqual([
    "",
    "https://github.com",
    "http://127.0.0.1:8080/a?foo=1&b=2",
    "https://[::1]:4000/",
    "http://intranet:7070",
  ]);
  expect(h.saved()).toBeUndefined();
  expect(h.calls).toBeEmpty();
  expect(h.writes).toBeEmpty();
});

test("profile selection and routing are independent and cancellation discards pending results", async () => {
  const h = harness();
  h.move("down");
  h.move("pick");
  h.move("cancel");
  await Bun.sleep(0);
  expect(h.view.launcher.choosing).toBe(false);
  expect(h.saved()).toBeUndefined();
  h.move("pick");
  await Bun.sleep(0);
  h.view.render();
  h.move("last");
  h.move("pick");
  expect(h.saved()).toMatchObject({ browser: "chrome", profile: "Profile 3", links: false });
  h.move("down");
  h.move("pick");
  expect(h.saved()).toMatchObject({ browser: "chrome", profile: "Profile 3", links: true });
  h.move("up");
  h.move("pick");
  await Bun.sleep(0);
  h.move("first");
  h.move("pick");
  expect(h.saved()).toEqual({ title: "Configured browser", detail: "Current profile", links: true });
  expect(h.calls).toBeEmpty();
  expect(h.launches).toBeEmpty();
});

test("hidden, checking and remote launchers cannot open or change preferences", async () => {
  const h = harness();
  h.move("down");
  h.move("pick");
  h.space.id = "new";
  await Bun.sleep(0);
  h.view.render();
  expect(h.view.launcher.choosing).toBe(false);
  for (const disabled of [
    { checking: true },
    { checking: false, visible: false },
    { visible: true, platform: "windows" },
  ]) {
    Object.assign(h.host, disabled);
    h.view.activate("links", h.cx);
    h.submit();
  }
  h.host.platform = "linux";
  h.root.hidden = true;
  h.submit();
  h.root.hidden = false;
  h.space.machine = "remote";
  h.view.activate("links", h.cx);
  h.submit();
  expect(h.launches).toBeEmpty();
  expect(h.saved()).toBeUndefined();
});

test("preview is explicit and returning to the launcher never submits a preview URL", async () => {
  const h = harness();
  h.move("last");
  h.move("pick");
  expect(h.view.previewOwner).toBe("main:s");
  h.move("cancel");
  expect(h.view.previewOwner).toBeUndefined();
  h.move("first");
  h.move("right");
  h.move("pick");
  await Bun.sleep(0);
  expect(h.launches).toEqual([""]);
  expect(h.calls).toBeEmpty();
});
