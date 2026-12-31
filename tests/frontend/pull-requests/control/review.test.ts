import type { Args } from "../../../../defaults/mods/prs/control/target.ts";
import { Review } from "../../../../defaults/mods/prs/review/drafts.ts";
import { expect, test } from "bun:test";
import { rejects } from "node:assert/strict";
import { result, snapshotResult } from "../fixtures/github";
import { place, view } from "../fixtures/panel";
import { file, pr, repo, rest, store } from "../fixtures/pulls";

const pin = { number: pr.number, head: pr.headRefOid, base: pr.baseRefOid };
const comment = { ...pin, body: "Consider a second example" };
const inline = { ...comment, path: file.filename, side: "RIGHT", line: 6, start: 5 };

function fixture() {
  const localStorage = store();
  const host = { offline: false, calls: 0, branch: "topic" };
  const { panel, actions } = view({
    localStorage,
    spaces: () => [{ id: "s", tabs: [{ id: "tab" }], active: true }],
    exec: async (cmd: string, args: Array<string>) => {
      if (cmd === "git") {
        return { code: 0, stdout: args[0] === "branch" ? host.branch : "git@github.com:" + repo + ".git", stderr: "" };
      }
      host.calls++;
      expect(cmd).toBe("gh");
      expect(args.includes("--method")).toBeFalse();
      if (host.offline) {
        return { code: 1, stdout: "", stderr: "offline" };
      }
      if (args[3] === "graphql") {
        return snapshotResult({ ...pr, id: "pr" });
      }
      return result(args[3].includes("/files?") ? [file] : { ...rest(pr), stack: null });
    },
  });
  const review = new Review(localStorage, "s", repo);
  panel.session.checkout = review;
  const page = place(panel, { kind: "detail", pr });
  const run = (name: string, args: Args = {}) =>
    panel.requests.execute(
      {
        id: "1",
        name: "prs." + name,
        deadline: Date.now() + 60_000,
        args: { space: "s", pane: "p", repo, number: pr.number, ...args },
      },
      { notify() {} },
    );
  return { panel, host, review, actions, page, run };
}

test("link and unlink preserve drafts and match the UI's automatic link rules", async () => {
  const { review, run, panel, host, actions, page } = fixture();
  expect(await run("link", pin)).toMatchObject({ linked: true });
  expect(review.rows(panel.session.pulls)[0].reason).toBe("Linked");
  await run("draft", comment);
  host.offline = true;
  const before = host.calls;
  expect(await run("unlink")).toMatchObject({ linked: false });
  expect(review.rows([pr], { branch: "topic", reports: [pr.number] })).toHaveLength(0);
  expect(await run("drafts")).toMatchObject({ source: "local", drafts: [{ body: comment.body }] });
  expect(host.calls).toBe(before);
  await rejects(run("link"), /offline/);
  expect(review.read()[pr.number].reason).toBe("Hidden");
  expect(panel.page).toBe(page);
  expect(actions).toHaveLength(0);
});

test("pinned inline ranges use the actual patch and never accept stale, missing or mixed-side lines", async () => {
  const { review, run } = fixture();
  await rejects(run("draft", { ...inline, head: "old" }), /changed/);
  await rejects(run("draft", { ...inline, base: "old" }), /changed/);
  await rejects(run("draft", { ...inline, start: 3, line: 6 }), /outside/);
  await rejects(run("draft", { ...inline, start: 4, line: 6 }), /one side/);
  await rejects(run("draft", { ...inline, start: 6, line: 90 }), /one hunk/);
  await rejects(run("draft", { ...inline, path: "missing" }), /not found/);
  await rejects(run("draft", { ...comment, body: " " }), /comment/);
  expect(review.drafts(pr.number)).toHaveLength(0);
  await run("draft", inline);
  await run("draft", { ...inline, side: "LEFT", start: 3, line: 4 });
  expect(review.drafts(pr.number)).toMatchObject([
    {
      body: inline.body,
      anchor: { head: pin.head, base: pin.base, path: file.filename, side: "RIGHT", startLine: 5, line: 6 },
    },
    {
      body: inline.body,
      anchor: { head: pin.head, base: pin.base, path: file.filename, side: "LEFT", startLine: 3, line: 4 },
    },
  ]);
});

test("read, edit and discard one draft by ID without overwriting concurrent work", async () => {
  const { review, run, panel, host } = fixture();
  await run("draft", inline);
  const [first] = review.drafts(pr.number);
  await run("draft", comment);
  const id = first.id;
  expect(await run("drafts", { id })).toMatchObject({ drafts: [first] });
  await rejects(run("draft", { ...comment, id }), /previous/);
  await rejects(run("draft", { ...inline, id, previous: first.body }), /location/);
  panel.typing = true;
  await rejects(run("discard", { id, previous: first.body }), /current review/);
  panel.typing = false;
  panel.sending.add(id);
  await rejects(run("draft", { ...comment, id, previous: first.body }), /current review/);
  panel.sending.clear();
  await run("draft", { ...comment, id, previous: first.body, body: "Changed" });
  expect(review.drafts(pr.number)[0]).toEqual({ ...first, body: "Changed" });
  await rejects(run("discard", { id, previous: first.body }), /changed/);
  host.offline = true;
  await run("discard", { id, previous: "Changed" });
  expect(review.drafts(pr.number)).toHaveLength(1);
  await rejects(run("drafts", { id }), /No such local/);
  expect(review.drafts(pr.number)[0].body).toBe(comment.body);
});
