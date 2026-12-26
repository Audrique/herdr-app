import { github, threads } from "../../../../defaults/mods/prs/github/client.ts";
import { lineThreads } from "../../../../defaults/mods/prs/review/patch.ts";
import { readPull, result, service, snapshotResult } from "../fixtures/github";
import { anchor, draft, parent, pr, repo } from "../fixtures/pulls";
import { expect, test } from "bun:test";
import { rejects } from "node:assert/strict";

test("a successful process without a GitHub comment ID is not a publication receipt", async () => {
  for (const response of [{}, null, { id: 0 }, { id: "wrong" }]) {
    const client = github(async (_cmd, args) => (readPull(args) ? snapshotResult(pr) : result(response)), repo);
    await rejects(
      client.post(pr, draft, () => {}),
      /Cannot verify/,
    );
    await rejects(
      client.post(pr, { id: "general", body: "Comment" }, () => {}),
      /Cannot verify/,
    );
  }
});

test("explicit raw GitHub posts target the reviewed SHA/side or the PR conversation", async () => {
  const { api, calls } = service();
  await api.post(pr, draft, () => {});
  expect(calls[1]).toEqual([
    "gh",
    "api",
    "--hostname",
    "github.com",
    `repos/${repo}/pulls/11/comments`,
    "--method",
    "POST",
    "-f",
    `body=${draft.body}`,
    "-f",
    "commit_id=123456789",
    "-f",
    "path=@some path",
    "-f",
    "side=LEFT",
    "-F",
    "line=4",
  ]);
  await api.post(pr, { id: "general", body: "general" }, () => {});
  expect(calls[3].slice(4)).toEqual([`repos/${repo}/issues/11/comments`, "--method", "POST", "-f", "body=general"]);
});

test("never publish, or offer a mixed-revision patch, if the PR moved", async () => {
  for (const update of [{ headRefOid: "new" }, { baseRefOid: "new" }, { url: parent.url }]) {
    const { api, calls } = service({ ...pr, ...update });
    await rejects(api.files(pr, 1));
    await rejects(api.post(pr, draft, () => {}));
    expect(calls.some((args) => args.includes("POST"))).toBe(false);
  }
  const missing = { ...pr, baseRefOid: "" };
  await rejects(
    service(missing).api.post(missing, { id: "general", body: "general" }, () => {}),
    /diff changed/,
  );
  const { api, calls } = service();
  await rejects(api.post(pr, { ...draft, anchor: { ...anchor, base: "older" } }, () => {}));
  expect(calls).toEqual([]);
});

test("general and inline comments retain their threads, without attaching a different side or revision", () => {
  const comment = {
    id: 1,
    body: "inline",
    created_at: "2026-01-02",
    path: anchor.path,
    line: anchor.line,
    side: anchor.side,
    commit_id: anchor.head,
  };
  const reply = { ...comment, id: 2, in_reply_to_id: 1 };
  const general = { id: 1, body: "general", created_at: "2026-01-01" };
  const groups = threads([general], [comment, reply]);
  expect(groups).toEqual([[general], [comment, reply]]);
  expect(lineThreads(groups, anchor)).toEqual([[comment, reply]]);
  for (const change of [{ side: "RIGHT" as const }, { head: "new" }, { path: "other" }, { line: 90 }]) {
    expect(lineThreads(groups, { ...anchor, ...change })).toEqual([]);
  }
  expect(lineThreads(threads([], [reply]), anchor)).toEqual([]);
});
