import { ReviewCache } from "../../../../defaults/mods/prs/session/cache.ts";
import { Review } from "../../../../defaults/mods/prs/review/drafts.ts";
import { readPull, result, snapshotResult } from "../fixtures/github";
import { currentPage, fakeClient, pickAction, required, tasks, view, visiblePage } from "../fixtures/panel";
import { draft, file, parent, patch, pr, repo, rest, store } from "../fixtures/pulls";
import { expect, test } from "bun:test";
import { rejects } from "node:assert/strict";

test("revisiting Overview, Changes and a file uses successful reads, while Refresh rechecks everything", async () => {
  const calls: Array<string> = [];
  const { panel } = view({
    exec: async (_program: string, args: Array<string>) => {
      if (readPull(args)) {
        if (args[5].includes("timelineItems")) {
          calls.push("timeline");
          return snapshotResult({ ...pr, timelineItems: { pageInfo: { hasPreviousPage: false }, nodes: [] } });
        }
        calls.push(args[5].includes("reviewDecision") ? "checks" : "verify");
        return snapshotResult(pr);
      }
      const path = args[3];
      calls.push(path);
      if (path.includes("/files?")) {
        return result([file]);
      }
      if (path.includes("/comments?")) {
        return result([]);
      }
      return result(rest(pr));
    },
  });
  const { cx, done } = tasks();
  panel.session.checkout = new Review(store(), "s", repo);
  const visit = panel.visit;
  const open = async () => {
    panel.open(11, cx);
    await done();
    expect(required(currentPage(panel).pr).number).toBe(11);
    panel.changes.showBatch(required(currentPage(panel).pr), 1, cx);
    await done();
    expect(visiblePage(panel, "files").files).toEqual([file]);
    panel.back(cx);
  };
  await open();
  expect(calls).toHaveLength(6);
  expect(calls.at(-1)).toBe("verify");
  panel.back(cx);
  await open();
  expect(calls).toHaveLength(6);
  pickAction(panel, "Refresh", cx, "refresh");
  await done();
  expect(calls).toHaveLength(10);
  panel.changes.showBatch(required(currentPage(panel).pr), 1, cx);
  await done();
  expect(calls).toHaveLength(12);
  panel.reset(null);
  panel.reset(visit);
  panel.session.checkout = new Review(store(), "s", repo);
  await open();
  expect(calls).toHaveLength(18);
});

test("review cache keys include both revisions, the PR, and the page, and expire without a sliding deadline", async () => {
  const real = Date.now;
  let now = 1000;
  Date.now = () => now;
  try {
    const calls: Array<string> = [];
    const buffer = new ReviewCache();
    const api = buffer.forPage(
      fakeClient({
        files: async (target, page) => {
          calls.push(`${target.number}.${page}`);
          return [file];
        },
        activity: async (target) => {
          calls.push("activity");
          return target;
        },
      }),
      () => true,
    );
    await api.files(pr, 1);
    await api.files(pr, 1);
    await api.files(parent, 1);
    await api.files(pr, 2);
    await api.files({ ...pr, baseRefOid: "another-base" }, 1);
    await api.files({ ...pr, headRefOid: "another-head" }, 1);
    expect(calls).toEqual(["11.1", "10.1", "11.2", "11.1", "11.1"]);
    await api.activity(pr);
    now += 19_999;
    await api.activity(pr);
    expect(calls).toHaveLength(6);
    now++;
    await api.activity(pr);
    await api.activity({ ...pr, updatedAt: "changed" });
    expect(calls).toHaveLength(8);
    buffer.reset();
    await api.files(pr, 1);
    expect(calls).toHaveLength(8);
    now += 280_000;
    await api.files(pr, 1);
    expect(calls).toHaveLength(9);
  } finally {
    Date.now = real;
  }
});

test("failed, abandoned, oversized and evicted responses are never served from the review cache", async () => {
  let current = true;
  const calls: Array<number> = [];
  const api = new ReviewCache().forPage(
    fakeClient({
      files: async (_target, page) => {
        calls.push(page);
        if (calls.length === 1) {
          throw new Error("offline");
        }
        if (calls.length === 2) {
          current = false;
        }
        return [{ ...file, patch: page === 30 ? "x".repeat(3_000_001) : patch }];
      },
    }),
    () => current,
  );
  await rejects(api.files(pr, 1), /offline/);
  await api.files(pr, 1);
  current = true;
  await api.files(pr, 1);
  await api.files(pr, 1);
  expect(calls).toEqual([1, 1, 1]);
  for (let i = 2; i <= 24; i++) {
    await api.files(pr, i);
  }
  await api.files(pr, 1);
  await api.files(pr, 25);
  await api.files(pr, 2);
  await api.files(pr, 30);
  await api.files(pr, 30);
  expect(calls.slice(-5)).toEqual([24, 25, 2, 30, 30]);
});

test("a cached review does not satisfy a write preflight, even within its freshness window", async () => {
  const calls: Array<Array<string>> = [];
  const { panel } = view({
    exec: async (_program: string, args: Array<string>) => {
      calls.push(args);
      if (readPull(args)) {
        return snapshotResult({ ...pr, headRefOid: "changed" });
      }
      return result(rest(pr));
    },
  });
  panel.session.checkout = new Review(store(), "s", repo);
  const raw = panel.client(currentPage(panel));
  const cached = panel.session.cache.forPage(raw, () => true);
  await cached.pull(pr.number);
  await cached.pull(pr.number);
  expect(calls).toHaveLength(1);
  await rejects(
    raw.post(pr, draft, () => {}),
    /diff changed/,
  );
  expect(calls).toHaveLength(2);
  expect(readPull(calls[1])).toBeTrue();
  expect(calls[1].at(-1)).toBe("number=11");
});
