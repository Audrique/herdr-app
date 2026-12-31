import { checkStatus, github, mergeStatus } from "../../../../defaults/mods/prs/github/client.ts";
import { cardSizes } from "../../../../defaults/mods/prs/pages/measurements.ts";
import { urlFor } from "../../../../defaults/shared/projects/checkout.ts";
import { feed, readPull, result, service, snapshotResult } from "../fixtures/github";
import { listing } from "../fixtures/listing";
import { currentPage, required } from "../fixtures/panel";
import { draft, file, fork, parent, pr, pull, repo, rest } from "../fixtures/pulls";
import { ready } from "../fixtures/stacks";
import { expect, test } from "bun:test";
import { rejects } from "node:assert/strict";

test("check runs and status contexts handle pending, neutral, failed and successful results", async () => {
  expect(
    [
      { status: "IN_PROGRESS" },
      { conclusion: "NEUTRAL" },
      { state: "ERROR" },
      { state: "SUCCESS" },
      { conclusion: "TIMED_OUT" },
    ].map(checkStatus),
  ).toEqual(["Pending", "Skipped", "Failed", "Passed", "Failed"]);
  await rejects(service({ ...pr, headRefOid: "other" }).api.activity(pr), /diff changed/);
});

test("revision and activity queries work without the gh pr view baseRefOid export", async () => {
  const calls: Array<Array<string>> = [];
  const checks = [
    { name: "Build", conclusion: "SUCCESS" },
    { context: "Deploy", state: "PENDING" },
  ];
  let oid = pr.headRefOid;
  const api = github(async (cmd, args) => {
    calls.push(args);
    expect(cmd).toBe("gh");
    if (args[0] === "pr") {
      return { code: 1, stdout: "", stderr: 'Unknown JSON field: "baseRefOid"' };
    }
    if (args[3].includes("/files?")) {
      return result([file]);
    }
    expect(readPull(args)).toBeTrue();
    expect(args[5]).toContain("number url id headRefOid baseRefOid");
    expect(args.slice(6)).toEqual(["-f", "owner=Owner", "-f", "name=Repo", "-F", "number=11"]);
    if (!args[5].includes("reviewDecision")) {
      return snapshotResult(pr);
    }
    return snapshotResult({
      ...pr,
      reviewDecision: "APPROVED",
      commits: {
        nodes: [
          {
            commit: {
              oid,
              statusCheckRollup: { state: "FAILURE", contexts: { totalCount: 101, nodes: checks } },
            },
          },
        ],
      },
    });
  }, repo);
  const activity = await api.activity(pr);
  expect(activity).toMatchObject({
    reviewDecision: "APPROVED",
    checkCount: 101,
    checkState: "FAILURE",
    statusCheckRollup: checks,
  });
  const clean = { ...pr, mergeable: "MERGEABLE" as const, mergeStateStatus: "CLEAN", state: "OPEN" };
  expect(mergeStatus(clean, activity).label).toBe("Checks failed");
  expect(calls[0][5]).toContain("... on StatusContext");
  expect(calls[0][5]).toContain("... on CheckRun");
  expect(await api.files(pr, 1)).toEqual([file]);
  expect(calls[2][5]).not.toContain("statusCheckRollup");
  expect(calls).toHaveLength(3);
  oid = "different";
  await rejects(api.activity(pr), /diff changed/);
});

test("all open pages include drafts and fork PRs, deduplicate numbers and verify the destination", async () => {
  const calls: Array<Array<string>> = [];
  const first = Array.from({ length: 100 }, (_, i) => ({ ...pull(i + 20, "feature", "main"), state: "OPEN" }));
  const api = github(async (cmd: string, args: Array<string>) => {
    expect(cmd).toBe("gh");
    calls.push(args);
    return calls.length === 1
      ? feed(first, "another")
      : feed([first[99], { ...fork, state: "OPEN", isDraft: true }, { ...parent, state: "CLOSED" }]);
  }, repo);
  const open = await api.openPulls();
  expect(open).toHaveLength(101);
  expect(open.at(-1)).toMatchObject({ number: 13, isDraft: true });
  expect(calls[0].slice(0, 4)).toEqual(["api", "--hostname", "github.com", "graphql"]);
  expect(calls[0][5]).toContain("states: [OPEN]");
  expect(calls[0].slice(-4)).toEqual(["-f", "owner=Owner", "-f", "name=Repo"]);
  expect(calls[1].slice(-2)).toEqual(["-f", "cursor=another"]);
  const wrong = github(async () => feed([{ ...pr, state: "OPEN", url: urlFor("Other/Repo", 11) }]), repo);
  await rejects(wrong.openPulls(), /different PR/);
});

test("a list cannot combine pages from different accounts or repository identities", async () => {
  for (const [viewer, project] of [
    ["user-2", "repo-1"],
    ["user-1", "repo-2"],
    ["", ""],
  ]) {
    let first = true;
    const api = github(async () => {
      const pageInfo = { hasNextPage: first, endCursor: first ? "more" : null };
      const data = {
        viewer: { id: first ? "user-1" : viewer },
        repository: {
          id: first ? "repo-1" : project,
          nameWithOwner: repo,
          pullRequests: { nodes: [], pageInfo },
        },
      };
      first = false;
      return result({ data });
    }, repo);
    await rejects(api.openPulls(), /account or repository changed/);
  }
});

test("a repeated pagination cycle stops even when it spans several cursors", async () => {
  const cursors = ["a", "b", "a"];
  let reads = 0;
  const client = github(async () => feed([], cursors[reads++]), repo);
  await rejects(client.openPulls(), /cursor/);
  expect(reads).toBe(3);
});

test("incomplete GitHub replies cannot authorize further review or merge commands", async () => {
  for (const change of [{ draft: undefined }, { head: { sha: null } }, { stack: { number: 1, position: 0 } }]) {
    const client = github(async () => result({ ...rest(pr), ...change }), repo);
    await rejects(client.pull(pr.number));
  }
  const commands: Array<string> = [];
  const client = github(async (_, args) => {
    commands.push(args[3]);
    return result({ errors: [{ message: "Partial result" }], data: { repository: { pullRequest: pr } } });
  }, repo);
  await rejects(
    client.post(pr, draft, () => {}),
    /could not complete/,
  );
  expect(commands).toEqual(["graphql"]);
});

test("one list query covers 16 linked open PRs and proposes the two layers above the GitHub tip", async () => {
  const count = 16;
  const stack = { number: 30, size: count - 2, baseRefName: "main" };
  const chain = Array.from({ length: count }, (_, i) => ({
    ...pull(100 + i, `topic-${i}`, i ? `topic-${i - 1}` : "main"),
    ...ready,
    state: "OPEN",
    headRefOid: `commit-${i + 1}`,
    baseRefOid: `commit-${i}`,
    isDraft: false,
    updatedAt: "same",
    stackEntry: i < stack.size ? { position: i + 1, stack } : null,
  }));
  const { host, panel, tick, rows, calls, cx } = listing();
  const tip = required(chain.at(-1));
  const withoutMembership = listing();
  withoutMembership.host.open = chain.map(({ stackEntry, ...card }) => {
    withoutMembership.host.details.set(card.number, {
      ...rest(card),
      draft: false,
      stack: stackEntry && {
        number: stack.number,
        size: stack.size,
        base: { ref: "main" },
        position: stackEntry.position,
      },
    });
    return card;
  });
  withoutMembership.host.branch = tip.headRefName;
  await withoutMembership.tick();
  expect(withoutMembership.calls).toHaveLength(count + 1);
  expect(withoutMembership.rows()[1].banner).toMatchObject({ number: 30, size: count, proposed: 2 });

  host.open = chain.slice().reverse();
  host.branch = tip.headRefName;
  await tick();
  expect(calls).toEqual(["graphql"]);
  expect(rows()[1].banner).toMatchObject({ number: 30, base: "main", size: count, proposed: 2 });
  expect(rows().filter((r: { pr?: unknown }) => r.pr)).toHaveLength(count);
  expect(cardSizes(rows().slice(0, -1))?.slice(0, 3)).toEqual([32, 36, 40]);
  expect(cardSizes(rows().slice(0, 4))).toBeUndefined();
  expect(panel.session.pulls[0].stack).toBeNull();
  expect(panel.session.pulls.at(-1)?.stack).toMatchObject({ number: 30, position: 1, size: count - 2 });
  expect(panel.session.pulls[0]).not.toHaveProperty("stackEntry");

  // An addition changes membership while leaving the refs and updatedAt
  // untouched. The previous map must never replace a new list response.
  stack.size = count;
  host.open = chain.map((pr, i) => ({ ...pr, stackEntry: { stack, position: i + 1 } }));
  currentPage(panel).nextRefresh = 0;
  await tick();
  expect(calls).toEqual(["graphql", "graphql"]);
  expect(rows()[1].banner).toMatchObject({ number: 30, size: count, proposed: 0 });

  // Even a just-loaded summary isn't a full detail response.
  host.details.set(tip.number, {
    ...rest(tip),
    body: "Fresh description",
    draft: false,
    stack: { number: 30, size: count, position: count, base: { ref: "main" } },
  });
  panel.open(tip.number, cx);
  await tick();
  expect(required(currentPage(panel).pr).body).toBe("Fresh description");
  expect(calls[2]).toBe("repos/Owner/Repo/pulls/115");
});

test("incomplete membership falls back to one REST detail, and post-write refresh checks linked PRs", async () => {
  const { host, panel, calls, tick, cx } = listing();
  const card = {
    ...pr,
    state: "OPEN",
    stackEntry: { position: 0, stack: { number: 17, size: 2, baseRefName: "main" } },
  };
  host.labels = { "herdr.pr.11": pr.url };
  host.open = [card];
  await tick();
  expect(calls).toEqual(["graphql", "repos/Owner/Repo/pulls/11"]);
  host.open = [{ ...card, stackEntry: null }];
  panel.refresh(cx, false, "Created GitHub stack #17.");
  await tick();
  expect(calls.slice(2)).toEqual(["graphql", "repos/Owner/Repo/pulls/11"]);
});

test("only an unsupported stack field falls back to the older query throughout pagination", async () => {
  const calls: Array<string> = [];
  const client = github(async (_cmd: string, args: Array<string>) => {
    calls.push(args[5]);
    if (calls.length === 1) {
      return { code: 1, stdout: "", stderr: "gh: Field 'stackEntry' doesn't exist on type 'PullRequest'" };
    }
    return calls.length === 2 ? feed([{ ...pr, state: "OPEN" }], "next") : feed([{ ...fork, state: "OPEN" }]);
  }, repo);
  const rows = await client.openPulls();
  expect(rows).toHaveLength(2);
  expect(rows[0].stack).toBeUndefined();
  expect(calls[0]).toContain("stackEntry { position stack { number size baseRefName } }");
  expect(calls[1]).not.toContain("stackEntry");
  expect(calls[2]).toBe(calls[1]);
  let requests = 0;
  const limited = github(async () => {
    requests++;
    return { code: 1, stdout: "", stderr: "rate limited" };
  }, repo);
  await rejects(limited.openPulls(), /rate limited/);
  expect(requests).toBe(1);
});

test("individual REST reads preserve draft, merge, origin and revision metadata including native stack position", async () => {
  const stack = { number: 23, size: 3, base: { ref: "main" }, position: 2 };
  const data = {
    ...rest(pr),
    stack,
    draft: true,
    user: { login: "maya" },
    changed_files: 4,
    additions: 19,
    deletions: 5,
  };
  const read = (response: object) => github(async () => result(response), repo).pull(data.number);
  expect(await read(data)).toMatchObject({
    ...pr,
    stack,
    isDraft: true,
    state: "OPEN",
    author: data.user,
    changedFiles: 4,
    additions: 19,
    deletions: 5,
  });
  expect((await read({ ...data, state: "closed", merged: true })).state).toBe("MERGED");
  expect((await read({ ...data, state: "closed", merged: false })).state).toBe("CLOSED");
  await rejects(read({ ...data, html_url: parent.url }), /different PR/);
  await rejects(read({ ...data, html_url: null }), /different PR/);
  const calls: Array<string> = [];
  const api = github(async (cmd: string) => {
    calls.push(cmd);
    return result(data);
  }, repo);
  for (const n of [0, -1, 1.5, "11/comments"]) {
    await rejects(api.pull(n), /Invalid PR number/);
  }
  expect(calls).toEqual([]);
});
