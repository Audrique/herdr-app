import { expect, test } from "bun:test";
import { harness } from "./fixtures";

test("an upgrade retires the mode picker and submits example.com to the panel", async () => {
  const storage = new Map([["launchMode", "persistent"]]);
  const h = harness("linux", storage);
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
  expect(storage.has("launchMode")).toBeFalse();
});

test("rendering the fallback never starts a browser and only web addresses cross into the native host", async () => {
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
    expect(h.view.preferences.warning).toContain("address");
  }
  expect(h.launches).toEqual([]);
  h.view.input.set_value("   ");
  h.submit();
  expect(h.host.typing).toBeTrue();
  for (const value of ["example.org", "127.0.0.1:8080/a?foo=1&b=2", "https://[::1]:4000/", "http://intranet:7070"]) {
    h.view.input.set_value(value);
    h.submit();
  }
  await Bun.sleep(0);
  expect(h.launches).toEqual([
    "https://example.org",
    "http://127.0.0.1:8080/a?foo=1&b=2",
    "https://[::1]:4000/",
    "http://intranet:7070",
  ]);
  expect(h.saved()).toBeUndefined();
});

test("profile selection and routing are independent and cancellation discards pending results", async () => {
  const h = harness();
  h.move("down");
  expect(h.view.selected).toBe("address");
  h.move("row-end");
  expect(h.view.selected).toBe("settings");
  h.move("row-start");
  h.move("right");
  h.move("pick");
  expect(h.view.selected).toBe("profile");
  h.move("pick");
  h.move("cancel");
  await Bun.sleep(0);
  expect(h.view.preferences.choosing).toBe(false);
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
  expect(h.launches).toBeEmpty();
});

test("hidden, checking and remote launchers cannot open or change preferences", async () => {
  const h = harness();
  h.move("right");
  h.move("pick");
  h.move("pick");
  h.space.id = "new";
  await Bun.sleep(0);
  h.view.render();
  expect(h.view.preferences.choosing).toBe(false);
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
