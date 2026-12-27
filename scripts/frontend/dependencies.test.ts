import { expect, test } from "bun:test";
import { dependencies, violations } from "./dependencies";

function inspect(sources: Record<string, string>) {
  return violations(new Map(Object.entries(sources).map(([path, text]) => [path, dependencies(path, text)])));
}

test("contracts cannot point back to a view, even through erased imports or re-exports", () => {
  const issues = inspect({
    "types/whistle.ts": 'export type { Model } from "../addons/nix-whistle/model.js";',
    "addons/nix-whistle/model.ts": 'type K = import("../../types/whistle.js").KeynavEntry;',
    "mods/machine-add/herd.ts": 'import type Owner from "./main.js";',
  });
  expect(issues).toContainEqual(expect.stringContaining("types/whistle.ts -> addons/nix-whistle/model.ts."));
  expect(issues).toContainEqual(expect.stringContaining("Dependency cycle:"));
  expect(issues).toContainEqual(expect.stringContaining("herd.ts -> mods/machine-add/main.ts."));
});

test("routing may depend on host types but cannot load the host through a shared helper", () => {
  const sources = {
    "addons/nix-whistle/router.ts": 'import { run } from "./shared/json.js";',
    "shared/json.ts": 'import type { exec } from "herdr";',
  };
  expect(inspect(sources)).toEqual([]);
  sources["shared/json.ts"] = 'export { exec as run } from "herdr";';
  expect(inspect(sources)).toContainEqual(expect.stringContaining("router.ts -> shared/json.ts -> herdr."));
});

test("a connection can use erased host types but cannot import a live adapter", () => {
  const path = "mods/machine-add/ssh/connections.ts";
  expect(inspect({ [path]: 'import type { hc } from "herdr";' })).toEqual([]);
  // With verbatimModuleSyntax this form emits an empty import at runtime.
  for (const source of ['import { type hc } from "herdr";', 'const host = import("herdr");']) {
    expect(inspect({ [path]: source })).toContainEqual(expect.stringContaining("connections.ts -> herdr."));
  }
});

test("presentation consumes decisions from navigation, focus and bindings", () => {
  const issues = inspect({
    "shared/automations/panel/form.ts": 'import type { Panel } from "./view.js";',
    "shared/automations/panel/rule-list.ts": 'import { readTextFile } from "herdr";',
    "frame/settings/pages/herd/inventory.ts": 'import { hc } from "herdr";',
    "mods/sheet-tabs/geometry.ts": 'import { window } from "herdr";',
    "shared/projects/dialog/form.ts": 'import { readProjects } from "../configuration.js";',
    "shared/projects/configuration.ts": 'import { readTextFile } from "herdr";',
    "shared/projects/dialog/submit.ts": 'import type { ProjectEditor } from "./editor.js";',
    "shared/input/selection.ts": 'import { div } from "gpui-kit";',
    "mods/prs/pages/controls.ts": 'import { patchHeight } from "../render/diff/geometry.js";',
    "mods/prs/session/pulls.ts": 'import type { Page } from "../pages/navigation.js";',
    "mods/prs/pages/text.ts": 'import { shared } from "herdr";',
    "addons/nix-whistle/modes/blocks.ts": 'import { guide } from "../publication/guide.js";',
  });
  expect(issues).toContainEqual(expect.stringContaining("Pass actions from the panel"));
  expect(issues).toContainEqual(expect.stringContaining("rule-list.ts -> herdr."));
  expect(issues).toContainEqual(expect.stringContaining("selection.ts -> gpui-kit."));
  expect(issues).toContainEqual(expect.stringContaining("geometry.ts -> herdr."));
  expect(issues).toContainEqual(expect.stringContaining("form.ts -> shared/projects/configuration.ts -> herdr."));
  expect(issues).toContainEqual(expect.stringContaining("submit.ts -> shared/projects/dialog/editor.ts."));
  expect(issues).toContainEqual(expect.stringContaining("inventory.ts -> herdr."));
  expect(issues).toContainEqual(expect.stringContaining("Keep page state"));
  expect(issues).toContainEqual(expect.stringContaining("Return pull data"));
  expect(issues).toContainEqual(expect.stringContaining("pages/text.ts -> herdr."));
  expect(issues).toContainEqual(expect.stringContaining("Derive published labels"));
});

test("a helper cannot hide a reverse dependency on presentation or the host", () => {
  const issues = inspect({
    "addons/nix-whistle/anchor.ts": 'export type { Guide } from "./publication/guide.js";',
    "addons/nix-whistle/modes/blocks.ts": 'import type { Guide } from "../anchor.js";',
    "addons/nix-whistle/bindings/commands.ts": 'import { hc } from "herdr";',
    "mods/prs/pages/controls.ts": 'import type { Box } from "../checkout.js";',
    "mods/prs/checkout.ts": 'export type { Box } from "./render/diff/geometry.js";',
    "shared/whistle/keys.ts": 'export { reviewHelp } from "./presentation/pull-requests.js";',
    "mods/prs/pages/rows.ts": 'import { reviewHelp } from "../../../shared/whistle/keys.js";',
    "addons/nix-whistle/focus/keyboard.ts": 'import type { Bar } from "../../../shared/whistle/presentation/bar.js";',
    "types/pulls.ts": 'import "../shared/desktop/host-options.js";',
  });
  expect(issues).toContainEqual(
    expect.stringContaining("blocks.ts -> addons/nix-whistle/anchor.ts -> addons/nix-whistle/publication/guide.ts."),
  );
  expect(issues).toContainEqual(expect.stringContaining("commands.ts -> herdr."));
  expect(issues).toContainEqual(
    expect.stringContaining("controls.ts -> mods/prs/checkout.ts -> mods/prs/render/diff/geometry.ts."),
  );
  expect(issues).toContainEqual(
    expect.stringContaining("rows.ts -> shared/whistle/keys.ts -> shared/whistle/presentation/pull-requests.ts."),
  );
  expect(issues).toContainEqual(expect.stringContaining("keyboard.ts -> shared/whistle/presentation/bar.ts."));
  expect(issues).toContainEqual(expect.stringContaining("types/pulls.ts -> shared/desktop/host-options.ts."));
});
