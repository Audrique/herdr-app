import type { Detail } from "../../../../defaults/types/pulls.ts";
import { restoreCard } from "../../../../defaults/mods/prs/pages/measurements.ts";
import { ReviewCache } from "../../../../defaults/mods/prs/session/cache.ts";
import { listing } from "../fixtures/listing";
import { currentPage, fakeClient, required, visiblePage } from "../fixtures/panel";
import { pr, pull } from "../fixtures/pulls";
import { expect, test } from "bun:test";
import { rejects } from "node:assert/strict";

test("a verified reopen restores the selected card, viewport, fold and recent reads", async () => {
  const { panel, host, tick, rows, calls } = listing();
  host.labels = { "herdr.pr.11": pr.url };
  const cards = Array.from({ length: 42 }, (_, i) => ({ ...pull(i + 51, "topic-" + i, "main"), stackEntry: null }));
  host.open = [{ ...pr, stackEntry: null }, ...cards];
  await tick();
  const old = panel.session.cache;
  old.remember(pr);
  panel.session.folded.add("session");
  const list = visiblePage(panel, "list");
  const items = rows();
  list.at = list.selection.reconcile(
    items,
    items.findIndex((row) => row.number === 87),
  );
  list.cardSizes = items.map(() => 40);
  Object.assign(panel, { cards: { offset: () => ({ x: 0, y: 40 * 26 + 7 }) } });
  const visit = panel.visit;
  panel.reset(null);
  expect(panel.session.pulls).toEqual([]);
  expect(panel.session.cache).not.toBe(old);
  panel.reset(visit);
  await tick();
  const reopened = visiblePage(panel, "list");
  expect(reopened.recent).toBeTrue();
  expect(rows()[reopened.at].number).toBe(87);
  expect(reopened.resume?.key).toBe(items[26].id);
  expect(panel.session.folded.has("session")).toBeTrue();
  expect(panel.session.cache).toBe(old);
  expect(await old.forPage(fakeClient({}), () => true).pull(11)).toBe(pr);
  expect(calls).toEqual(["graphql", "identity"]);
});

test("a virtual list keeps a partial card, then compensates for insertions and removals above it", () => {
  const sizes = Array.from({ length: 60 }, () => 40);
  const calls: Array<[number, string | undefined]> = [];
  const handle = {
    offset: () => ({ x: 0, y: 40 * 26 + 7 }),
    viewport_size: () => ({ width: 360, height: 680 }),
    scroll_to_item: (index: number, strategy?: string) => calls.push([index, strategy]),
  };
  restoreCard(handle, sizes, 26);
  expect(calls).toHaveLength(0);
  restoreCard(handle, sizes, 27);
  restoreCard(handle, sizes, 25);
  expect(calls).toEqual([
    [35, "center"],
    [25, undefined],
  ]);
});

test("a poll that prepends cards anchors the first visible card by identity", async () => {
  const { panel, host, tick, rows } = listing();
  host.open = Array.from({ length: 42 }, (_, i) => ({ ...pull(i + 51, "topic-" + i, "main"), stackEntry: null }));
  await tick();
  const list = visiblePage(panel, "list");
  const items = rows();
  list.at = list.selection.reconcile(items, 32);
  list.cardSizes = items.map(() => 40);
  Object.assign(panel, { cards: { offset: () => ({ x: 0, y: 40 * 26 + 7 }) } });
  host.open.unshift({ ...pull(94, "new", "main"), stackEntry: null });
  list.nextRefresh = 0;
  await tick();
  const next = visiblePage(panel, "list");
  expect(next.resume?.key).toBe(items[26].id);
  expect(next.selection.reconcile(rows(), next.at)).toBe(33);
  expect(rows()[27].id).toBe(items[26].id);
});

for (const change of ["viewer", "repository", "unverified"] as const) {
  test("reuse refuses a new or unverifiable " + change, async () => {
    const { panel, host, tick, calls, ids } = listing();
    await tick();
    const cache = panel.session.cache;
    cache.remember(pr);
    const visit = panel.visit;
    panel.reset(null);
    if (change === "unverified") {
      host.offlineIdentity = true;
      host.offline = true;
    } else {
      host[change] = "different";
    }
    host.open = [];
    panel.reset(visit);
    await tick();
    expect(ids()).not.toContain("pr:11");
    expect(currentPage(panel).recent).toBeUndefined();
    expect(panel.session.cache).not.toBe(cache);
    expect(calls).toEqual(["graphql", "identity", "graphql"]);
  });
}

test("same-scope requests join a single read and only an active subscriber can cache it", async () => {
  const cache = new ReviewCache();
  let active = true;
  const pending = Promise.withResolvers<Detail>();
  let count = 0;
  const client = fakeClient({
    pull: async () => {
      count++;
      return pending.promise;
    },
  });
  const first = cache.forPage(client, () => active).pull(11);
  const second = cache.forPage(client, () => true).pull(11);
  active = false;
  pending.resolve(pr);
  expect(await Promise.all([first, second])).toEqual([pr, pr]);
  expect(await cache.forPage(client, () => true).pull(11)).toBe(pr);
  expect(count).toBe(1);
});

test("clearing during a read detaches old subscribers and failures never poison a retry", async () => {
  const cache = new ReviewCache();
  const pending = Promise.withResolvers<Detail>();
  const fresh = { ...pr, headRefOid: "next" };
  let n = 0;
  const client = fakeClient({
    pull: async () => {
      n++;
      if (n === 1) {
        return pending.promise;
      }
      if (n === 2) {
        throw new Error("offline");
      }
      return fresh;
    },
  });
  const api = cache.forPage(client, () => true);
  const old = api.pull(11);
  cache.reset();
  await rejects(api.pull(11), /offline/);
  expect(await api.pull(11)).toBe(fresh);
  pending.resolve(pr);
  await old;
  expect(await api.pull(11)).toBe(fresh);
  expect(n).toBe(3);
});

test("a poll keeps unchanged snapshots and invalidates changes to either revision or stack", async () => {
  const cache = new ReviewCache();
  const a = { ...pr, updatedAt: "now", stack: null };
  const b = { ...a, number: 22 };
  const client = fakeClient({
    pull: async (number) => ({ ...a, number: Number(number), body: "reloaded" }),
  });
  const api = cache.forPage(client, () => true);
  for (const changed of [
    { headRefOid: "new" },
    { baseRefOid: "new" },
    { updatedAt: "later" },
    { stack: { position: 1, number: 8, size: 2, base: { ref: "main" } } },
  ]) {
    cache.remember(a);
    cache.remember(b);
    cache.reconcile([{ ...a, ...changed }, b]);
    expect(required(await api.pull(11)).body).toBe("reloaded");
    expect(await api.pull(22)).toBe(b);
  }
});
