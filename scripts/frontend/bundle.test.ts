import { bindOptions, readCommand } from "../../defaults/shared/desktop/options.ts";
import { visibleBlocks, visibleMod, visibleChildren, stackActive } from "../../defaults/shared/desktop/visibility.ts";
import { expect, test } from "bun:test";
import { emitted, frontendSources, installedModules, planBundle, bundle } from "./bundle";
import { transpileModule } from "./compiler";

const sources = frontendSources();
test.each(sources)("bundled module %s belongs to its TypeScript project", (path) => {
  expect(path).toMatch(/\.m?ts$/);
  expect(() => transpileModule(path)).not.toThrow();
});

test("views get their transitive helpers without installing unrelated operations", () => {
  const modules = new Map(sources.map((path) => [emitted(path), transpileModule(path)]));
  const installed = installedModules(modules);
  expect(bundle()).toEqual(installed);
  expect(installed.get("addons/nix-space-create/main.js")).toBe("addons/project-dialog.js");
  expect(installed.get("frame/settings/shared/input/dialog-keys.js")).toBe("shared/input/dialog-keys.js");
  expect(installed.get("mods/automations/shared/whistle/keys.js")).toBe("shared/whistle/keys.js");
  expect(installed.get("mods/automation-runner/shared/projects/checkout.js")).toBe("shared/projects/checkout.js");
  expect(installed.get("mods/sheet-side/shared/whistle/protocol.js")).toBe("shared/whistle/protocol.js");
  expect(installed.get("addons/nix-whistle-ui/shared/whistle/protocol.js")).toBe("shared/whistle/protocol.js");
  expect(installed.has("mods/automation-runner/github/client.js")).toBe(false);
  expect(installed.get("addons/nix-browser/panel.js")).toBe("addons/nix-browser/panel.js");
  expect(installed.get("mods/tasks/shared/automations/panel.js")).toBe("shared/automations/panel.js");
  modules.set("mods/prs/unreachable.js", "");
  expect(() => installedModules(modules)).toThrow("Unused bundled module mods/prs/unreachable.js");
  modules.delete("mods/prs/unreachable.js");
  modules.set("shared/unused.js", "");
  expect(() => installedModules(modules)).toThrow("Unused bundled module shared/unused.js");
});

test("a shared entry can bring a cycle of helpers without overwriting a local file", () => {
  const modules = new Map([
    ["addons/dialog.js", 'import "./shared/state.js";'],
    ["shared/state.js", 'import "./events.js";'],
    ["shared/events.js", 'import "./state.js";'],
  ]);
  const entries = new Map([["addons/new/main.js", "addons/dialog.js"]]);
  expect(planBundle(modules, entries).get("addons/new/shared/events.js")).toBe("shared/events.js");
  modules.set("addons/new/shared/state.js", "");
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
  const entries = new Map([["mods/runner/run.mjs", "mods/runner/run.mjs"]]);
  expect(planBundle(files, entries).size).toBe(1);
  files.set("mods/runner/run.mjs", 'import "herdr";');
  expect(() => planBundle(files, entries)).toThrow("herdr");
});

test("shared modules use their full path even when names coincide with local files", () => {
  const modules = new Map([
    ["mods/prs/main.js", 'import "./shared/review/state.js"; import "./pages/file.js";'],
    ["mods/prs/pages/file.js", 'import "../shared/input/state.js"; import "../state.js";'],
    ["shared/review/state.js", ""],
    ["shared/input/state.js", ""],
    ["mods/prs/state.js", ""],
  ]);
  const installed = planBundle(modules);
  expect(installed.get("mods/prs/shared/review/state.js")).toBe("shared/review/state.js");
  expect(installed.get("mods/prs/shared/input/state.js")).toBe("shared/input/state.js");
  expect(installed.get("mods/prs/state.js")).toBe("mods/prs/state.js");
  modules.delete("mods/prs/state.js");
  expect(() => planBundle(modules)).toThrow("missing local or shared module ../state.js");
});

test("utility visibility follows the selected stack child and all its ancestors", () => {
  const block = { id: "browser", type: "block", content: { mod: "nix-browser" } };
  const branch = { id: "pane", type: "column", children: [block] };
  const prs = { id: "prs", type: "block", content: { mod: "prs" }, hidden: false };
  const stack = { id: "utilities", type: "stack", active: "prs", children: [branch, prs] };
  expect(visibleMod(stack, "browser", "nix-browser")).toBe(false);
  expect(visibleMod(stack, "prs")).toBe(true);
  prs.hidden = true;
  expect(stackActive(stack)).toBe("pane");
  expect(visibleChildren(stack)).toEqual([branch]);
  expect([...visibleBlocks(stack)]).toEqual([block]);
  expect(visibleMod(stack, "browser", "nix-browser")).toBe(true);
  expect(visibleMod(stack, "browser")).toBe(false);
  expect(visibleMod({ ...stack, hidden: true }, "browser", "nix-browser")).toBe(false);
  expect(visibleMod({ ...stack, active: "gone" }, "browser", "nix-browser")).toBe(true);
  expect([...visibleBlocks({ ...stack, children: [prs] })]).toEqual([]);
});

test("layout options stay live and only valid overlay commands can dispatch", () => {
  let props: unknown = undefined;
  const closed: Array<string> = [];
  const options = bindOptions({ props: () => props, closeOverlay: (id) => closed.push(id) });
  options.dismiss();
  props = { overlay: 42, title: [] };
  expect(options.textOption("title")).toBeUndefined();
  options.dismiss();
  props = { overlay: "current", title: "Confirm" };
  expect(options.textOption("title")).toBe("Confirm");
  options.dismiss();
  expect(closed).toEqual(["current"]);
  expect(readCommand({ name: "command", args: ["argument"] })).toBeUndefined();
  expect(readCommand({ name: "" })).toBeUndefined();
  expect(readCommand({ name: "command" })).toEqual({ name: "command", args: {} });
});
