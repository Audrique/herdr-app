import { listing } from "../fixtures/listing";
import { currentPage } from "../fixtures/panel";
import { pr, rest } from "../fixtures/pulls";
import { expect, test } from "bun:test";

test("the visible list auto-loads, imports late reports, folds the session and refreshes without duplicates", async () => {
  const { panel, host, calls, tick, rows, ids, cx } = listing();
  await tick();
  expect(calls).toEqual(["graphql"]);
  expect(ids()).toEqual(["repository", "pr:11", "pr:13", "action:Link a pull request"]);
  expect(rows()[2].pr?.isDraft).toBeTrue();
  expect(rows().at(-1)?.title).toBe("Link a pull request");
  host.labels = { "herdr.pr.11": pr.url };
  await tick();
  expect(calls).toEqual(["graphql", "graphql", "repos/Owner/Repo/pulls/11"]);
  expect(ids().slice(0, 4)).toEqual(["session", "pr:11", "repository", "pr:13"]);
  const page = currentPage(panel);
  page.at = page.selection.reconcile(rows(), 0);
  panel.navigate("pick", cx);
  expect(ids().slice(0, 3)).toEqual(["session", "repository", "pr:13"]);
  panel.navigate("refresh", cx);
  await tick();
  expect(calls.filter((name) => name === "graphql")).toHaveLength(3);
  expect(rows()[0].collapsed).toBeTrue();
  panel.pick(currentPage(panel), "session", cx);
  expect(ids().slice(0, 4)).toEqual(["session", "pr:11", "repository", "pr:13"]);
  await tick();
  expect(calls.filter((name) => name === "graphql")).toHaveLength(3);
  const visible = panel.page;
  host.active = false;
  await tick();
  expect(panel.page).toBe(visible);
  host.active = true;
  await tick();
  expect(panel.page).toBe(visible);
  expect(calls.filter((name) => name === "graphql")).toHaveLength(3);
});

test("repository folding survives a late session link without hiding either header or the actions", async () => {
  const { panel, host, tick, rows, ids, cx } = listing();
  await tick();
  const select = () => currentPage(panel).selection.reconcile(rows(), 0);
  select();
  panel.navigate("pick", cx);
  expect(ids()).toEqual(["repository", "action:Link a pull request"]);
  host.labels = { "herdr.pr.11": pr.url };
  await tick();
  expect(rows()[2]).toMatchObject({ heading: "Other open PRs", tag: "1", collapsed: true });
  select();
  panel.pick(currentPage(panel), "session", cx);
  expect(ids()).toEqual(["session", "repository", "action:Link a pull request"]);
  panel.pick(currentPage(panel), "repository", cx);
  expect(ids().slice(0, 3)).toEqual(["session", "repository", "pr:13"]);
});

test("returning to one checkout reuses the list until its original deadline and always rediscovers origin", async () => {
  const { host, panel, tick, ids, calls, cx } = listing();
  await tick();
  const visit = panel.visit;
  const deadline = currentPage(panel).nextRefresh;
  const reopen = async () => {
    panel.reset(null);
    panel.reset(visit);
    await tick();
  };
  await reopen();
  expect(currentPage(panel).recent).toBeTrue();
  expect(currentPage(panel).nextRefresh).toBe(deadline);
  expect(calls).toEqual(["graphql", "identity"]);
  panel.refresh(cx);
  await tick();
  expect(calls).toEqual(["graphql", "identity", "graphql"]);
  host.branch = "changed";
  await reopen();
  expect(calls).toHaveLength(4);
  host.status = "working";
  await reopen();
  expect(calls).toHaveLength(5);
  host.labels = { "herdr.pr.11": pr.url };
  await reopen();
  expect(calls.at(-1)).toBe("repos/Owner/Repo/pulls/11");
  expect(ids()).toContain("session");
  host.origin = "https://github.com/New/Checkout.git";
  host.open = [];
  await reopen();
  expect(calls.at(-1)).toBe("graphql");
  expect(panel.session.review.repo).toBe("New/Checkout");
  expect(ids()).not.toContain("session");
  expect(ids()).not.toContain("pr:11");
});

test("a stale list is labeled when offline and a failed update is never cached as fresh", async () => {
  const real = Date.now;
  let now = 0;
  Date.now = () => now;
  try {
    const { host, panel, tick, ids, calls } = listing();
    await tick();
    const visit = panel.visit;
    host.offline = true;
    now += 30_000;
    panel.reset(visit);
    await tick();
    expect(currentPage(panel).note).toContain("previous results");
    expect(ids()).toContain("pr:11");
    expect(currentPage(panel).recent).toBeUndefined();
    host.offline = false;
    host.open = [];
    panel.reset(visit);
    await tick();
    expect(calls).toEqual(["graphql", "identity", "graphql", "graphql"]);
    expect(ids()).not.toContain("pr:11");
    expect(currentPage(panel).note).toBeUndefined();
  } finally {
    Date.now = real;
  }
});

test("automatic refresh compares both SHAs and limits the lifetime of stack and closed metadata", async () => {
  const real = Date.now;
  let now = 10;
  Date.now = () => now;
  try {
    const { host, panel, tick, calls } = listing();
    const card = {
      ...pr,
      updatedAt: "same",
      state: "OPEN",
      isDraft: false,
      mergeable: "MERGEABLE",
      mergeStateStatus: "CLEAN",
    };
    const setCard = () => {
      host.open = [{ ...card }];
      host.details.set(11, { ...rest(card), draft: false, updated_at: card.updatedAt });
    };
    const detailCount = () => calls.filter((name) => name.endsWith("/pulls/11")).length;
    const poll = async (delta = 30_000) => {
      now += delta;
      await tick();
    };
    host.labels = { "herdr.pr.11": pr.url };
    setCard();
    await tick();
    await poll();
    expect(detailCount()).toBe(1);
    card.baseRefOid = "moved-base";
    setCard();
    await poll();
    expect(detailCount()).toBe(2);
    card.headRefOid = "moved-head";
    setCard();
    await poll();
    expect(detailCount()).toBe(3);
    expect(panel.session.pulls[0].headRefOid).toBe("moved-head");
    await poll(90_000);
    expect(detailCount()).toBe(4);
    host.open = [];
    host.details.set(11, { ...rest(card), state: "closed" });
    await poll();
    await poll();
    expect(detailCount()).toBe(5);
    await poll(300_000);
    expect(detailCount()).toBe(6);
  } finally {
    Date.now = real;
  }
});
