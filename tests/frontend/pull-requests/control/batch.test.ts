import type { Args } from "../../../../defaults/mods/prs/control/target.ts";
import { expect, test } from "bun:test";
import { ok, rejects } from "node:assert/strict";
import { result, snapshotResult } from "../fixtures/github";
import { queueResponse, repository } from "../fixtures/merge";
import { required, view } from "../fixtures/panel";
import { pull, repo, rest } from "../fixtures/pulls";
import { ready } from "../fixtures/stacks";

const pulls = [11, 12, 13].map((number) => ({
  ...pull(number, "topic-" + number, "master"),
  ...ready,
  headRefOid: "tip-" + number,
  stackEntry: null,
}));
const targets = pulls.map(({ number, headRefOid: head, baseRefOid: base }) => ({ number, head, base }));

function fixture() {
  const writes: Array<number> = [];
  const host = { queue: false, fail: 0, lost: 0, changed: 0, moved: "", observed: "OPEN", reads: 0 };
  const { panel } = view({
    spaces: () => [{ id: "s", tabs: [{ id: "tab" }], active: true }],
    terminals: () => [],
    exec: async (cmd: string, args: Array<string>) => {
      if (cmd === "git") {
        return { code: 0, stdout: args[0] === "branch" ? "unrelated" : "git@github.com:" + repo + ".git", stderr: "" };
      }
      const path = args[3];
      const current = pulls.map((pr) => ({
        ...pr,
        baseRefOid: host.moved || pr.baseRefOid,
        headRefOid: pr.number === host.changed ? "new" : pr.headRefOid,
      }));
      if (path === "graphql") {
        const query = args[5];
        const auth = queueResponse(host.queue).data;
        if (query.includes("pullRequests(states:")) {
          return result({
            data: {
              ...auth,
              repository: { ...auth.repository, pullRequests: { nodes: current, pageInfo: { hasNextPage: false } } },
            },
          });
        }
        if (query.includes("HerdrMergeResult(")) {
          host.reads++;
          const states = Object.fromEntries(
            current.map((pr) => ["p" + pr.number, { ...pr, state: host.observed, isInMergeQueue: host.queue }]),
          );
          return result({ data: { ...auth, repository: { ...auth.repository, ...states } } });
        }
        if (query.includes("HerdrPull(")) {
          const pr = required(current.find((pr) => args.includes("number=" + pr.number)));
          return snapshotResult({ ...pr, id: "pr-" + pr.number, commits: { nodes: [] } });
        }
        return result({ data: auth });
      }
      if (path === "repos/" + repo) {
        return result(repository);
      }
      const pr = required(current.find(({ number }) => path.split("/")[4] === String(number)));
      if (!args.includes("--method")) {
        return result({ ...rest(pr), stack: null });
      }
      writes.push(pr.number);
      if (pr.number === host.lost) {
        throw new Error("offline");
      }
      if (args.includes("PATCH")) {
        expect(args).toContain("state=closed");
        return result({ number: pr.number, state: "closed", merged: false });
      }
      expect(args).toContain("sha=" + pr.headRefOid);
      if (pr.number === host.fail) {
        return { code: 1, stdout: 'HTTP/2.0 422 Error\n\n{"message":"Missing approval"}', stderr: "gh" };
      }
      if (host.queue) {
        return result({ status: "enqueued" });
      }
      host.moved = "new-base-" + pr.number;
      return result({ merged: true, sha: host.moved });
    },
  });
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
  const preview = async (args: Args = { action: "merge", method: host.queue ? "queue" : "squash", targets }) => {
    const proposal = await run("preview", args);
    ok("token" in proposal && "preview" in proposal);
    return proposal;
  };
  return { host, writes, run, preview, confirm: (token: string) => run("confirm", { token, confirm: true }) };
}

test("independent selection keeps input order, pins each head and follows only our own base advance", async () => {
  const { preview, confirm, writes } = fixture();
  const proposal = await preview({ action: "merge", method: "squash", targets: targets.toReversed() });
  expect(proposal.preview).toMatchObject({ independent: [{ number: 13 }, { number: 12 }, { number: 11 }] });
  expect(writes).toEqual([]);
  expect(await confirm(proposal.token)).toMatchObject({ state: "merged", note: "3 of 3 merged" });
  expect(writes).toEqual([13, 12, 11]);
});

test("one stale last PR, duplicate pin or unexpected close method prevents the first write", async () => {
  const { preview, confirm, writes, host } = fixture();
  await rejects(preview({ action: "close", targets: [targets[0], targets[0]] }), /distinct/);
  await rejects(preview({ action: "close", method: "merge", targets }), /cannot use/);
  for (const action of ["merge", "close"]) {
    host.changed = 0;
    const proposal = action === "merge" ? await preview() : await preview({ action, targets });
    host.changed = 13;
    expect(await confirm(proposal.token)).toMatchObject({ state: "failed", ok: false });
  }
  expect(writes).toEqual([]);
});

test("partial completion records the first rejection and never dispatches later PRs", async () => {
  const { preview, confirm, writes, host, run } = fixture();
  host.fail = 12;
  const { token } = await preview();
  const partial = await confirm(token);
  expect(partial).toMatchObject({
    state: "partial",
    ok: false,
    error: "Missing approval",
    layers: [
      { number: 11, state: "Merged" },
      { number: 12, state: "Failed" },
      { number: 13, state: "Not sent" },
    ],
  });
  expect(await run("result", { token })).toEqual(partial);
  await rejects(confirm(token), /already used/);
  expect(writes).toEqual([11, 12]);
});

test("interrupted direct merge observes only the attempted PR and does not continue", async () => {
  const { preview, confirm, writes, host, run } = fixture();
  host.lost = 11;
  const { token } = await preview();
  expect(await confirm(token)).toMatchObject({ state: "pending", ok: false });
  host.observed = "MERGED";
  expect(await run("result", { token })).toMatchObject({
    state: "partial",
    note: "1 of 3 merged",
    layers: [{ state: "Merged" }, { state: "Not sent" }, { state: "Not sent" }],
  });
  expect(host.reads).toBe(1);
  expect(writes).toEqual([11]);
});

test("close confirms independently, and an observed merge cannot be counted as a close", async () => {
  for (const state of ["CLOSED", "MERGED"]) {
    const { preview, confirm, writes, host, run } = fixture();
    host.lost = 13;
    const { token } = await preview({ action: "close", targets });
    expect(await confirm(token)).toMatchObject({ state: "unconfirmed", ok: false });
    host.observed = state;
    expect(await run("result", { token })).toMatchObject(
      state === "CLOSED"
        ? { state: "closed", note: "3 of 3 closed" }
        : { state: "partial", note: "2 of 3 closed", ok: false },
    );
    expect(writes).toEqual([11, 12, 13]);
  }
});

test("all enqueued stays incomplete until every reviewed head is observed merged", async () => {
  const { preview, confirm, writes, host, run } = fixture();
  host.queue = true;
  const { token } = await preview();
  expect(await confirm(token)).toMatchObject({ state: "queued", note: "0 of 3 merged" });
  host.observed = "MERGED";
  expect(await run("result", { token })).toMatchObject({ state: "merged", note: "3 of 3 merged" });
  expect(writes).toEqual([11, 12, 13]);
});
