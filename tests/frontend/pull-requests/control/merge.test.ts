import type { Args } from "../../../../defaults/mods/prs/control/target.ts";
import { Review } from "../../../../defaults/mods/prs/review/drafts.ts";
import { expect, test } from "bun:test";
import { ok, rejects } from "node:assert/strict";
import { result, snapshotResult } from "../fixtures/github";
import { queueResponse, repository } from "../fixtures/merge";
import { place, required, view } from "../fixtures/panel";
import { repo, rest, store } from "../fixtures/pulls";
import { foundation, middle, top } from "../fixtures/stacks";

const layers = [foundation, middle, top].map((pr, i) => ({
  ...pr,
  isDraft: false,
  stack: { position: i + 1, size: 3, number: 42, base: { ref: "master" } },
}));
const targets = layers.map(({ number, headRefOid: head, baseRefOid: base }) => ({ number, head, base }));
const uuid = "630b9d5e-3f2a-4f7e-8b0c-2d5f9a8c1e42";
function fixture() {
  const localStorage = store();
  const review = new Review(localStorage, "s", repo);
  review.associate([10, 11, 12]);
  const writes: Array<Array<string>> = [];
  const host = {
    viewer: "user-1",
    queue: false,
    fail: false,
    lost: false,
    changed: false,
    poll: false,
    merged: false,
    reads: 0,
    push: true,
  };
  const { panel } = view({
    localStorage,
    spaces: () => [{ id: "s", tabs: [{ id: "tab" }], active: true }],
    terminals: () => [],
    exec: async (cmd: string, args: Array<string>) => {
      if (cmd === "git") {
        return { code: 0, stdout: args[0] === "branch" ? "unrelated" : "git@github.com:" + repo + ".git", stderr: "" };
      }
      const path = args[3];
      if (args.includes("PUT")) {
        writes.push(args);
        if (host.lost) {
          throw new Error("offline");
        }
        const body = host.fail
          ? { message: "Required review missing" }
          : host.queue
            ? { status: "enqueued" }
            : { status: "pending", details: { uuid } };
        return {
          code: host.fail ? 1 : 0,
          stdout: `HTTP/2.0 ${host.fail ? 422 : host.queue ? 200 : 202} Reply\n\n${JSON.stringify(body)}`,
          stderr: "gh",
        };
      }
      if (path === "graphql") {
        const query = args[5];
        const auth = queueResponse(host.queue, host.viewer).data;
        if (query.includes("pullRequests(states:")) {
          const nodes = layers.map((layer) => ({
            ...layer,
            stackEntry: { position: layer.stack.position, stack: { number: 42, size: 3, baseRefName: "master" } },
          }));
          return result({
            data: {
              ...auth,
              repository: { ...auth.repository, pullRequests: { nodes, pageInfo: { hasNextPage: false } } },
            },
          });
        }
        if (query.includes("HerdrMergeResult(")) {
          host.reads++;
          const states = Object.fromEntries(
            layers.map((pr) => [
              "p" + pr.number,
              { ...pr, isInMergeQueue: host.queue, state: host.merged ? "MERGED" : "OPEN" },
            ]),
          );
          return result({ data: { ...auth, repository: { ...auth.repository, ...states } } });
        }
        if (query.includes("HerdrPull(")) {
          const pr = required(layers.find((p) => args.includes("number=" + p.number)));
          return snapshotResult({ ...pr, id: "pr-" + pr.number, commits: { nodes: [] } });
        }
        return result({ data: auth });
      }
      if (path.includes("merge-async/")) {
        if (host.poll) {
          throw new Error("lost poll");
        }
        return result({ status: "merged", details: { uuid } });
      }
      if (path === "repos/" + repo) {
        return result({ ...repository, permissions: { push: host.push } });
      }
      const layer = required(layers.find((p) => path.endsWith("/" + p.number)));
      return result({
        ...rest(host.changed && layer.number === 10 ? { ...layer, baseRefOid: "moved" } : layer),
        stack: layer.stack,
      });
    },
  });
  panel.session.checkout = review;
  place(panel, { kind: "list" });
  let id = 0;
  const run = (name: string, args: Args = {}) =>
    panel.requests.execute(
      {
        id: "pr" + ++id,
        name: "prs." + name,
        deadline: Date.now() + 60_000,
        args: { space: "s", pane: "p", repo, ...args },
      },
      { notify() {}, sleep: async () => {} },
    );
  const preview = async (args: Args = targets[1]) => {
    const proposal = await run("preview", { action: "merge", method: host.queue ? "queue" : "squash", ...args });
    ok("token" in proposal && "preview" in proposal);
    return proposal;
  };
  const confirm = (token: string) => run("confirm", { token, confirm: true });
  return { review, writes, host, preview, confirm, run };
}

test("a pinned middle card previews and merges the lower prefix, while explicit selections are exact", async () => {
  const { preview, confirm, writes } = fixture();
  const scope = { method: "squash", open: [10, 11], destination: "master", effect: "2 squashed commits on master" };
  const card = await preview();
  expect(card.preview).toMatchObject(scope);
  const exact = await preview({ targets: targets.slice(0, 2) });
  expect(exact.preview).toMatchObject(scope);
  await rejects(preview({ targets: [targets[1]] }), /complete stack/);
  await rejects(preview({ ...targets[1], method: "auto" }), /method/);
  await rejects(preview({ ...targets[1], base: "stale" }), /changed/);
  expect(writes).toHaveLength(0);
  expect(await confirm(card.token)).toMatchObject({
    state: "merged",
    layers: [
      { number: 10, state: "Merged" },
      { number: 11, state: "Merged" },
    ],
  });
  expect(writes[0][3]).toBe("repos/" + repo + "/pulls/11/merge-async");
  expect(writes[0]).toContain("sha=b");
  expect(writes[0]).toContain("merge_method=squash");
  await rejects(confirm(card.token), /already used/);
  expect(writes).toHaveLength(1);
});

test("permissions, viewer, session links and lower revisions must all survive the preview", async () => {
  for (const stale of ["account", "links", "permissions", "base"]) {
    const { host, review, preview, confirm, writes } = fixture();
    const { token } = await preview();
    if (stale === "account") {
      host.viewer = "other";
    }
    if (stale === "permissions") {
      host.push = false;
    }
    if (stale === "links") {
      review.setLinked(10, false);
    }
    if (stale === "base") {
      host.changed = true;
    }
    expect(await confirm(token)).toMatchObject({ state: "failed", ok: false });
    expect(writes).toHaveLength(0);
  }
});

test("GitHub rejection is a failure, even though the PUT was sent", async () => {
  const { host, preview, confirm, run, writes } = fixture();
  host.fail = true;
  const { token } = await preview();
  expect(await confirm(token)).toMatchObject({ state: "failed", error: "Required review missing" });
  expect(await run("result", { token })).toMatchObject({ state: "failed" });
  expect(writes).toHaveLength(1);
});

test("lost PUT, lost poll and queue remain distinguishable, with read-only recovery", async () => {
  for (const scenario of ["lost", "poll", "queue"] as const) {
    const { host, preview, confirm, run, writes } = fixture();
    host[scenario] = true;
    const { token } = await preview();
    const state = host.queue ? "queued" : "pending";
    expect(await confirm(token)).toMatchObject({ state });
    expect(await run("result", { token })).toMatchObject({ state });
    expect(host.reads).toBeGreaterThan(0);
    host.poll = false;
    host.merged = true;
    expect(await run("result", { token })).toMatchObject({ state: "merged" });
    await rejects(confirm(token), /already used/);
    expect(writes).toHaveLength(1);
  }
});
