import { Review, neighbors, reported } from "../../../../defaults/mods/prs/review/drafts.ts";
import { place, view } from "../fixtures/panel";
import { child, draft, fork, parent, pr, repo, store } from "../fixtures/pulls";
import { expect, test } from "bun:test";

test("session icons prioritize linked open, draft, closed, then merged regardless of list order", () => {
  const sharedState = new Map<string, unknown>();
  const { panel } = view({
    shared: (key: string) => sharedState.get(key),
    setShared: (key: string, value: unknown) => {
      sharedState.set(key, value);
    },
  });
  place(panel, { kind: "list" });
  panel.session.checkout = new Review(store(), "s", repo);
  panel.session.review.associate([10, 11, 12, 14]);
  panel.session.pulls = [
    { ...parent, state: "MERGED" },
    { ...pr, state: "CLOSED", isDraft: true },
    { ...child, state: "OPEN", isDraft: true },
    { ...pr, number: 14, state: "OPEN", mergeable: "CONFLICTING" },
    { ...fork, state: "OPEN" },
  ];
  for (const [number, color] of [
    [14, "ansi2"],
    [12, "muted"],
    [11, "ansi1"],
    [10, "ansi5"],
  ] as const) {
    expect(panel.sessionColor()).toBe(color);
    expect(sharedState.get("prs.session-colors")).toEqual({ s: color });
    panel.session.pulls.reverse();
    panel.session.review.update(number, (entry) => {
      entry.reason = "Hidden";
    });
  }
  expect(panel.sessionColor()).toBeUndefined();
  expect(sharedState.get("prs.session-colors")).toEqual({});
});

test("reported PRs belong to the closest session pane, not a parent in another session", () => {
  const terminals = [
    { address: "a", labels: { "herdr.pr.10": parent.url } },
    {
      address: "b",
      parent: "a",
      labels: { "herdr.pr.11": pr.url, "herdr.pr.12": "https://github.com/other/repo/pull/12" },
    },
    { address: "c", parent: "b", labels: { "herdr.pr.12": child.url } },
    { address: "d", parent: "d", labels: { "herdr.pr.13": fork.url } },
  ];
  const panes = [
    { terminal: "a", tab: "x" },
    { terminal: "c", tab: "y" },
  ];
  expect([...reported({ tabs: [{ id: "x" }] }, panes, terminals, repo)]).toEqual([10, 11]);
  expect([...reported({ tabs: [{ id: "y" }] }, panes, terminals, repo)]).toEqual([12]);
});

test("stack links and session matching respect the source repository and explicit removal", () => {
  const db = store();
  const r = new Review(db, "session", repo);
  const pulls = [child, fork, pr, parent];
  expect(neighbors(pr, pulls, repo)).toEqual([
    { label: "Next", pr: child },
    { label: "Base", pr: parent },
  ]);
  expect(neighbors(child, pulls, repo)).toEqual([{ label: "Base", pr }]);
  r.update(11, (item) => {
    item.reason = "Branch";
  });
  r.save(11, draft);
  r.save(13, draft);
  r.update(12, (item) => {
    item.reason = "Pinned";
  });
  r.associate([10, 12]);
  expect(r.rows(pulls).map((e) => [e.number, e.reason])).toEqual([
    [10, "Reported"],
    [12, "Linked"],
  ]);
  r.update(10, (item) => {
    item.reason = "Hidden";
  });
  r.save(10, draft);
  r.associate([10, 11]);
  const reopened = new Review(db, "session", repo.toLowerCase());
  expect(reopened.rows([]).map((e) => e.number)).toEqual([11, 12]);
  expect(reopened.drafts(10)).toEqual([draft]);
  expect(reopened.drafts(11)).toEqual([draft]);
  expect(reopened.drafts(13)).toEqual([draft]);
});
