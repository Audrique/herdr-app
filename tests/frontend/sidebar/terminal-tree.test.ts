import { expect, test } from "bun:test";
import { liveFamilies } from "../../../defaults/shared/desktop/terminal-tree.ts";

function row(address: string, parent: string, state = "live") {
  return { address, parent, state };
}

test("the sidebar and picker use the same live helper order, excluding detached and dead branches", () => {
  const agent = row("a", "parent");
  const child = row("b", "a");
  const sibling = row("c", "parent");
  const family = liveFamilies([agent, row("old", "a", "exited"), sibling, row("remote", "old"), child]);
  expect(family("parent")).toEqual([
    { terminal: agent, lines: ["├"] },
    { terminal: child, lines: ["│", "└"] },
    { terminal: sibling, lines: ["└"] },
  ]);
  expect(family("a")).toEqual([{ terminal: child, lines: ["└"] }]);
  expect(family("missing")).toEqual([]);
});

test("inconsistent snapshots cannot duplicate or recurse through a live root", () => {
  const rows = [row("a", "b"), row("b", "a"), row("a", "b")];
  const family = liveFamilies(rows);
  expect(family("a").map(({ terminal }) => terminal.address)).toEqual(["b"]);
  expect(family("b").map(({ terminal }) => terminal.address)).toEqual(["a"]);
});
