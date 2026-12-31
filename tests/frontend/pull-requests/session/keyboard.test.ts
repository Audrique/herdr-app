import { reconcileCursor } from "../../../../defaults/mods/prs/pages/cursor.ts";
import { viewContext } from "../../../../defaults/mods/prs/pages/navigation.ts";
import { patchView } from "../../../../defaults/mods/prs/review/patch.ts";
import { defaults } from "../../fixtures/whistle";
import { runs, utility } from "../../input/whistle/fixtures";
import { reader } from "../fixtures/conversation";
import { listing } from "../fixtures/listing";
import { actionPanel } from "../fixtures/merge";
import type { view } from "../fixtures/panel";
import { currentPage, place, visiblePage } from "../fixtures/panel";
import { file, pr, pull, rest } from "../fixtures/pulls";
import { baseLayer, liveTip, middle } from "../fixtures/stacks";
import { expect, test } from "bun:test";

const stock = { first: "gg", last: "G", left: "h", down: "j", up: "k", right: "l", start: "0", end: "$" };
const custom = { first: "qq", last: "L", left: "b", down: "d", up: "w", right: "z", start: "1", end: "9" };
const bindings = JSON.stringify({
  movement: { left: ["b"], down: ["d"], up: ["w"], right: ["z"] },
  normal: { first: ["q"], last: ["L"], "row-start": ["1"], "row-end": ["9"] },
});
type Panel = ReturnType<typeof view>["panel"];

// Translate actual strokes with the managed layout, then drive the installed
// utility. A swallowed command must fail even when the expected move clamps.
function keyboard(panel: Panel, keys = stock) {
  const { layout } = utility("prs");
  const configFiles = { defaults, user: null, bindings: keys === custom ? bindings : undefined };
  const paint = () => {
    const page = currentPage(panel);
    reconcileCursor(page, panel.rows(page));
    return page.control ?? page.selection.idAt(page.at);
  };
  const press = (stroke: string, cx = { notify() {} }) => {
    const page = currentPage(panel);
    const prView = viewContext(page, panel.rows(page));
    const commands = runs("prs", stroke.length === 2 ? stroke : [stroke], { layout, configFiles, prView });
    expect(commands).toHaveLength(1);
    expect(commands[0].run).toStartWith("prs.keynav-");
    panel.navigate(commands[0].run.slice("prs.keynav-".length), cx);
  };
  return { paint, press };
}

for (const keys of [stock, custom]) {
  const profile = keys === custom ? "remapped" : "default";
  test(profile + " stack badge starts at the selected PR and preserves the list and links", async () => {
    const { panel, host, tick, calls, cx } = listing();
    const layers = Array.from({ length: 24 }, (_, i) => ({
      ...pull(i + 81, "topic-" + i, "main"),
      stackEntry: { position: i + 1, stack: { number: 42, size: 24, baseRefName: "main" } },
    }));
    host.open = layers;
    host.labels = { "herdr.pr.92": layers[11].url };
    await tick();
    const list = currentPage(panel);
    const { paint, press } = keyboard(panel, keys);
    const opened: Array<number> = [];
    panel.open = (n) => opened.push(n);
    paint();
    for (const [stroke, id] of [
      [keys.first, "pr:92"],
      ["shift-tab", "view-stack"],
      ["enter", "layer:92"],
      [keys.last, "layer:81"],
      [keys.first, "layer:104"],
      [keys.down, "layer:103"],
    ]) {
      press(stroke, cx);
      expect(paint()).toBe(id);
    }
    expect(opened).toEqual([]);
    press("enter", cx);
    expect(opened).toEqual([103]);
    panel.back(cx);
    expect(currentPage(panel)).toBe(list);
    expect(paint()).toBe("view-stack");
    press("tab");
    expect(paint()).toBe("pr:92");
    panel.activateControl(list, "view-stack", cx);
    expect(paint()).toBe("layer:92");
    press("enter", cx);
    expect(opened).toEqual([103, 92]);
    expect(calls).toEqual(["graphql"]);
    expect(panel.session.review.rows(panel.session.pulls).map((row) => row.number)).toEqual([92]);
  });

  test(profile + " movement stays on the selected PR until explicit activation, even across a reorder", async () => {
    const { panel, tick, calls } = listing();
    await tick();
    const { press, paint } = keyboard(panel, keys);
    const opened: Array<number> = [];
    panel.open = (n) => opened.push(n);
    expect(paint()).toBe("repository");
    for (const [stroke, id] of [
      [keys.first, "pr:11"],
      [keys.right, "pr:11"],
      [keys.start, "pr:11"],
      [keys.end, "pr:11"],
      [keys.down, "pr:13"],
      [keys.left, "pr:13"],
      [keys.up, "pr:11"],
      [keys.last, "pr:13"],
      ["shift-tab", "refresh"],
      [keys.end, "close"],
      [keys.start, "refresh"],
      ["tab", "pr:13"],
    ]) {
      press(stroke);
      expect(paint()).toBe(id);
    }
    expect(calls).toEqual(["graphql"]);
    expect(opened).toEqual([]);
    panel.session.pulls.reverse();
    press("enter");
    expect(opened).toEqual([13]);
    expect(paint()).toBe("pr:13");
    panel.session.pulls.shift();
    press("enter");
    expect(paint()).toBeUndefined();
    press("enter");
    expect(opened).toEqual([13]);
    press(keys.first);
    expect(paint()).toBe("pr:11");
  });

  test(profile + " tabs, readable posts and an overflowing patch have independent cursors", async () => {
    const { panel, page, cx, done } = await reader();
    const { press, paint } = keyboard(panel, keys);
    expect(paint()).toBe("body");
    for (const [stroke, id] of [
      [keys.last, "inline:22"],
      [keys.right, "inline:22"],
      [keys.left, "inline:22"],
      ["tab", "conversation"],
      [keys.end, "files"],
      [keys.start, "conversation"],
      [keys.right, "files"],
      [keys.left, "conversation"],
      ["shift-tab", "inline:22"],
      [keys.first, "body"],
      ["tab", "conversation"],
      [keys.end, "files"],
    ]) {
      press(stroke);
      expect(paint()).toBe(id);
      expect(currentPage(panel)).toBe(page);
    }
    press("enter", cx);
    await done();
    const files = visiblePage(panel, "files");
    expect(paint()).toStartWith("file:");
    const wide = { ...file, patch: file.patch + "x".repeat(500) };
    const patch = place(panel, { kind: "diff", pr, file: wide, parent: files, pan: 0, ...patchView(pr, wide, []) });
    Object.assign(panel, { patchWidth: 250 });
    press(keys.first);
    expect(patch.at).toBe(0);
    press(keys.down);
    press(keys.right);
    expect(patch.pan).toBe(48);
    press(keys.end);
    expect(patch.pan).toBeGreaterThan(3000);
    const max = patch.pan;
    press(keys.left);
    expect(patch.pan).toBe(max - 48);
    press(keys.start);
    expect([patch.at, patch.pan]).toEqual([1, 0]);
    press(keys.up);
    expect(patch.at).toBe(0);
    press(keys.last);
    expect(patch.at).toBe(patch.rows.length - 1);
    press("shift-tab");
    expect(patch.control).toBe("back");
  });
}

test("a suggested stack skips trunk and returns from the toolbar without losing the layer", () => {
  const { panel, calls } = actionPanel(() => ({}));
  const { press, paint } = keyboard(panel);
  const opened: Array<number> = [];
  panel.open = (n) => opened.push(n);
  paint();
  press("gg");
  expect(paint()).toBe("pr:12");
  press("k");
  press("enter");
  expect(paint()).toBe("layer:12");
  for (const [stroke, id] of [
    ["G", "layer:10"],
    ["h", "layer:10"],
    ["l", "layer:10"],
    ["j", "create-stack"],
    ["k", "layer:10"],
    ["shift-tab", "back"],
    ["l", "stack-action"],
    ["tab", "layer:10"],
  ]) {
    press(stroke);
    expect(paint()).toBe(id);
  }
  expect(calls).toEqual([]);
  press("enter");
  expect(opened).toEqual([10]);
});

test("folded groups and a long virtual list never select a hidden row", async () => {
  const { panel, tick, host } = listing();
  host.labels = { "herdr.pr.11": pr.url };
  await tick();
  panel.session.pulls.push(...Array.from({ length: 200 }, (_, i) => pull(20 + i, "topic-" + i, "main")));
  const { press, paint } = keyboard(panel);
  expect(paint()).toBe("session");
  press("G");
  expect(paint()).toBe("pr:219");
  press("gg");
  expect(paint()).toBe("pr:11");
  for (const stroke of ["k", "enter", "j", "enter", "gg"]) {
    press(stroke);
  }
  expect(paint()).toBe("session");
  press("G");
  expect(paint()).toBe("action:Link a pull request");
  press("k");
  expect(paint()).toBe("repository");
  press("enter");
  press("gg");
  expect(paint()).toBe("pr:13");
});

test("a stale stack badge cannot retarget another stack or fall through to a PR", () => {
  const { panel, cx, calls } = actionPanel(() => ({}));
  panel.session.pulls = [liveTip, baseLayer];
  const { paint, press } = keyboard(panel);
  paint();
  press("gg");
  press("shift-tab");
  expect(paint()).toBe("view-stack");
  panel.session.pulls = [{ ...liveTip, stack: { ...liveTip.stack, number: 43 } }, baseLayer];
  press("enter", cx);
  expect(currentPage(panel).kind).toBe("list");
  expect(paint()).toBeUndefined();
  press("enter", cx);
  expect(currentPage(panel).kind).toBe("list");
  expect(calls).toEqual([]);
});

test("a native stack skips missing layers and the inert trunk even when only one layer remains", () => {
  const { panel } = actionPanel(() => ({}));
  panel.session.pulls = [liveTip];
  place(panel, { kind: "detail", pr: liveTip, parent: currentPage(panel) });
  const { press, paint } = keyboard(panel);
  paint();
  press("tab");
  press("k");
  expect(paint()).toBe("summary");
  press("enter");
  expect(paint()).toBe("layer:11");
  for (const stroke of ["gg", "G", "j", "l", "$"]) {
    press(stroke);
    expect(paint()).toBe("layer:11");
  }
  panel.session.pulls.push(baseLayer);
  press("enter");
  expect(currentPage(panel).kind).toBe("stack");
});

test("the next Enter confirms the chosen method while x or moving to × sends nothing", async () => {
  for (const action of ["enter", "x", "close"]) {
    const { panel, calls, done, cx } = actionPanel((args) => {
      if (args.includes("PUT")) {
        expect(panel.rows(currentPage(panel))[0].title).toBe("Merging stack…");
        return { status: "merged", details: {} };
      }
      const layer = args[3].endsWith("/10") ? baseLayer : liveTip;
      return { ...rest(layer), stack: layer.stack };
    });
    panel.session.pulls = [baseLayer, liveTip];
    const { press, paint } = keyboard(panel);
    paint();
    press("gg");
    press("k");
    press("m", cx);
    await done();
    expect(paint()).toBe("method:merge");
    press("j");
    expect(paint()).toBe("method:squash");
    press("enter", cx);
    expect(paint()).toBe("action:Squash and merge");
    const writes = () => calls.filter((args) => args.includes("PUT"));
    expect(writes()).toHaveLength(0);
    if (action === "close") {
      press("k");
      expect(paint()).toBe("close");
      press("enter", cx);
    } else {
      press(action, cx);
    }
    if (action !== "enter") {
      await done();
      expect(currentPage(panel).kind).toBe("list");
      expect(writes()).toHaveLength(0);
      continue;
    }
    const page = visiblePage(panel, "confirm-action");
    expect(panel.rows(page)[0].title).toBe("Checking stack…");
    expect(page.actionTitle).toBe("Stack #42 · 2 PRs → master");
    press("enter", cx);
    press("x", cx);
    await done();
    expect(panel.page).toBe(page);
    expect(page.result?.status).toBe("merged");
    expect(writes()).toHaveLength(1);
    expect(writes()[0]).toContain("merge_method=squash");
  }
});

test("returning to a refreshed Conversation follows the same post and disables stale activations", async () => {
  const { panel, page, cx, done } = await reader();
  const { press, paint } = keyboard(panel);
  press("G");
  expect(paint()).toBe("inline:22");
  press("R", cx);
  await done();
  const refreshed = visiblePage(panel, "detail");
  expect(refreshed).not.toBe(page);
  expect(paint()).toBe("inline:22");
  refreshed.groups = [];
  expect(paint()).toBeUndefined();
  press("enter");
  expect(currentPage(panel)).toBe(refreshed);
  press("gg");
  expect(paint()).toBe("body");
});

test("a removed file cannot redirect f, and the empty list retains an operable tab row", async () => {
  const { panel, cx, done } = await reader();
  const { press, paint } = keyboard(panel);
  press("f", cx);
  await done();
  const files = visiblePage(panel, "files");
  expect(paint()).toBe("file:" + file.filename);
  files.files.shift();
  press("f", cx);
  expect(currentPage(panel)).toBe(files);
  expect(paint()).toBeUndefined();
  files.files = [];
  expect(paint()).toBe("files");
  press("0");
  expect(paint()).toBe("conversation");
  press("enter", cx);
  expect(currentPage(panel).kind).toBe("detail");
});

test("returning from commit fields, gg Enter cancels without requiring an intervening paint", async () => {
  const { panel, pick, done, calls, cx } = actionPanel(() => rest(middle), undefined, undefined, {
    ...middle,
    squashTitle: "Reviewed title",
    squashBody: "Reviewed body",
  });
  place(panel, { kind: "detail", pr: middle });
  pick("Merge pull request…");
  await done();
  const menu = currentPage(panel);
  pick("Squash and merge…");
  const { press, paint } = keyboard(panel);
  expect(paint()).toBe("action:Cancel");
  press("j");
  expect(paint()).toBe("commit:title");
  press("j");
  expect(paint()).toBe("commit:body");
  press("gg");
  press("enter", cx);
  expect(currentPage(panel)).toBe(menu);
  expect(calls.some((args) => args.includes("PUT"))).toBeFalse();
});
