import { expect, test } from "bun:test";
import { violations } from "./dependencies";

test("Desktop connects the crates, the shell owns the VM and new leaves have no UI or peer dependencies", () => {
  const graph = new Map([
    ["herdr-app", new Set(["herdr-shell", "herdr-model", "gpui-pre-platform"])],
    ["herdr-shell", new Set(["gpui-pre", "quickjs-jit", "herdr-storage"])],
    ["herdr-model", new Set(["serde_json"])],
    ["herdr-storage", new Set(["serde"])],
  ]);
  expect(violations(graph)).toEqual([]);
  graph.set("new-crate", new Set(["gpui-pre", "herdr-model"]));
  graph.get("herdr-shell")?.add("gpui-pre-linux").add("new-crate");
  graph.get("herdr-app")?.add("quickjs-jit-runtime");
  expect(violations(graph).map((issue) => issue.split(".")[0])).toEqual([
    "herdr-app -> quickjs-jit-runtime",
    "herdr-shell -> gpui-pre-linux",
    "herdr-shell -> new-crate",
    "new-crate -> gpui-pre",
    "new-crate -> herdr-model",
  ]);
});
