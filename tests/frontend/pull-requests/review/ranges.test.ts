import { ok, rejects } from "node:assert/strict";
import { expect, test } from "bun:test";
import { github } from "../../../../defaults/mods/prs/github/client.ts";
import { patchRows } from "../../../../defaults/mods/prs/review/patch.ts";
import { handoff, location, rangeAnchor, Review } from "../../../../defaults/mods/prs/review/drafts.ts";
import { visualLines } from "../../../../defaults/shared/input/visual-lines.ts";

const pr = {
  number: 7,
  headRefName: "topic",
  baseRefName: "main",
  isDraft: false,
  state: "OPEN",
  additions: 3,
  deletions: 2,
  changedFiles: 1,
  url: "https://github.com/acme/app/pull/7",
  headRefOid: "12345678",
  baseRefOid: "abcdef01",
  title: "remote title",
  body: "remote body",
};
const file = {
  status: "modified",
  additions: 3,
  deletions: 2,
  filename: "@a [$x] {owner}.ts",
  patch: "@@ -8,4 +10,5 @@\n before\n-one\n-two\n+safe\n+new\n+code\n after\n@@ -13 +16 @@\n end",
};
const rows = patchRows(pr, file);
const draft = { id: "local", body: '@file\n$() {owner} "😀', anchor: rangeAnchor(rows, 1, 3) };
const general = { id: "intro", body: "Look at this" };
const second = { id: "second", body: "Another", anchor: rangeAnchor(rows, 4, 6) };
function service(live = pr, published = { id: "R", state: "COMMENTED" }) {
  const calls: Array<Array<string>> = [];
  const api = github(async (cmd: string, args: Array<string>) => {
    calls.push([cmd, ...args]);
    const result = args.includes("POST")
      ? { id: 24 }
      : args[5]?.startsWith("query=query HerdrPull(")
        ? { data: { repository: { pullRequest: { id: "PR_7", ...live } } } }
        : { data: { addPullRequestReview: { pullRequestReview: published } } };
    return { code: 0, stdout: JSON.stringify(result), stderr: "" };
  }, "acme/app");
  return { api, calls };
}

test("visual selections preserve old/new coordinates across context and thread cards in either direction", () => {
  const { from, to } = visualLines(3, 1);
  expect(rangeAnchor(rows, from, to)).toMatchObject({ startLine: 8, line: 10, side: "LEFT" });
  expect(rangeAnchor(rows, 4, 7)).toMatchObject({ startLine: 11, line: 14, side: "RIGHT" });
  ok(rows[1].anchor);
  expect(rangeAnchor(rows, 1, 1)).toEqual(rows[1].anchor);
  const expanded = [...rows.slice(0, 5), { threads: [[]] }, ...rows.slice(5)];
  expect(rangeAnchor(expanded, 4, 7)).toEqual(second.anchor);
  expect(() => rangeAnchor(expanded, 5, 5)).toThrow("one hunk");
  expect(() => rangeAnchor(rows, 2, 4)).toThrow("one side");
  expect(() => rangeAnchor(rows, 7, 9)).toThrow("one hunk");
  expect(location(draft.anchor)).toContain(":8–10 (LEFT");
  const prompt = handoff(pr, [draft, general]);
  expect(prompt).toContain("Address all 2 review comments");
  expect(prompt).toContain(location(draft.anchor));
  expect(prompt).toContain(draft.body);
  expect(prompt).toContain(general.body);
  expect(prompt).not.toContain("remote");
});

test("one COMMENT review submits general and inline notes with raw variables in the same mutation", async () => {
  const { api, calls } = service();
  let checked = 0;
  await api.postReview(pr, [draft, general, second, { id: "other", body: "General too" }], () => checked++);
  expect(checked).toBe(1);
  expect(calls).toHaveLength(2);
  expect(calls[0][6]).toContain("number url id headRefOid baseRefOid");
  expect(calls[0][6]).not.toContain("statusCheckRollup");
  expect(calls[0].at(-1)).toBe("number=7");
  const args = calls[1];
  expect(args.slice(0, 6)).toEqual(["gh", "api", "--hostname", "github.com", "graphql", "-f"]);
  const query = args[6];
  expect(query).toContain("event: COMMENT");
  expect(query).toContain("commitOID: $head");
  expect(query).toContain("path: $path0, body: $note0, line: 10, side: LEFT, startLine: 8, startSide: LEFT");
  expect(query).toContain("path: $path1, body: $note1, line: 13, side: RIGHT, startLine: 11, startSide: RIGHT");
  expect(query).not.toContain(file.filename);
  expect(query).not.toContain(draft.body);
  expect(args).not.toContain("-F");
  for (const arg of [
    "pr=PR_7",
    "head=12345678",
    "path0=" + file.filename,
    "note0=" + draft.body,
    "note1=Another",
    "body=Look at this\n\nGeneral too",
  ]) {
    expect(args).toContain(arg);
  }
});

test("single range posting uses explicit REST start coordinates", async () => {
  const { api, calls } = service();
  await api.post(pr, draft, () => {});
  expect(calls[1].slice(-6)).toEqual(["-F", "line=10", "-F", "start_line=8", "-f", "start_side=LEFT"]);
});

test("batch stops on stale PR, malformed range, changed drafts or missing acknowledgement", async () => {
  for (const live of [
    { ...pr, headRefOid: "changed" },
    { ...pr, baseRefOid: "changed" },
  ]) {
    const { api, calls } = service(live);
    await rejects(
      api.postReview(pr, [draft], () => {}),
      /diff changed/,
    );
    expect(calls).toHaveLength(1);
  }
  for (const edit of [{ startLine: 10 }, { side: "RIGHT)" }, { line: "@file" }, { head: "changed" }]) {
    const { api, calls } = service();
    const bad = { ...draft, anchor: { ...draft.anchor } };
    Object.assign(bad.anchor, edit);
    await rejects(api.postReview(pr, [bad], () => {}));
    await rejects(api.post(pr, bad, () => {}));
    expect(calls).toHaveLength(0);
  }
  const { api, calls } = service();
  await rejects(
    api.postReview(pr, [general], () => {
      throw new Error("changed");
    }),
    /changed/,
  );
  expect(calls).toHaveLength(1);
  await rejects(
    service(pr, { id: "R", state: "PENDING" }).api.postReview(pr, [draft], () => {}),
    /confirm/,
  );
});

test("batch checkout and cleanup protect newly edited drafts, including changed coordinates", () => {
  const data = new Map<string, string>();
  const db = {
    getItem: (key: string) => data.get(key) ?? null,
    setItem: (key: string, value: string) => data.set(key, value),
  };
  const review = new Review(db, "space", "acme/app");
  for (const d of [draft, general, second]) {
    review.save(7, d);
  }
  const snapshot = review.drafts(7);
  review.checkNotes(7, snapshot);
  const edited = { ...draft, anchor: second.anchor };
  review.save(7, edited);
  expect(() => review.checkNotes(7, snapshot)).toThrow("changed");
  review.save(7, { ...general, body: "New text" });
  review.removePublished(7, snapshot);
  expect(review.drafts(7)).toEqual([edited, { ...general, body: "New text" }]);
});
