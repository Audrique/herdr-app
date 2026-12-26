import { expect, test } from "bun:test";
import { emitted, frontendSources, installedModules, planBundle, standaloneHelpers } from "./bundle";
import { frontend } from "./frontend";

const sources = frontendSources();
const copies = await standaloneHelpers();
test.each(sources)("bundled module %s belongs to its TypeScript project", (path) => {
  expect(path).toMatch(/\.m?ts$/);
  expect(() => frontend(path)).not.toThrow();
});

test("views get their transitive helpers without installing unrelated operations", () => {
  const modules = new Map(sources.map((path) => [emitted(path), copies.get(emitted(path)) ?? frontend(path)]));
  const installed = installedModules(modules);
  expect(installed.get("addons/nix-space-create/main.js")).toBe("shared/project-dialog.js");
  expect(installed.get("frame/settings/dialog-keys.js")).toBe("shared/dialog-keys.js");
  expect(installed.get("mods/automations/keynames.js")).toBe("addons/nix-whistle/keynames.js");
  expect(installed.get("mods/automation-runner/checkout.js")).toBe("mods/prs/checkout.js");
  expect(installed.has("mods/automation-runner/github.js")).toBe(false);
  expect(installed.get("addons/nix-browser/panel.js")).toBe("addons/nix-browser/panel.js");
  expect(installed.get("mods/tasks/panel.js")).toBe("shared/automations/panel.js");
  modules.set("shared/unused.js", "");
  expect(() => installedModules(modules)).toThrow("Unused shared helper");
});

test("a shared entry can bring a cycle of helpers without overwriting a local file", () => {
  const modules = new Map([
    ["shared/dialog.js", 'import "./state.js";'],
    ["shared/state.js", 'import "./events.js";'],
    ["shared/events.js", 'import "./state.js";'],
  ]);
  const entries = new Map([["addons/new/main.js", "shared/dialog.js"]]);
  expect(planBundle(modules, entries).get("addons/new/events.js")).toBe("shared/events.js");
  modules.set("addons/new/state.js", "");
  expect(() => planBundle(modules, entries)).toThrow("shadows");
  modules.set("addons/new/main.js", "");
  expect(() => planBundle(modules, entries)).toThrow("Invalid entry");
});

test.each([
  "node:fs",
  "lodash",
  "./stale.js",
  "./thing.ts",
  "../other/secret.js",
  "./preview.mjs",
  String.raw`./a\b.js`,
])("QuickJS rejects an unavailable runtime import %s", (path) => {
  const mods = new Map([
    ["mods/demo/main.js", `import ${JSON.stringify(path)};`],
    ["mods/demo/preview.mjs", ""],
    ["mods/other/secret.js", ""],
  ]);
  expect(() => planBundle(mods)).toThrow("mods/demo/main.js");
});

test("Node helpers can use built-ins but cannot load QuickJS host APIs", () => {
  const files = new Map([["mods/runner/run.mjs", 'import "node:fs";']]);
  expect(planBundle(files).size).toBe(1);
  files.set("mods/runner/run.mjs", 'import "herdr";');
  expect(() => planBundle(files)).toThrow("herdr");
});

test("shared helper names are unique in the flat runtime lookup", () => {
  const sources = new Map([
    ["shared/left/key.js", ""],
    ["shared/right/key.js", ""],
  ]);
  expect(() => planBundle(sources)).toThrow("Duplicate shared module key.js");
});

test("copyable helpers retain their public exports and depend only on herdr", () => {
  const parser = new Bun.Transpiler({ loader: "js" });
  const expected = {
    keynav: [
      "V",
      "announce",
      "declared",
      "entered",
      "entry",
      "entryKey",
      "fieldKey",
      "isActive",
      "keepKeys",
      "move",
      "requestKey",
      "toTerminal",
    ],
    whistle: [
      "configOf",
      "eventsSince",
      "hintsOf",
      "matches",
      "offerMappings",
      "readConfig",
      "readEvents",
      "readHints",
      "readState",
      "readWhistle",
    ],
  };
  for (const [name, names] of Object.entries(expected)) {
    const file = `addons/nix-whistle/${name}.js`;
    const { imports, exports } = parser.scan(copies.get(file) ?? "");
    expect(imports.map(({ path }) => path)).toEqual(["herdr"]);
    expect(exports.sort()).toEqual(names);
  }
});
