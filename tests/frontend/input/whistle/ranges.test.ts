import { test } from "bun:test";
import type { Model } from "../../../../defaults/addons/nix-whistle/model";
import assert from "node:assert/strict";
import { start } from "../../../../defaults/addons/nix-whistle/model";
import { step } from "../../../../defaults/addons/nix-whistle/router";
import {
  selectedRows,
  visualLines,
  VISUAL_ACCENT,
  VISUAL_SECONDARY,
} from "../../../../defaults/shared/input/visual-lines";
import {
  confirmed,
  hasAction,
  navigation,
  inSpaces,
  required,
  runs,
  shortcutGuide,
  tabs,
  takesInput,
  world,
} from "./fixtures";

test("edge motions skip settled tabs and respect the folded project", () => {
  for (const key of ["gg", "0", "^", "G", "$"]) {
    const first = ["gg", "0", "^"].includes(key);
    assert.deepEqual(runs("tabs", key, tabs), [{ run: "tab.select", args: { id: first ? "a" : "b" } }]);
    assert.deepEqual(runs("utilities", key), [{ run: `sheet-tabs.keynav-${first ? "first" : "last"}`, args: {} }]);
  }
  // Entering from the left edge of an active pane must not revive another header.
  for (const folded of [false, true]) {
    const out = step(
      { ...start(), mode: "whistle", field: "main" },
      { key: "h" },
      {
        ...world,
        project: "/old",
        paneNavigation: { pane: "p", edges: { left: true, up: false } },
        foldedProjects: folded ? ["/project"] : [],
        spaceGroups: [{ path: "/old", sessions: [] }, ...world.spaceGroups],
      },
    );
    assert.equal(out.model.field, "spaces");
    assert.equal(
      out.effects.find((e) => "setShared" in e && e.setShared === "nix-whistle.project")?.value,
      folded ? "/project" : null,
    );
  }
  assert.deepEqual(runs("tabs", "g"), []);
  assert.deepEqual(runs("tabs", "G", { spaces: [] }), []);
  assert.deepEqual(runs("agents", "ggG"), [
    { run: "sheet-side.keynav-first", args: {} },
    { run: "sheet-side.keynav-last", args: {} },
  ]);
  assert.deepEqual(runs("spaces", "G"), [{ run: "space.select", args: { id: "s" } }]);
});

test("visual lines traverse tabs, agents and panes without acting on stale rows", () => {
  const range = visualLines(4, 2);
  assert.deepEqual([range.from, range.to, range.count], [2, 4, 3]);
  assert.deepEqual([1, 2, 3, 4, 5].map(range.includes), [false, true, true, true, false]);

  for (const field of ["agents", "tabs"]) {
    const tab = field === "tabs";
    const ids = tab ? ["a", "t", "b"] : ["parent", "kid", "other"];
    const current = { ...world, visibleAgents: ids, spaces: [{ id: "s", tabs: ids.map((id) => ({ id })) }] };
    let range: Model = step({ ...inSpaces, field }, { key: "v" }, current).model;
    assert.equal(required(range.visual).kind, tab ? "tab" : "agent");
    for (const [key, expected] of [
      [tab ? "h" : "k", ids.slice(0, 2)],
      [tab ? "j" : "l", ids.slice(0, 2)],
      ["G", ids.slice(1)],
      ["space", [ids[1]]],
      ["space", ids.slice(1)],
    ] as const) {
      const result = step(range, { key }, current);
      assert.equal(
        result.effects.some((e) => "run" in e),
        false,
      );
      range = result.model;
      assert.deepEqual(selectedRows(required(range.visual)), expected);
    }
    assert.equal(shortcutGuide(field, current, range)[0].title, `${tab ? "Tabs" : "Agents"} · Visual Line`);
    const close = step(range, { key: "x" }, current);
    assert.deepEqual(confirmed(close).selection, range.visual);
    assert.equal(close.model.visual, undefined);
    if (!tab) {
      const removed = step(range, { key: "x" }, { ...current, shared: {} });
      assert.equal(removed.model.visual, undefined);
      assert.equal(removed.handled, true);
      assert.ok(!removed.effects.some(takesInput));
    }
    const changed = tab ? { focused: { ...current.focused, tab: "a" } } : { visibleAgents: ids.toReversed() };
    const stale = step(range, { key: "x" }, { ...current, ...changed });
    assert.equal(stale.model.visual, undefined);
    assert.equal(stale.effects.some(hasAction), false);
  }
  {
    const ids = ["left", "p", "below"];
    const panes = ids.map((pane) => ({ tab: "t", pane, zoomed: false, terminal: `term-${pane}` }));
    const current = { ...world, panes, paneNavigation: { pane: "p", visible: ids, hover: "left" } };
    const startPane = step({ ...inSpaces, field: "main" }, { key: "V" }, current);
    assert.equal(navigation(startPane).close, "x");
    const startRange = startPane.model;
    assert.deepEqual(selectedRows(required(startRange.visual)), ["p"]);
    let range = step(startRange, { tick: true }, { ...current, paneNavigation: null }).model;
    for (const key of ["j", "space", "k", "g", "g"]) {
      const result = step(range, { key }, current);
      assert.ok(!result.effects.some((e) => "run" in e));
      range = result.model;
    }
    assert.deepEqual(selectedRows(required(range.visual)), ["left", "p"]);
    const end = step(range, { key: "G" }, current).model;
    assert.deepEqual(selectedRows(required(end.visual)), ["p"]);
    assert.deepEqual(end.published?.value.paneOutlines, { p: VISUAL_SECONDARY, below: VISUAL_ACCENT });
    assert.equal(step(end, { key: "escape" }, current).model.visual, undefined);
    for (const change of [
      { paneNavigation: { pane: "p", visible: ["p"] } },
      { focused: { ...world.focused, pane: "left" } },
    ]) {
      const stale = step(range, { key: "x" }, { ...current, ...change });
      assert.equal(stale.model.visual, undefined);
      assert.ok(!stale.effects.some(hasAction));
    }
  }
});
