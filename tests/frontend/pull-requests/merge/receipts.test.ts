import { github } from "../../../../defaults/mods/prs/github/client.ts";
import { mergeOptions, publishAction } from "../../../../defaults/mods/prs/github/mutations.ts";
import { mergeResponse, readOutcomes, refreshOutcome } from "../../../../defaults/mods/prs/github/receipts.ts";
import { result } from "../fixtures/github";
import { queueResponse, repository } from "../fixtures/merge";
import { repo, rest } from "../fixtures/pulls";
import { baseLayer, foundation, liveTip } from "../fixtures/stacks";
import { expect, test } from "bun:test";

const uuid = "630b9d5e-3f2a-4f7e-8b0c-2d5f9a8c1e42";
const receipt = { status: "pending", details: { uuid, expected_head_sha: "b", merge_method: "squash" } };
function http(status: number, body: unknown) {
  return {
    code: status >= 400 ? 1 : 0,
    stdout: `HTTP/2.0 ${status} status\r\nContent-Type: application/json\r\n\r\n${JSON.stringify(body)}\n`,
    stderr: "gh: unrelated text",
  };
}
function observed(state = "OPEN", queued = false) {
  return {
    data: {
      viewer: { id: "user-1" },
      repository: {
        nameWithOwner: repo,
        p10: { ...baseLayer, state, isInMergeQueue: false },
        p11: { ...liveTip, state, isInMergeQueue: queued },
      },
    },
  };
}

function scenario(put: () => ReturnType<typeof result>, poll = () => result(receipt), snapshot = observed()) {
  const calls: Array<Array<string>> = [];
  let viewer = "user-1";
  let queue = false;
  const client = github(async (_cmd, args) => {
    calls.push(args);
    const path = args[3];
    if (args.includes("PUT")) {
      return put();
    }
    if (path.includes("merge-async/")) {
      return poll();
    }
    if (path === "graphql") {
      return result(args[5].includes("HerdrMergeResult") ? snapshot : queueResponse(queue, viewer));
    }
    if (path === "repos/" + repo) {
      return result(repository);
    }
    const pr = path.endsWith("/10") ? baseLayer : liveTip;
    return result({ ...rest(pr), stack: pr.stack });
  }, repo);
  async function merge(options: { account?: string; queued?: boolean; cancel?: boolean } = {}) {
    queue = !!options.queued;
    const reviewed = await mergeOptions(client, liveTip);
    viewer = options.account ?? viewer;
    const outcome = await publishAction(
      client,
      { kind: "merge", layers: [baseLayer, liveTip], method: queue ? "queue" : "squash", options: reviewed },
      async () => {},
      async () => {
        if (options.cancel) {
          throw new Error("Checkout changed.");
        }
      },
    );
    if ("stack" in outcome) {
      throw new Error("Expected merge receipt");
    }
    return outcome;
  }
  return {
    merge,
    client,
    writes: () => calls.filter((args) => args.includes("PUT")),
    polls: () => calls.filter((args) => args[3].includes("merge-async/")),
    snapshots: () => calls.filter((args) => args[5]?.includes("HerdrMergeResult")),
  };
}

test("unverified account and changed local checkout stop before the single PUT", async () => {
  const { merge, writes } = scenario(() => result({ status: "merged" }));
  expect(await merge({ account: "another" }).catch(String)).toContain("settings changed");
  expect(await merge({ cancel: true }).catch(String)).toContain("Checkout changed");
  expect(writes()).toHaveLength(0);
});

test("HTTP rejection keeps the actual blocker and a matching 409 observes the existing request", async () => {
  for (const status of [400, 403, 404, 405, 409, 422, 429]) {
    expect(() => mergeResponse(http(status, { message: "Approval required" }))).toThrow("Approval required");
  }
  const rejected = scenario(() => http(400, { status: "failed", details: { message: "Still a draft" } }));
  expect(await rejected.merge().catch(String)).toContain("Still a draft");
  expect(rejected.writes()).toHaveLength(1);
  expect(rejected.snapshots()).toHaveLength(0);
  const existing = scenario(
    () => http(409, receipt),
    () => result({ status: "merged" }),
  );
  expect((await existing.merge()).status).toBe("merged");
  expect(existing.writes()[0]).toContain("--include");
  expect(existing.writes()).toHaveLength(1);
  expect(existing.polls().map((args) => args[3])).toEqual([`repos/${repo}/pulls/11/merge-async/${uuid}`]);
});

test("unknown initial response reconciles by read only and never retries a merge", async () => {
  for (const put of [
    () => {
      throw new Error("Lost response");
    },
    () => ({ code: 1, stderr: "timeout", stdout: "" }),
    () => ({ code: 0, stderr: "", stdout: '{"status":' }),
    () => http(502, { message: "proxy error" }),
    () => http(202, { status: "unexpected" }),
    () => http(409, { ...receipt, details: { uuid, expected_head_sha: "different-head" } }),
    () => http(409, { ...receipt, details: { uuid } }),
    () => http(202, { ...receipt, details: { uuid: "NOT-A-UUID" } }),
  ]) {
    for (const state of ["OPEN", "MERGED"]) {
      const fixture = scenario(put, undefined, observed(state));
      const outcome = await fixture.merge();
      expect(outcome.status).toBe(state === "MERGED" ? "merged" : "pending");
      expect(outcome.outcomes?.get(10)).toBe(state === "MERGED" ? "Merged" : "Open");
      expect(outcome.uuid).toBeUndefined();
      expect(fixture.writes()).toHaveLength(1);
      expect(fixture.polls()).toHaveLength(0);
      expect(fixture.snapshots()).toHaveLength(1);
      expect(fixture.snapshots()[0][5]).toContain("isInMergeQueue");
    }
  }
});

test("mismatched final receipts cannot prove completion at dispatch, poll or manual refresh", async () => {
  for (const mismatch of [
    { expected_head_sha: "other" },
    { expected_head_sha: 42 },
    { merge_method: "rebase" },
    { merge_action: "merge_queue" },
    { bypass_rules: true },
  ]) {
    const unrelated = { status: "merged", details: { ...receipt.details, ...mismatch } };
    const direct = scenario(() => http(200, unrelated));
    const initial = await direct.merge();
    expect(initial.status).toBe("pending");
    expect(initial.uuid).toBeUndefined();
    expect(direct.polls()).toHaveLength(0);
    expect(direct.snapshots()).toHaveLength(1);
    const polling = scenario(
      () => http(202, receipt),
      () => result(unrelated),
    );
    const observed = await polling.merge();
    expect(observed.status).toBe("pending");
    expect(observed.uuid).toBe(uuid);
    const refreshed = await refreshOutcome(polling.client, [baseLayer, liveTip], "user-1", observed, "squash");
    expect(refreshed.status).toBe("pending");
    expect(polling.snapshots()).toHaveLength(2);
    expect(polling.writes()).toHaveLength(1);
  }
});

test("interrupted or exhausted polling retains the matching receipt, then reads each reviewed outcome", async () => {
  for (const timeout of [false, true]) {
    const fixture = scenario(
      () => http(202, receipt),
      () => {
        if (!timeout) {
          throw new Error("lost poll");
        }
        return result(receipt);
      },
    );
    const outcome = await fixture.merge();
    expect(outcome).toMatchObject({ status: "pending", uuid });
    expect(outcome.note).toContain("unconfirmed");
    expect(fixture.writes()).toHaveLength(1);
    expect(fixture.polls()).toHaveLength(timeout ? 5 : 1);
    expect(fixture.snapshots()).toHaveLength(1);
  }
});

test("queue acceptance is distinct from a confirmed merge, including mixed layer outcomes", async () => {
  const snapshot = observed("OPEN", true);
  snapshot.data.repository.p10.state = "MERGED";
  const fixture = scenario(() => http(200, { status: "enqueued" }), undefined, snapshot);
  const outcome = await fixture.merge({ queued: true });
  expect(outcome.status).toBe("enqueued");
  expect(outcome.outcomes?.get(10)).toBe("Merged");
  expect(outcome.outcomes?.get(11)).toBe("Queued");
  expect(fixture.writes()).toHaveLength(1);
  expect(fixture.writes()[0]).toContain("merge_action=merge_queue");
});

test("changed heads, redirected PRs and a switched account cannot confirm a merge", () => {
  const snapshot = observed("MERGED");
  snapshot.data.repository.p11.headRefOid = "another";
  snapshot.data.repository.p10.url = liveTip.url;
  const layers = [baseLayer, liveTip];
  const outcomes = readOutcomes(snapshot, repo, layers, "user-1");
  expect(outcomes.get(11)).toBe("Changed");
  expect(outcomes.get(10)).toBeUndefined();
  expect(() => readOutcomes(snapshot, repo, layers, "second")).toThrow("account");
});

test("a lost direct response is unconfirmed instead of reporting failure", async () => {
  const calls: Array<Array<string>> = [];
  const client = github(async (_cmd, args) => {
    calls.push(args);
    if (args.includes("PUT")) {
      throw new Error("lost");
    }
    if (args[3] === "graphql") {
      return result(args[5].includes("HerdrMergeResult") ? observed() : queueResponse(false));
    }
    return result(args[3].endsWith("/10") ? rest(foundation) : repository);
  }, repo);
  const options = await mergeOptions(client, foundation);
  const resultValue = await publishAction(
    client,
    { kind: "merge", layers: [foundation], method: "merge", options },
    async () => {},
    async () => {},
  );
  expect(resultValue).toMatchObject({ status: "pending" });
  expect(calls.filter((args) => args.includes("PUT"))).toHaveLength(1);
});
