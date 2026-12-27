import { entries, inline, reader, timeline } from "../fixtures/conversation.ts";
import { service } from "../fixtures/github.ts";
import { pr, repo } from "../fixtures/pulls.ts";
import { expect, test } from "bun:test";
import { rejects } from "node:assert/strict";

test("one GitHub timeline reads stable comment IDs and submitted reviews, including a real pagination cursor", async () => {
  const { api, calls } = service(
    timeline([...entries, entries[0], { ...entries[1], state: "PENDING", submittedAt: null }], "older"),
  );
  const before = "@a+/cursor==";
  const page = await api.timeline(pr, before);
  expect(page.before).toBe("older");
  expect(page.items.map(({ id }) => id)).toEqual(["c1", "review", "c2"]);
  expect(page.items[1]).toMatchObject({ review: "APPROVED", createdAt: entries[1].submittedAt });
  expect(calls).toHaveLength(1);
  expect(calls[0].slice(0, 5)).toEqual(["gh", "api", "--hostname", "github.com", "graphql"]);
  const query = calls[0][6];
  expect(query).toContain("timelineItems(last: 30, before: $before");
  expect(query).toContain("ISSUE_COMMENT, PULL_REQUEST_REVIEW");
  expect(query).toContain("submittedAt");
  expect(query).not.toContain(before);
  expect(calls[0].slice(-2)).toEqual(["-f", `before=${before}`]);
});

test("incomplete or stale timelines are not presented as an empty discussion", async () => {
  const valid = timeline(entries);
  for (const invalid of [
    { ...valid, headRefOid: "moved" },
    { ...valid, baseRefOid: "retargeted" },
    { ...valid, timelineItems: { ...valid.timelineItems, pageInfo: { hasPreviousPage: true } } },
    timeline([{ ...entries[0], id: null }]),
    timeline([{ ...entries[1], submittedAt: null }]),
    timeline([{ ...entries[1], submittedAt: "not a date" }]),
  ]) {
    await rejects(service(invalid).api.timeline(pr));
  }
});

test("checks and inline thread errors do not hide the rest of a conversation", async () => {
  for (const [unavailable, message] of [
    ["checks", "Checks and review status unavailable"],
    ["timeline", "Comments and reviews unavailable"],
    ["inline", "Inline comments unavailable"],
  ]) {
    const { rows, page, calls } = await reader({ unavailable });
    expect(page.error).toBeFalsy();
    expect(rows.some(({ text }) => text?.includes(message))).toBeTrue();
    expect(rows.some(({ id }) => id === "post:c2")).toBe(unavailable !== "timeline");
    expect(rows.some(({ id }) => id === "inline:21")).toBe(unavailable !== "inline");
    expect(rows.some(({ id }) => id === "body")).toBeTrue();
    expect(calls.map((args) => args[3])).toContain(
      `repos/${repo}/pulls/${pr.number}/comments?per_page=100&sort=created&direction=desc`,
    );
    expect(page.groups).toEqual(unavailable === "inline" ? null : [[inline[1], inline[0]]]);
  }
});

test("the limits on checks and inline history are visible and checks expand from their heading", async () => {
  const { panel, page, cx } = await reader();
  const checks = Array.from({ length: 100 }, (_, i) => ({ id: `run-${i}`, name: `Test ${i}`, conclusion: "SUCCESS" }));
  if (!page.activity) {
    throw new Error("Missing check rollup");
  }
  page.activity.statusCheckRollup = checks;
  page.activity.checkCount = 106;
  page.groups = Array.from({ length: 100 }, (_, i) => [{ ...inline[1], id: 1000 + i }]);
  const rows = panel.rows(page);
  expect(rows.some(({ text }) => text?.includes("100 inline comments"))).toBeTrue();
  expect(rows.find(({ id }) => id === "checks")).toMatchObject({ tag: "100 of 106 shown", collapsed: true });
  page.at = page.selection.reconcile(rows, page.at);
  panel.pick(page, "checks", cx);
  expect(panel.rows(page).filter((row) => row.id?.startsWith("check:"))).toHaveLength(100);
});
