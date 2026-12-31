import { defaults } from "../../fixtures/whistle";
import { test } from "bun:test";
import type { World } from "../../../../defaults/addons/nix-whistle/model";
import assert from "node:assert/strict";
import { start } from "../../../../defaults/addons/nix-whistle/model";
import { step } from "../../../../defaults/addons/nix-whistle/router";
import {
  clickGuide,
  full,
  guideProps,
  managed,
  maybeGuide,
  navigation,
  review,
  runs,
  shortcutGuide,
  takesInput,
  utility,
  world,
} from "./fixtures";

type PrView = NonNullable<World["prView"]>;

const { layout } = utility("prs");

const prView = { page: "diff", lines: 2 };

function actions(keys: string | Array<string>, context: Partial<World>) {
  return runs("prs", keys, { ...context, layout }).map(({ run }) => {
    assert.match(run, /^prs\.keynav-/);
    return run.slice("prs.keynav-".length);
  });
}

test("PR selection and review use field-specific keys and custom aliases", () => {
  const focused = { layout, prView: { page: "list", lines: 0, action: "merge" as const } };
  assert.deepEqual(actions("m", focused), ["merge-options"]);
  assert.ok(shortcutGuide("prs", focused)[0].rows.some((row) => row.shortcut === "m"));
  const popup = { layout, prView: { page: "batch", lines: 0, popup: true } };
  assert.deepEqual(actions("x", popup), ["close-popup"]);
  assert.ok(shortcutGuide("prs", popup)[0].rows.some((row) => row.shortcut === "x"));
  const selecting = { layout, prView: { page: "list", lines: 0, pulls: 2 } };
  assert.deepEqual(actions(["space", "m", "x"], selecting), ["skip", "merge-options", "close-selection"]);
  assert.equal(shortcutGuide("prs", selecting)[0].title, "Pull requests · Visual Line");
  assert.deepEqual(actions("C", { prView }), []);
  assert.deepEqual(actions("c", { prView }), ["comment"]);
  assert.deepEqual(actions(["pageup", "pagedown"], full), ["page-up", "page-down"]);
  const custom = { layout, prView, ...managed };
  assert.deepEqual(actions("[],.cCymvVw", custom), ["previous-file", "next-file", "comment", "visual"]);
  const result = clickGuide({ field: "prs" }, custom);
  const rows = guideProps(result).whistleGuide[0].rows;
  assert.ok(rows.some((r) => r.shortcut === "." && r.label === "Next file"));
  assert.ok(!rows.some((r) => r.shortcut === "]"));
  const navKeys = navigation(result);
  assert.deepEqual([navKeys.next, navKeys.comment, navKeys.merge, navKeys.visual], [".", "y", "", "w"]);
});

test("the toolbar uses one alias and the guide shows every available alias", () => {
  const aliasKeys = JSON.stringify({
    review: { "next-file": [".", "]"], "previous-file": [",", "["], "next-hunk": ["F7", "}"] },
    resize: { left: [",", "h"], right: [".", "l"] },
  });
  const withAliases = (user: string | null) =>
    clickGuide(
      { field: "prs" },
      { layout, prView: { ...prView, hunks: true }, configFiles: { defaults, user, bindings: aliasKeys } },
    );
  const aliases = withAliases(null);
  const compact = navigation(aliases);
  assert.deepEqual([compact.previous, compact.next, compact.after], [",", ".", "F7"]);
  assert.equal(compact.resizePane, ",/j/k/.");
  assert.equal(compact.resizeSidebar, ",/.");
  const sections = guideProps(aliases).whistleGuide;
  assert.ok(sections[0].rows.some((r) => r.shortcut === ". / ]" && r.label === "Next file"));
  assert.ok(sections.some((s) => s.rows.some((r) => r.shortcut === ", / h / . / l")));
  const fallback = withAliases('{"map":{".":null}}');
  assert.equal(navigation(fallback).next, "]");
  const fallbackRows = guideProps(fallback).whistleGuide[0].rows;
  assert.ok(fallbackRows.some((r) => r.shortcut === "]" && r.label === "Next file"));
});

test("the diff guide hands input to the editor", () => {
  const guide = shortcutGuide("prs", { layout, prView });
  assert.equal(guide[0].title, "Pull requests · Diff");
  assert.ok(guide[0].rows.some((row) => row.shortcut === "]" && row.label === "Next file"));
  assert.ok(guide[0].rows.some((row) => row.label === "Cancel selection"));
  assert.equal(
    shortcutGuide("prs", { layout, prView: { page: "browse", lines: 0 } })[0].title,
    "Pull requests · File browser",
  );
  assert.equal(maybeGuide("prs", { layout, prView }, { utilityInput: "prs" }), undefined);
  const delayed = clickGuide({ field: "prs", utilityInput: "prs" }, { layout, prView });
  assert.ok(!delayed.effects.some(takesInput));
});

const section = (page: string, action?: PrView["action"], user?: string) =>
  shortcutGuide("prs", { layout, prView: { page, action, lines: 0 }, configFiles: { defaults, user } })[0];

const offers = (page: string, action: PrView["action"], key: string, user?: string) =>
  section(page, action, user).rows.some((row) => row.shortcut === key);

test("the guide offers only actions available for the current PR page", () => {
  for (const [page, name] of [
    ["list", "Session list"],
    ["files", "Files changed"],
    ["detail", "Conversation"],
    ["merge", "Merge options"],
    ["stack", "Stack"],
    ["edit", "Links and comments"],
    ["review", "Review and handoff"],
  ]) {
    const current = section(page);
    assert.equal(current.title, `Pull requests · ${name}`);
    assert.equal(current.here, true);
  }
  assert.ok(section("detail", "return").rows.some((r) => r.shortcut === "Enter" && r.label.includes("Return")));
  assert.ok(!offers("detail", "loading", "f"));
  assert.ok(offers("detail", "merge", "m"));
  assert.ok(!offers("detail", undefined, "m"));
  assert.ok(!offers("detail", "merge", "m", '{"map":{"m":null}}'));
  assert.ok(offers("detail", "merge", "R"));
  assert.ok(!offers("detail", "merge", "R", '{"map":{"R":null}}'));
  assert.ok(!offers("stack", "extend", "G Enter"));
  assert.ok(!offers("stack", undefined, "G Enter"));
  assert.ok(section("stack", "extend").rows.some((row) => row.label.includes("additions")));
  assert.ok(section("stack", "create").rows.some((row) => row.label.includes("creating")));
  assert.ok(section("browse", "batches").rows.some((row) => row.label.includes("batch")));
  assert.ok(!section("browse").rows.some((row) => row.label.includes("batch")));
});

const configFiles = {
  defaults,
  user: '{"map":{"]":null,"f":["Find help","app.help",{"text":"private argument"}]},"keys":{"down":["z"]}}',
};

test("published aliases and help respect native reservations without copying private arguments", () => {
  const nav = (user?: string) =>
    navigation(
      step(
        { ...start(), mode: "whistle", field: "prs" },
        { tick: true },
        { ...world, layout, prView, configFiles: { defaults, user } },
      ),
    );
  assert.equal(nav().next, "]");
  assert.equal(nav().refresh, "R");
  assert.equal(nav('{"map":{"R":null}}').refresh, "");
  assert.equal(nav('{"map":{"v":null}}').visual, "V");
  const keys = nav(configFiles.user);
  assert.equal(keys.next, "");
  assert.equal(keys.files, "");
  assert.equal(keys.move, "z/k");
  assert.ok(!JSON.stringify(keys).includes("private argument"));

  const changed = shortcutGuide("prs", { layout, prView, configFiles });
  assert.ok(!changed[0].rows.some((row) => row.shortcut === "]" || row.shortcut === "f"));
  assert.ok(changed[0].rows.some((row) => row.shortcut.startsWith("z /")));
  assert.ok(changed.flatMap((g) => g.rows).some((row) => row.shortcut === "f" && row.label === "Find help"));
  assert.ok(!JSON.stringify(changed).includes("private argument"));
});

const onRow = (row?: PrView["row"]) =>
  shortcutGuide("prs", { layout, prView: { page: "diff", lines: 0, hunks: false, row } })[0].rows;

test("non-code rows do not advertise line comments or range selection", () => {
  assert.ok(!onRow().some((r) => r.shortcut === "}" || r.shortcut === "{"));
  assert.ok(onRow("thread").some((r) => r.label === "Open the selected thread"));
  assert.ok(onRow("back").some((r) => r.label === "Return to Files changed"));
  for (const row of ["heading", "thread", "back"] as const) {
    assert.ok(!onRow(row).some((r) => /comment on|Visual Line/i.test(r.label)));
  }
});

test("explicitly mapped, disabled and editing keys take precedence over review", () => {
  for (const key of review) {
    const bindings = (action: unknown) => ({
      layout,
      configFiles: { defaults, user: JSON.stringify({ map: { [key]: action } }) },
    });
    assert.deepEqual(runs("prs", [key], bindings(null)), []);
    assert.deepEqual(runs("prs", [key], bindings(["Help", "app.help"])), [{ run: "app.help", args: {} }]);
    assert.deepEqual(runs("prs", [key], { layout }, { utilityInput: "prs" }), []);
  }
});

test("the active guide resolves row edges, region keys and refresh after remaps and unbinds", () => {
  const custom = {
    ...full,
    layout,
    prView: { page: "files", lines: 0, row: "tabs" as const },
  };
  const rows = shortcutGuide("prs", custom)[0].rows;
  assert.ok(rows.some(({ shortcut }) => shortcut === "1 / 9"));
  assert.ok(rows.some(({ shortcut }) => shortcut.includes("Tab")));
  assert.ok(!rows.some(({ label }) => label.includes("draft")));
  const hidden = { ...custom, configFiles: { ...full.configFiles, user: '{"map":{"1":null,"9":null}}' } };
  assert.ok(!shortcutGuide("prs", hidden)[0].rows.some(({ label }) => label.includes("end of this row")));
  assert.deepEqual(actions(["1", "9", "tab", "shift-tab"], custom), [
    "row-start",
    "row-end",
    "next-region",
    "previous-region",
  ]);
  assert.deepEqual(actions(["1", "9"], hidden), []);
});

test("a held activation does not act again in a confirmation or a newly selected field", () => {
  for (const [pick, close] of [
    ["enter", "x"],
    ["w", "d"],
  ]) {
    const bindings = JSON.stringify({ movement: { pick: [pick] }, actions: { close: [close] } });
    const current = { ...world, layout, configFiles: { defaults, user: null, bindings } };
    const field = { ...start(), mode: "whistle" as const, field: "prs" };
    for (const key of [pick, close]) {
      const out = step(field, { key, repeat: true }, current);
      assert.equal(out.handled, true);
      assert.ok(!out.effects.some((e) => "run" in e || "overlay" in e));
    }
    assert.deepEqual(actions([pick], current), ["pick"]);
  }
});

test("the guide distinguishes a horizontal draft row and a focused popup close button", () => {
  const draft = shortcutGuide("prs", { layout, prView: { page: "edit", row: "buttons", lines: 0 } })[0];
  assert.ok(draft.rows.some(({ shortcut, label }) => shortcut.includes("h") && label === "Choose a comment action"));
  assert.ok(!draft.rows.some(({ label }) => label === "Move through comments and actions"));
  const confirm = shortcutGuide("prs", {
    layout,
    prView: { page: "confirm-action", row: "toolbar", popup: true, lines: 0 },
  })[0];
  assert.ok(confirm.rows.some(({ shortcut, label }) => shortcut === "Enter" && label === "Close without submitting"));
});
