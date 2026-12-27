import { defaults } from "../../fixtures/whistle";
import { test } from "bun:test";
import type { Model, Step, World } from "../../../../defaults/addons/nix-whistle/model";
import assert from "node:assert/strict";
import { step } from "../../../../defaults/addons/nix-whistle/router";
import { selectedRows } from "../../../../defaults/shared/input/visual-lines";
import {
  clickGuide,
  confirmed,
  full,
  guideProps,
  hasAction,
  managed,
  inSpaces,
  overlay,
  required,
  runs,
  shortcutGuide,
  tabs,
  takesInput,
  world,
} from "./fixtures";

function confirmedSessions(out: Step) {
  const props = confirmed(out);
  assert.equal(props.selection.kind, "session");
  return props.selection;
}

const sessions = {
  ...world,
  spaces: ["a", "s", "hidden", "b", "c"].map((id) => ({ id, tabs: [{ id: id + "-tab" }] })),
  spaceRows: ["a", "s", "b", "c"],
  spaceGroups: [
    { path: "/project", sessions: ["a", "s"] },
    { path: "/folded", sessions: ["hidden"], folded: true },
    { path: null, sessions: ["b", "c"] },
  ],
  foldedProjects: ["/folded"],
  spaceHover: "c",
  agentRows: true,
};

test("project headers select only their sessions, including after rebinding", () => {
  const visual = step(inSpaces, { key: "V" }, sessions).model;
  assert.deepEqual(selectedRows(required(visual.visual)), ["s"]);
  const guideSelection = step(visual, { key: "?" }, sessions);
  assert.deepEqual(guideSelection.model.visual, visual.visual);
  const visualGuide = guideProps(guideSelection).whistleGuide;
  assert.equal(visualGuide[0].title, "Spaces · Visual Line");
  assert.ok(visualGuide[0].rows.some((row) => row.shortcut === "G" && /last session/.test(row.label)));
  assert.ok(visualGuide[0].rows.some((row) => row.shortcut === "Space"));
  // Selecting from a header does not change the active terminal or include
  // sessions from another group, even when extending to the last row.
  const header = { ...sessions, project: "/project", focused: { ...world.focused, space: "b" } };
  const headerShortcuts = (project: string, user?: string, patch = {}) =>
    shortcutGuide("spaces", {
      ...header,
      project,
      configFiles: { defaults, user },
      ...patch,
    })[0];
  const rebound = { ...header, configFiles: full.configFiles };
  const reboundRows = shortcutGuide("spaces", rebound)[0].rows;
  assert.ok(reboundRows.some((row) => row.shortcut === "v L x"));
  let reboundRange = step(inSpaces, { key: "v" }, rebound).model;
  for (const key of ["G", "g", "g"]) {
    reboundRange = step(reboundRange, { key }, rebound).model;
  }
  assert.deepEqual(selectedRows(required(reboundRange.visual)), ["a"]);
  reboundRange = step(reboundRange, { key: "L" }, rebound).model;
  assert.deepEqual(selectedRows(required(reboundRange.visual)), ["a", "s"]);
  for (const key of ["q", "q"]) {
    reboundRange = step(reboundRange, { key }, rebound).model;
  }
  assert.deepEqual(selectedRows(required(reboundRange.visual)), ["a"]);
  const configuredHeader = { ...header, ...managed };
  const customHeader = clickGuide({ field: "spaces" }, configuredHeader);
  assert.ok(guideProps(customHeader).whistleGuide[0].rows.some((r) => r.shortcut === "w G d"));
  const customRange = step(inSpaces, { key: "w" }, configuredHeader).model;
  let currentRange = step(customRange, { key: "G" }, configuredHeader).model;
  for (const key of ["x", "v", "space"]) {
    const noop = step(currentRange, { key }, configuredHeader);
    assert.deepEqual(noop.model.visual, currentRange.visual);
    assert.ok(!noop.effects.some(hasAction));
  }
  currentRange = step(currentRange, { key: "z" }, configuredHeader).model;
  assert.deepEqual(selectedRows(required(currentRange.visual)), ["a"]);
  assert.deepEqual(confirmedSessions(step(currentRange, { key: "d" }, configuredHeader)), currentRange.visual);
  assert.deepEqual(
    step(inSpaces, { key: "o" }, configuredHeader).effects.find(
      (e) => "setShared" in e && e.setShared === "nix-whistle.folded-projects",
    )?.value,
    ["/folded", "/project"],
  );
  const expanded = headerShortcuts("/project");
  assert.equal(expanded.title, "Spaces · Expanded Space");
  assert.ok(expanded.rows.some((row) => row.shortcut === "v G x" && /all 2 visible sessions/.test(row.label)));
  assert.ok(!expanded.rows.some((row) => row.shortcut === "x"));
  const oneSession = headerShortcuts("/project", '{"map":{"G":null}}', { spaceRows: ["s"] });
  assert.ok(oneSession.rows.some((row) => row.shortcut === "v x"));
  const folded = headerShortcuts("/folded");
  assert.equal(folded.title, "Spaces · Folded Space");
  assert.ok(folded.rows.some((row) => row.shortcut === "Tab" && /Expand/.test(row.label)));
  assert.ok(!folded.rows.some((row) => /[vV]/.test(row.shortcut)));
  const emptyHeader = headerShortcuts("/empty", undefined, {
    spaceGroups: [{ path: "/empty", sessions: [] }, ...sessions.spaceGroups],
  });
  assert.equal(emptyHeader.title, "Spaces · Empty Space");
  assert.ok(!emptyHeader.rows.some((row) => /^v|^V|^Enter|^x/.test(row.shortcut)));
  assert.ok(!headerShortcuts("@standalone").rows.some((row) => /Edit/.test(row.label)));
  assert.ok(headerShortcuts("/project", '{"map":{"v":null}}').rows.some((row) => row.shortcut === "V G x"));
  for (const mapping of [{ x: null }, { G: null }, { v: null, V: null }, { x: ["My action", "app.help"] }]) {
    const section = headerShortcuts("/project", JSON.stringify({ map: mapping }));
    assert.ok(!section.rows.some((row) => row.shortcut.endsWith("G x")));
  }
  const sessionHelp = shortcutGuide("spaces", sessions)[0];
  assert.equal(sessionHelp.title, "Spaces · Session rows");
  assert.ok(sessionHelp.rows.some((row) => row.shortcut === "x"));
  assert.ok(!sessionHelp.rows.some((row) => row.shortcut.endsWith("G x")));
  let group = step(inSpaces, { key: "v" }, header).model;
  assert.deepEqual(selectedRows(required(group.visual)), ["a"]);
  for (const key of ["G", "j"]) {
    group = step(group, { key }, header).model;
  }
  assert.deepEqual(selectedRows(required(group.visual)), ["a", "s"]);
  const groupClose = step(group, { key: "x" }, header);
  assert.deepEqual(selectedRows(confirmedSessions(groupClose)), ["a", "s"]);
  assert.equal(
    groupClose.effects.some((e) => "run" in e),
    false,
  );
  assert.equal(step(inSpaces, { key: "V" }, { ...sessions, project: "/folded" }).model.visual, undefined);
  for (const changed of [
    { project: null },
    { spaceRows: ["s", "b", "c"] },
    { foldedProjects: ["/project"] },
    { focused: world.focused },
  ]) {
    const stale = step(group, { key: "x" }, { ...header, ...changed });
    assert.equal(stale.model.visual, undefined);
    assert.equal(stale.effects.some(hasAction), false);
  }
});

test("visual lines can skip sessions and reject a stale close", () => {
  const visual = step(inSpaces, { key: "V" }, sessions).model;

  let subset = step(visual, { key: "j" }, sessions).model;
  subset = step(subset, { key: "space" }, sessions).model;
  subset = step(subset, { key: "j" }, sessions).model;
  assert.deepEqual(selectedRows(required(subset.visual)), ["s", "c"]);
  const subsetClose = step(subset, { key: "x" }, sessions);
  assert.deepEqual(selectedRows(confirmedSessions(subsetClose)), ["s", "c"]);
  subset = step(subset, { key: "k" }, sessions).model;
  assert.deepEqual(selectedRows(required(step(subset, { key: "space" }, sessions).model.visual)), ["s", "b"]);
  const empty = step(visual, { key: "space" }, sessions).model;
  assert.deepEqual(selectedRows(required(empty.visual)), []);
  const emptyActions = shortcutGuide("spaces", sessions, empty)[0].rows;
  assert.ok(!emptyActions.some((row) => row.shortcut === "x"));
  assert.ok(emptyActions.some((row) => row.shortcut === "Space"));
  assert.equal(step(empty, { key: "x" }, sessions).effects.some(hasAction), false);
  assert.equal(step(visual, { key: "v" }, sessions).model.visual, undefined);
  assert.equal(step(inSpaces, { key: "V" }, { ...sessions, sticky: false }).model.visual, undefined);
  assert.deepEqual(runs("spaces", "Vx", sessions), [{ run: "space.close", args: { id: "s" } }]);
  assert.deepEqual(
    runs("spaces", "V", { ...sessions, configFiles: { defaults, user: '{"map":{"V":["Help","app.help"]}}' } }),
    [{ run: "app.help", args: {} }],
  );
  let selecting = visual;
  for (const [key, ids] of [
    ["j", ["s", "b"]],
    ["down", ["s", "b", "c"]],
    ["j", ["s", "b", "c"]],
    ["up", ["s", "b"]],
    ["k", ["s"]],
    ["k", ["a", "s"]],
    ["k", ["a", "s"]],
    ["G", ["s", "b", "c"]],
    ["g", ["s", "b", "c"]],
    ["g", ["a", "s"]],
  ] as const) {
    const out = step(selecting, { key }, sessions);
    assert.deepEqual(out.effects.filter(takesInput), []);
    assert.equal(out.model.field, "spaces");
    assert.deepEqual(selectedRows(required(out.model.visual)), ids);
    selecting = out.model;
  }
  for (const input of [{ key: "escape" }, { key: "V" }, { command: "mode:whistle" }]) {
    const cancelled = step(selecting, input, sessions);
    assert.equal(cancelled.model.visual, undefined);
    assert.equal(cancelled.model.mode, "whistle");
    assert.deepEqual(cancelled.effects.filter(hasAction), []);
  }
  const request = step(selecting, { key: "x" }, sessions);
  assert.equal(request.model.visual, undefined);
  assert.deepEqual(
    request.effects.filter((e) => "run" in e),
    [],
  );
  const dialogs = request.effects.filter((e) => "overlay" in e);
  assert.equal(dialogs.length, 1);
  assert.equal(dialogs[0].overlay.mod, "confirm");
  assert.deepEqual(selectedRows(confirmedSessions(request)), ["a", "s"]);
  for (const change of [
    { spaceRows: ["a", "s", "c", "b"] },
    { project: "/project" },
    { focused: { ...world.focused, space: "a" } },
    { spaces: sessions.spaces.slice(1) },
    { foldedProjects: ["/project", "/folded"] },
    { configFiles: { defaults, user: '{"map":{"x":null}}' } },
  ]) {
    const stale = step(selecting, { command: "key-x" }, { ...sessions, ...change });
    assert.deepEqual(stale.effects.filter(hasAction), []);
    assert.equal(stale.handled, true);
  }
});

function edit(key: string, overrides: Partial<World> = {}, state: Partial<Model> = {}) {
  return overlay(step({ ...inSpaces, ...state }, { key }, { ...world, ...overrides }))?.props;
}

test("project edits only act on current targets", () => {
  assert.deepEqual(runs("spaces", "x", { spaceHover: "/project" }), []);
  assert.deepEqual(runs("spaces", "x", { spaceHover: "missing" }), []);
  assert.deepEqual(runs("spaces", "x", { project: "/project", spaceHover: "s" }), runs("spaces", "x"));
  assert.deepEqual(runs("spaces", "Sr", { spaceHover: "/project" }), []);
  for (const commands of [null, [{ name: "mod.open", args: [{ name: "name" }] }]]) {
    for (const [key, action] of [
      ["e", "Edit"],
      ["x", "Remove"],
    ]) {
      const menu = step(inSpaces, { key: "S" }, { ...world, commands });
      const pick = step(menu.model, { key }, { ...world, commands });
      assert.deepEqual(overlay(pick)?.props, { action, initial: "/project" });
      const empty = { ...world, commands, spaceRows: [] };
      const noRow = step(inSpaces, { key: "S" }, empty);
      for (const prefix of [menu, noRow]) {
        const lost = step(prefix.model, { key }, empty);
        assert.deepEqual(lost.effects.filter(hasAction), []);
      }
    }
  }
  assert.deepEqual(runs("tabs", "x", { ...tabs, tabHover: "hidden" }), []);
  for (const keys of ["x", "Tx"]) {
    assert.deepEqual(runs("tabs", keys, { ...tabs, tabHover: "a" }), [{ run: "tab.close", args: { id: "a" } }]);
  }
  assert.deepEqual(edit("n", { spaceHover: "s" }), { action: "New session", target: "/project" });
  assert.deepEqual(edit("e"), { action: "Edit session", target: "s" });
  assert.deepEqual(edit("E", { spaceHover: "/project" }), { action: "Edit", target: "/project" });
  assert.equal(edit("e", { spaceHover: "missing" }), undefined);
  assert.equal(edit("e", { project: "/project", spaceHover: "s", foldedProjects: ["/project"] }), undefined);
  assert.equal(edit("e", { spaceRows: [] }), undefined);
  assert.equal(edit("e", {}, { field: "main" }), undefined);
  assert.equal(edit("e", {}, { mode: "type" }), undefined);
  assert.equal(edit("e", {}, { resize: { kind: "sidebar", id: "sidebar", px: 24 } }), undefined);
  assert.equal(edit("e", { configFiles: { defaults, user: '{"map":{"e":null}}' } }), undefined);
  assert.equal(edit("E", { configFiles: { defaults, user: '{"map":{"Shift-e":null}}' } }), undefined);
  const noExpand = step(
    inSpaces,
    { key: "shift-tab" },
    {
      ...world,
      project: "/project",
      foldedProjects: ["/project"],
      configFiles: { defaults, user: '{"map":{"Shift-Tab":null}}' },
    },
  );
  assert.equal(
    noExpand.effects.some((e) => "setShared" in e && e.setShared === "nix-whistle.folded-projects"),
    false,
  );
  assert.deepEqual(runs("spaces", "E", { configFiles: { defaults, user: '{"map":{"E":["Help","app.help"]}}' } }), [
    { run: "app.help", args: {} },
  ]);
});
