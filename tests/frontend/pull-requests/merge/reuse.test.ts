import { expect, test } from "bun:test";
import { Review } from "../../../../defaults/mods/prs/review/drafts.ts";
import { result, snapshotResult } from "../fixtures/github";
import { repository, queueResponse } from "../fixtures/merge";
import { currentPage, place, tasks, view, visiblePage } from "../fixtures/panel";
import { pull, repo, rest, store } from "../fixtures/pulls";
import { ready } from "../fixtures/stacks";

function stack(size = 28) {
  const members = Array.from({ length: size }, (_, i) => ({
    ...pull(i + 1, "layer-" + (i + 1), i ? "layer-" + i : "master"),
    ...ready,
    baseRefOid: "sha-" + i,
    headRefOid: "sha-" + (i + 1),
    updatedAt: "2026-03-10T00:00:00Z",
    stack: { number: 2, position: i + 1, size, base: { ref: "master" } },
  }));
  const counts = { details: 0, checks: 0, policy: 0, rules: 0, writes: 0, peak: 0 };
  const host = {
    viewer: "user-1",
    repository: "repo-1",
    changed: 0,
    grouped: false,
    missing: 0,
    reads: 0,
    switchAt: 0,
  };
  let running = 0;
  const first = Promise.withResolvers<void>();
  const gate = Promise.withResolvers<void>();
  const { panel } = view({
    exec: async (cmd: string, args: Array<string>) => {
      if (cmd === "git") {
        return { code: 0, stderr: "", stdout: args[0] === "branch" ? "topic" : "git@github.com:" + repo + ".git" };
      }
      if (args.includes("PUT") || args.includes("POST")) {
        counts.writes++;
        throw new Error("unexpected write");
      }
      if (args[3] === "repos/" + repo) {
        counts.policy++;
        return result(repository);
      }
      if (args[3] === "graphql") {
        if (args[5].includes("HerdrReadScope(")) {
          return result({
            data: { viewer: { id: host.viewer }, repository: { id: host.repository, nameWithOwner: repo } },
          });
        }
        if (args[5].includes("HerdrStackPreview(")) {
          if (!host.grouped) {
            return { code: 1, stderr: "Field 'stackEntry' doesn't exist on type 'PullRequest'", stdout: "" };
          }
          host.reads++;
          const projects = Object.fromEntries(
            [...args[5].matchAll(/p(\d+): pullRequest\(number: (\d+)\)/g)].reverse().map(([, alias, n]) => {
              const pr = members[Number(n) - 1];
              const entry = { position: pr.stack.position, stack: { number: 2, size, baseRefName: "master" } };
              const value = {
                ...pr,
                stackEntry: entry,
                headRefOid: pr.number === host.changed ? "other" : pr.headRefOid,
              };
              return ["p" + alias, pr.number === host.missing ? null : value];
            }),
          );
          return result({
            data: {
              viewer: { id: host.viewer },
              repository: { id: host.repository, nameWithOwner: repo, ...projects },
            },
          });
        }
        if (args[5].includes("mergeQueue(branch:")) {
          counts.rules++;
          const response = queueResponse(false, host.viewer);
          response.data.repository.id = host.repository;
          return result(response);
        }
        counts.checks++;
        const number = Number(args.at(-1)?.split("=")[1]);
        return snapshotResult(members[number - 1]);
      }
      counts.details++;
      counts.peak = Math.max(counts.peak, ++running);
      if (running === 4) {
        first.resolve();
      }
      await gate.promise;
      running--;
      const n = Number(args[3].split("/").at(-1));
      if (host.switchAt === n) {
        host.viewer = "another-user";
      }
      const pr = members[n - 1];
      const data = rest(pr);
      if (n === host.changed) {
        data.head.sha = "other";
      }
      return result({ ...data, stack: pr.stack, updated_at: pr.updatedAt });
    },
  });
  const { cx, done } = tasks();
  panel.session.checkout = new Review(store(), "s", repo);
  panel.session.scope = { viewer: host.viewer, repository: host.repository };
  panel.session.pulls = members;
  const list = place(panel, { kind: "list" });
  const rows = panel.rows(list);
  list.at = list.selection.reconcile(
    rows,
    rows.findIndex((r) => !!r.banner),
  );
  const open = () => panel.navigate("merge-options", cx);
  const close = () => panel.navigate("close-popup", cx);
  return { host, panel, list, cx, done, open, close, first, gate, counts };
}

test("a large stack reuses grouped previews, rechecks rules, and reads all revisions again before writing", async () => {
  const { panel, cx, done, open, close, gate, counts, host } = stack();
  host.grouped = true;
  open();
  gate.resolve();
  await done();
  const menu = visiblePage(panel, "merge");
  expect(menu.error).toBeFalsy();
  expect(menu.layers.map((pr) => pr.number)).toEqual(Array.from({ length: 28 }, (_, i) => i + 1));
  expect(host.reads).toBe(2);
  expect(counts).toEqual({ details: 0, checks: 0, policy: 1, rules: 1, writes: 0, peak: 0 });
  close();
  open();
  await done();
  expect(host.reads).toBe(2);
  expect(counts).toEqual({ details: 0, checks: 0, policy: 2, rules: 2, writes: 0, peak: 0 });
  const warm = visiblePage(panel, "merge");
  const rows = panel.rows(warm);
  warm.at = warm.selection.reconcile(
    rows,
    rows.findIndex((r) => r.id === "method:squash"),
  );
  panel.navigate("pick", cx);
  host.changed = 28;
  panel.navigate("pick", cx);
  await done();
  expect(currentPage(panel).error).toContain("#28");
  expect(counts).toEqual({ details: 28, checks: 0, policy: 3, rules: 3, writes: 0, peak: 1 });
});

test("an account switch halfway through the live stack checks stops the PUT", async () => {
  const { host, panel, open, done, gate, cx, counts } = stack();
  host.grouped = true;
  open();
  gate.resolve();
  await done();
  const menu = visiblePage(panel, "merge");
  const rows = panel.rows(menu);
  menu.at = menu.selection.reconcile(
    rows,
    rows.findIndex((r) => r.id === "method:squash"),
  );
  panel.navigate("pick", cx);
  host.switchAt = 14;
  panel.navigate("pick", cx);
  await done();
  expect(host.viewer).toBe("another-user");
  expect(counts.writes).toBe(0);
  expect(currentPage(panel).error).toContain("account or repository");
});

test("a missing or stale layer and a different viewer stop the grouped read without fallback", async () => {
  for (const change of [{ missing: 4 }, { changed: 2 }, { viewer: "other" }]) {
    const { panel, done, open, host, counts, gate } = stack(5);
    Object.assign(host, change, { grouped: true });
    gate.resolve();
    open();
    await done();
    expect(currentPage(panel).error).toBeTruthy();
    expect(host.reads).toBe(1);
    expect(counts).toEqual({ details: 0, checks: 0, policy: 0, rules: 0, writes: 0, peak: 0 });
  }
});

test("dismissing a slow preview cancels later groups of requests", async () => {
  const { panel, list, done, open, close, first, gate, counts } = stack();
  open();
  await first.promise;
  close();
  expect(panel.page).toBe(list);
  gate.resolve();
  await done();
  expect(counts).toEqual({ details: 4, checks: 0, policy: 0, rules: 0, writes: 0, peak: 4 });
  expect(panel.page).toBe(list);
});

for (const key of ["viewer", "repository"] as const) {
  test("a changed " + key + " in live branch rules discards the preview", async () => {
    const { host, panel, done, open, close, gate, counts } = stack(4);
    gate.resolve();
    open();
    await done();
    close();
    const cache = panel.session.cache;
    host[key] = "changed";
    open();
    await done();
    expect(currentPage(panel).error).toContain("changed");
    expect(panel.session.cache).not.toBe(cache);
    expect(counts.writes).toBe(0);
  });
}
