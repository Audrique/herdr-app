import { sessionStacks } from "../../../../defaults/mods/prs/review/drafts.ts";
import { required } from "../fixtures/panel";
import { fork, repo } from "../fixtures/pulls";
import { foundation, middle, top } from "../fixtures/stacks";
import { expect, test } from "bun:test";

test("a suggestion follows branch targets from top to trunk, independent of fetch or PR number order", () => {
  const chain = [{ ...top, number: 8 }, foundation, middle];
  const stacks = sessionStacks(chain, repo.toLowerCase());
  expect(stacks.size).toBe(3);
  const stack = required(stacks.get(10));
  expect(stack).toBe(required(stacks.get(8)));
  expect(stack.number).toBeNull();
  expect(stack.base).toBe("master");
  expect(stack.layers.map((l) => [l.pr.number, l.position])).toEqual([
    [8, 3],
    [11, 2],
    [10, 1],
  ]);
  expect(stack.layers).toMatchObject([
    { above: false, below: true },
    { above: true, below: true },
    { above: true, below: false },
  ]);
  expect(sessionStacks(chain.reverse(), repo).get(11)?.key).toBe(stack.key);
});

test("no stack suggestion for siblings, forks, cycles, stale refs, competing parents, or closed layers", () => {
  for (const list of [
    [foundation, { ...middle, baseRefName: "master" }],
    [foundation, { ...middle, headRepository: fork.headRepository }],
    [foundation, { ...middle, headRepository: null }],
    [foundation, { ...middle, baseRefOid: "stale" }],
    [foundation, { ...middle, state: "MERGED" }],
    [foundation, { ...middle, state: "CLOSED" }],
    [foundation, { ...middle, baseRefName: "PARENT" }],
    [{ ...foundation, baseRefName: "topic", baseRefOid: "b" }, middle],
    [foundation, middle, { ...middle, number: 55, headRefName: "sibling" }],
    [foundation, middle, { ...foundation, number: 55, baseRefName: "release" }],
  ]) {
    expect(sessionStacks(list, repo).size).toBe(0);
  }
});

test("actual stack positions survive partial session visibility and cannot be folded into another suggestion", () => {
  const stack = { number: 31, size: 4, base: { ref: "release" } };
  const known = { ...middle, stack: { ...stack, position: 2 } };
  const fourth = { ...top, stack: { ...stack, position: 4 } };
  const map = sessionStacks([known, foundation, fourth], repo);
  expect(map.has(10)).toBe(false);
  expect(map.get(11)).toMatchObject({ number: 31, size: 4, base: "release" });
  expect(map.get(11)?.layers.map((l: { position: number }) => l.position)).toEqual([4, 2]);
  expect(map.get(11)?.layers).toMatchObject([
    { above: false, below: false },
    { above: false, below: false },
  ]);
  expect(sessionStacks([known, { ...fourth, stack: known.stack }], repo).size).toBe(0);
  expect(sessionStacks([known, { ...fourth, stack: { ...fourth.stack, size: 6 } }], repo).size).toBe(0);
  expect(sessionStacks([{ ...known, stack: { ...known.stack, position: 0 } }, foundation], repo).size).toBe(0);
});

test("GitHub can retain a merged base layer after its branch disappears", () => {
  const stack = { number: 7, size: 2, base: { ref: "master" } };
  const lower = { ...foundation, state: "MERGED", headRepository: null, stack: { ...stack, position: 1 } };
  const upper = { ...middle, stack: { ...stack, position: 2 } };
  const map = sessionStacks([lower, upper], repo);
  expect(map.get(10)).toBe(map.get(11));
  expect(map.get(10)?.layers).toMatchObject([
    { position: 2, below: true, pr: { state: "OPEN" } },
    { position: 1, above: true, pr: { state: "MERGED" } },
  ]);
  const remaining = { ...lower, stack: { ...lower.stack, size: 1 } };
  expect(sessionStacks([remaining], repo).get(10)?.size).toBe(1);
});
