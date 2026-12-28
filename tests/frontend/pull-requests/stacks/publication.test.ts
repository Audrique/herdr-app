import { mergeLayers } from "../../../../defaults/mods/prs/github/mutations.ts";
import { sessionStacks } from "../../../../defaults/mods/prs/review/drafts.ts";
import type { Detail } from "../../../../defaults/types/pulls.ts";
import { actionPanel } from "../fixtures/merge";
import { currentPage, required, visiblePage } from "../fixtures/panel";
import { fork, pull, repo, rest } from "../fixtures/pulls";
import { foundation, middle, stackMembers, top } from "../fixtures/stacks";
import { expect, test } from "bun:test";

test("creating a suggested GitHub stack confirms every layer bottom to top including drafts", async () => {
  const { panel, calls, pick, done, refreshed } = actionPanel((args) => {
    if (args.includes("POST")) {
      return { number: 41 };
    }
    const layer = required(stackMembers.find((pr) => args[3].endsWith(`/${pr.number}`)));
    return { ...rest(layer), draft: layer.isDraft };
  });
  pick("Preview stack");
  pick("Create stack on GitHub…");
  expect(calls).toHaveLength(0);
  const rows = panel.rows(currentPage(panel));
  expect(rows.slice(2, 5).map((r) => r.text?.split(" ")[0])).toEqual(["#10", "#11", "#12"]);
  pick("Create stack on GitHub");
  await done();
  expect(calls.slice(0, 3).map((args) => args[3])).toEqual([10, 11, 12].map((n) => `repos/${repo}/pulls/${n}`));
  expect(calls[3].slice(3)).toEqual([
    `repos/${repo}/stacks`,
    "-H",
    "X-GitHub-Api-Version: 2026-03-10",
    "--method",
    "POST",
    "-F",
    "pull_requests[]=10",
    "-F",
    "pull_requests[]=11",
    "-F",
    "pull_requests[]=12",
  ]);
  expect(refreshed()).toContain("Created GitHub stack #41");
});

export const baseStack = { number: 42, size: 2, base: { ref: "master" } };

export const baseLayer = { ...foundation, stack: { ...baseStack, position: 1 } };

export const liveTip = { ...middle, stack: { ...baseStack, position: 2 } };

const extension = {
  ...pull(13, "last", top.headRefName),
  state: "OPEN",
  headRefOid: "next",
  baseRefOid: top.headRefOid,
};

const additions: Array<ReturnType<typeof pull> & Pick<Detail, "stack">> = [baseLayer, liveTip, top, extension];

test("one preview combines native and proposed layers without changing native merge scope", () => {
  const stacks = sessionStacks([top, liveTip, extension, baseLayer], repo);
  const stack = required(stacks.get(13));
  expect(stack).toMatchObject({ number: 42, proposed: 2, size: 4 });
  expect(stack.layers.map((l) => [l.pr.number, l.position])).toEqual([
    [13, 4],
    [12, 3],
    [11, 2],
    [10, 1],
  ]);
  expect(stacks.get(10)).toBe(stack);
  expect(mergeLayers(liveTip, stack)).toEqual([baseLayer, liveTip]);
  expect(mergeLayers(extension, stack)).toEqual([extension]);
  const partial = required(sessionStacks([liveTip, top], repo).get(11));
  expect(partial).toMatchObject({ number: 42, proposed: 1, size: 3 });
  expect(partial.layers.map((l) => [l.pr.number, l.position])).toEqual([
    [12, 3],
    [11, 2],
  ]);
  expect(mergeLayers(liveTip, partial)).toEqual([]);
});

test("a stale stack map cannot substitute another layer in a merge", () => {
  const stack = required(sessionStacks([liveTip, baseLayer], repo).get(11));
  for (const lower of [
    { ...baseLayer, number: liveTip.number },
    { ...baseLayer, stack: { ...baseLayer.stack, number: 7 } },
    { ...baseLayer, stack: { ...baseLayer.stack, position: 2 } },
    { ...baseLayer, stack: { ...baseLayer.stack, size: 3 } },
    { ...baseLayer, stack: { ...baseLayer.stack, base: { ref: "other" } } },
  ]) {
    const layers = [stack.layers[0], { ...stack.layers[1], pr: lower }];
    expect(mergeLayers(liveTip, { ...stack, layers })).toEqual([]);
  }
});

test("siblings, ambiguous tips, moved refs, forks, cycles and non-tip targets cannot extend native stacks", () => {
  for (const list of [
    [baseLayer, liveTip, { ...top, baseRefName: baseLayer.headRefName, baseRefOid: baseLayer.headRefOid }],
    [baseLayer, liveTip, { ...top, baseRefOid: "moved" }],
    [liveTip, { ...top, headRepository: fork.headRepository }],
    [liveTip, { ...top, headRefName: "master" }],
    [liveTip, top, { ...top, number: 14, headRefName: "other" }],
    [liveTip, top, { ...liveTip, number: 14, stack: { ...liveTip.stack, number: 43 } }],
    [liveTip, top, { ...extension, baseRefOid: "moved" }],
    [liveTip, { ...top, state: "CLOSED" }],
    [{ ...liveTip, state: "MERGED" }, top],
  ]) {
    const map = sessionStacks(list, repo);
    expect([...map.values()].some((stack) => !!stack.proposed)).toBeFalse();
  }
});

test("adding two PRs to an existing stack pins its tip and sends only the additions in base-first order", async () => {
  const { panel, calls, pick, done, refreshed } = actionPanel((args) => {
    if (args.includes("POST")) {
      return { number: 42, pull_requests: additions.map(({ number }) => ({ number })) };
    }
    const layer = required(additions.find((layer) => args[3].endsWith("/" + layer.number)));
    return { ...rest(layer), draft: layer.isDraft, stack: layer.stack };
  });
  panel.session.pulls = additions;
  panel.session.review.associate([13]);
  const rows = panel.rows(currentPage(panel));
  expect(rows.filter((row) => row.banner)).toHaveLength(1);
  expect(rows[1]).toMatchObject({ title: "Preview stack", tag: "+2 new" });
  pick("Preview stack");
  expect(
    panel
      .rows(currentPage(panel))
      .filter((row) => row.proposed)
      .map((row) => row.pr?.number),
  ).toEqual([13, 12]);
  pick("Add to stack #42…");
  expect(currentPage(panel).at).toBe(0);
  expect(panel.rows(currentPage(panel))[1].text).toContain("above #11");
  pick("Cancel");
  pick("Add to stack #42…");
  expect(calls).toHaveLength(0);
  pick("Add to stack #42");
  await done();
  expect(calls.slice(0, 3).map((args) => args[3])).toEqual([12, 13, 11].map((n) => `repos/${repo}/pulls/${n}`));
  expect(calls[3].slice(3)).toEqual([
    `repos/${repo}/stacks/42/add`,
    "-H",
    "X-GitHub-Api-Version: 2026-03-10",
    "--method",
    "POST",
    "-F",
    "pull_requests[]=12",
    "-F",
    "pull_requests[]=13",
  ]);
  expect(refreshed()).toBe("Added 2 PRs to GitHub stack #42.");
});

test("stack append stops on stale tip, changed membership or navigation and never retries uncertain writes", async () => {
  for (const cause of ["tip", "revision", "joined", "unlink", "session", "conflict", "order", "wrong stack"]) {
    const { panel, calls, pick, done, refreshed, switchSession, cx } = actionPanel((args) => {
      if (args.includes("POST")) {
        if (cause === "conflict") {
          throw new Error("409 Conflict");
        }
        return {
          number: cause === "wrong stack" ? 77 : 42,
          pull_requests: cause === "order" ? [baseLayer, liveTip, extension, top] : additions,
        };
      }
      const layer = required(additions.find((layer) => args[3].endsWith("/" + layer.number)));
      const response = { ...rest(layer), draft: layer.isDraft, stack: layer.stack };
      if (cause === "tip" && layer === liveTip) {
        response.stack = { ...liveTip.stack, size: 3 };
      }
      if (cause === "revision" && layer === extension) {
        response.head.sha = "changed";
      }
      if (cause === "joined" && layer === top) {
        response.stack = { ...baseStack, position: 1 };
      }
      if (cause === "unlink") {
        panel.session.review.update(13, (entry) => {
          entry.reason = "Hidden";
        });
      }
      if (cause === "session") {
        switchSession();
      }
      return response;
    });
    panel.session.pulls = additions;
    panel.session.review.associate([13]);
    pick("Preview stack");
    pick("Add to stack #42…");
    pick("Add to stack #42");
    await done();
    panel.publish(visiblePage(panel, "confirm-action"), cx);
    await done();
    expect(calls.filter((args) => args.includes("POST"))).toHaveLength(
      ["conflict", "order", "wrong stack"].includes(cause) ? 1 : 0,
    );
    expect(refreshed()).toBeUndefined();
    if (cause !== "session") {
      expect(currentPage(panel).error).toContain("Check GitHub");
    }
  }
});
