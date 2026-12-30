import type { Args } from "../../../../defaults/mods/prs/control/target.ts";
import { expect, test } from "bun:test";
import { rejects } from "node:assert/strict";
import { feed, result, snapshotResult } from "../fixtures/github";
import { queueResponse, repository } from "../fixtures/merge";
import { view } from "../fixtures/panel";
import { file, pr, repo, rest, store } from "../fixtures/pulls";
import { ready } from "../fixtures/stacks";

const owner = { space: "s", pane: "p", repo };
const target = { ...owner, number: pr.number, head: pr.headRefOid, base: pr.baseRefOid };

function fixture() {
  const localStorage = store();
  const calls: Array<string> = [];
  const host = { machine: "", terminal: "t", offline: false, change: false, branch: "topic" };
  const { panel, actions } = view({
    localStorage,
    spaces: () => [
      { id: "s", machine: host.machine, tabs: [{ id: "tab" }], active: true },
      { id: "elsewhere", tabs: [{ id: "other" }] },
    ],
    panes: () => [
      { tab: "tab", pane: "p", terminal: host.terminal, cwd: "/checkout" },
      { tab: "tab", pane: "sibling", terminal: "t2", cwd: "/other" },
      { tab: "other", pane: "different", terminal: "t3", cwd: "/checkout" },
    ],
    terminals: () => [{ address: "t", labels: { "herdr.pr.11": pr.url } }],
    exec: async (cmd: string, args: Array<string>, options?: { cwd?: string }) => {
      if (cmd === "git") {
        expect(options?.cwd).toBe("/checkout");
        return { code: 0, stderr: "", stdout: args[0] === "branch" ? host.branch : "git@github.com:" + repo + ".git" };
      }
      expect(cmd).toBe("gh");
      expect(args.includes("--method")).toBeFalse();
      calls.push(args[3]);
      if (host.offline) {
        return { code: 1, stderr: "offline", stdout: "" };
      }
      if (host.change) {
        host.terminal = "replacement";
      }
      if (args[3] === "repos/" + repo) {
        return result(repository);
      }
      if (args[3] === "graphql") {
        if (args[5].includes("mergeQueue(")) {
          return result(queueResponse(false));
        }
        if (args[5].includes("pullRequests(")) {
          return feed([{ ...pr, ...ready, stackEntry: null }]);
        }
        const commit = {
          oid: pr.headRefOid,
          statusCheckRollup: {
            state: "PENDING",
            contexts: { nodes: [{ name: "Build", status: "IN_PROGRESS" }], totalCount: 1 },
          },
        };
        return snapshotResult({ ...pr, ...ready, reviewDecision: "APPROVED", commits: { nodes: [{ commit }] } });
      }
      return result(args[3].includes("/files?") ? [file] : { ...rest(pr), stack: null });
    },
  });
  const request = (name: string, args: Args = {}, deadline = Date.now() + 60_000) =>
    panel.requests.execute({ id: "1", name, args, deadline }, { notify() {} });
  return { request, host, calls, panel, actions, localStorage };
}

test("structured reads select a stable pane and leave focus, the current page and stored links untouched", async () => {
  const { panel, request, calls, actions, localStorage } = fixture();
  const previous = panel.page;
  expect(await request("prs.status")).toMatchObject({ selected: { space: "s", pane: "p" } });
  expect(calls).toHaveLength(0);
  await rejects(request("prs.list", { space: "s" }), /Several checkouts/);
  await rejects(request("prs.list", { space: "s", pane: "different" }), /No local/);
  await rejects(request("prs.list", { ...owner, repo: "Other/Repo" }), /does not match/);
  expect(calls).toHaveLength(0);
  expect(await request("prs.list", owner)).toMatchObject({
    ...owner,
    open: [{ number: 11, linked: true, head: target.head, base: target.base }],
    linked: [{ number: 11, reason: "Reported", drafts: 0 }],
  });
  expect(await request("prs.list", { space: "elsewhere" })).toMatchObject({
    space: "elsewhere",
    pane: "different",
    linked: [{ number: 11, reason: "Branch" }],
  });
  expect(calls).toEqual(["graphql", "graphql"]);
  expect(localStorage.getItem(JSON.stringify(["s", repo.toLowerCase()]))).toBeNull();
  expect(panel.page).toBe(previous);
  expect(panel.session.checkout).toBeNull();
  expect(actions).toHaveLength(0);
});

test("inspect reports checks, merge readiness and changed file metadata independently of selection", async () => {
  const { request } = fixture();
  expect(await request("prs.inspect", { ...target, page: 1 })).toMatchObject({
    ...owner,
    source: "github",
    pr: { number: 11, head: target.head, base: target.base, mergeState: "CLEAN" },
    checks: { state: "PENDING", items: [{ name: "Build", result: "Pending" }] },
    reviewDecision: "APPROVED",
    readiness: { label: "Checks pending", advisory: true, rulesKnown: true },
    changes: { page: 1, files: [{ path: file.filename }] },
  });
  for (const change of [{ head: "new" }, { base: "new" }]) {
    await rejects(request("prs.inspect", { ...target, ...change }), /changed/);
  }
  await rejects(request("prs.inspect", { ...target, base: undefined }), /base commit/);
  await rejects(request("prs.inspect", { ...target, page: 2 }), /out of range/);
  await rejects(request("prs.inspect", { ...target, number: "11" }), /positive/);
});

test("unsupported, offline, replaced and expired targets return errors without falling back to focus", async () => {
  const { request, host, calls } = fixture();
  host.machine = "remote";
  await rejects(request("prs.list", owner), /Remote/);
  host.machine = "";
  await rejects(request("prs.list", owner, Date.now() - 1), /expired/);
  expect(calls).toHaveLength(0);
  host.offline = true;
  await rejects(request("prs.list", owner), /offline/);
  host.offline = false;
  host.change = true;
  await rejects(request("prs.list", owner), /changed/);
});
