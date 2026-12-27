import { rowId } from "../../../../defaults/mods/prs/pages/navigation.ts";
import { Review } from "../../../../defaults/mods/prs/review/drafts.ts";
import { feed, result } from "../fixtures/github";
import { listing } from "../fixtures/listing";
import { currentPage, place, tasks, view, visiblePage } from "../fixtures/panel";
import { draft, parent, pr, pull, repo, rest, store } from "../fixtures/pulls";
import { expect, test } from "bun:test";

test("plain gh branch chains survive closing and merging, while explicit unlinks and forks stay out", async () => {
  const { panel, host, tick, rows, ids } = listing();
  host.branch = "lint/rust-conditional-names";
  const base = { ...pull(250, "small-refactors", "naming/contract-clarity"), state: "OPEN" };
  const tip = { ...pull(252, host.branch, "small-refactors"), state: "OPEN", baseRefOid: base.headRefOid };
  const other = { ...pull(251, host.branch, "main", "Fork/repo"), state: "OPEN" };
  host.open = [other, base];
  host.details.set(250, rest(base));
  host.details.set(252, rest(tip));
  await tick();
  expect(ids()).not.toContain("session");
  host.status = "working";
  await tick();
  host.open = [tip, other, base];
  host.status = "done";
  await tick();
  expect(ids().slice(0, 6)).toEqual([
    "session",
    expect.stringContaining("stack:"),
    "pr:252",
    "pr:250",
    "repository",
    "pr:251",
  ]);
  host.open = [other];
  host.branch = "main";
  host.details.set(250, { ...rest(base), state: "closed", merged: true });
  host.details.set(252, { ...rest(tip), state: "closed" });
  currentPage(panel).nextRefresh = 0;
  await tick();
  expect(rows().slice(1, 3)).toMatchObject([{ pr: { state: "MERGED" } }, { pr: { state: "CLOSED" } }]);
  panel.session.review.update(252, (entry) => {
    entry.reason = "Hidden";
  });
  host.branch = tip.headRefName;
  host.open = [other, tip];
  currentPage(panel).nextRefresh = 0;
  await tick();
  expect(ids().slice(0, 5)).toEqual(["session", "pr:250", "repository", "pr:251", "pr:252"]);
});

test("a repository card can be linked directly from Overview without losing a draft", async () => {
  const { panel, tick, cx, ids } = listing();
  await tick();
  const list = currentPage(panel);
  panel.session.review.save(pr.number, draft);
  panel.show({ kind: "detail", parent: list, pr }, cx);
  const detail = visiblePage(panel, "detail");
  const rows = panel.rows(detail);
  const at = rows.findIndex((r) => r.title === "Link to session");
  detail.selection.reconcile(rows, at, rowId);
  panel.pick(detail, at, cx);
  expect(currentPage(panel)).toBe(list);
  expect(ids().slice(0, 4)).toEqual(["session", "pr:11", "repository", "pr:13"]);
  expect(panel.session.review.drafts(11)).toEqual([draft]);
});

test("a failed repository read keeps linked history available and a later poll recovers", async () => {
  const { host, panel, rows, tick } = listing();
  host.labels = { "herdr.pr.11": pr.url };
  host.offline = true;
  await tick();
  expect(currentPage(panel).note).toContain("offline");
  expect(rows()[1].pr?.number).toBe(11);
  host.offline = false;
  currentPage(panel).nextRefresh = 0;
  await tick();
  expect(currentPage(panel).note).toBeUndefined();
  expect(rows()[3].pr?.number).toBe(13);
});

test("explicit linking verifies the response before restoring hidden drafts, and retires a hidden owner", async () => {
  for (const mode of ["success", "wrong", "hidden"]) {
    const { panel, switchSession } = view({ exec: async () => result(rest(mode === "wrong" ? parent : pr)) });
    const reviewStore = new Review(store(), "s", repo);
    panel.session.checkout = reviewStore;
    reviewStore.save(11, draft);
    reviewStore.update(11, (entry) => {
      entry.reason = "Hidden";
    });
    const { cx, done } = tasks();
    place(panel, { kind: "list" });
    panel.show({ kind: "link", parent: visiblePage(panel, "list") }, cx);
    expect(panel.rows(currentPage(panel)).at(-1)?.title).toBe("Relink #11");
    panel.link(visiblePage(panel, "link"), cx, "#11");
    if (mode === "hidden") {
      switchSession();
    }
    await done();
    expect(reviewStore.rows([]).map((r) => r.number)).toEqual(mode === "success" ? [11] : []);
    expect(reviewStore.drafts(11)).toEqual([draft]);
    if (mode === "success") {
      expect(currentPage(panel).kind).toBe("list");
    }
  }
});

test("links are immediately available and a round trip retires the remaining detail lookups", async () => {
  const db = store();
  new Review(db, "s", repo).associate([10, 11]);
  const pending = Promise.withResolvers<ReturnType<typeof result>>();
  const started = Promise.withResolvers<void>();
  const calls: Array<string> = [];
  const { panel } = view({
    spaces: () => [{ active: true, id: "s", tabs: [{ id: "tab" }] }],
    terminals: () => [],
    localStorage: db,
    exec: async (cmd: string, args: Array<string>) => {
      if (cmd === "git") {
        return { code: 0, stdout: "git@github.com:Owner/Repo.git" };
      }
      calls.push(args[3]);
      started.resolve();
      return pending.promise;
    },
  });
  const { cx, done } = tasks();
  panel.refresh(cx);
  await started.promise;
  const list = visiblePage(panel, "list");
  expect(
    panel
      .rows(list)
      .map((r) => r.id)
      .slice(1, 3),
  ).toEqual(["pr:10", "pr:11"]);
  panel.show({ kind: "link", parent: list }, cx);
  panel.back(cx);
  pending.resolve(feed([], "next"));
  await done();
  expect(calls).toEqual(["graphql"]);
  expect(panel.session.pulls).toEqual([]);
});
