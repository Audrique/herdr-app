import type { Args } from "../../../../defaults/mods/prs/control/target.ts";
import { Review } from "../../../../defaults/mods/prs/review/drafts.ts";
import { expect, test } from "bun:test";
import { ok, rejects } from "node:assert/strict";
import { result, snapshotResult } from "../fixtures/github";
import { queueResponse } from "../fixtures/merge";
import { place, view } from "../fixtures/panel";
import { draft, pr, repo, rest, store } from "../fixtures/pulls";

const pin = { number: pr.number, head: pr.headRefOid, base: pr.baseRefOid };
function fixture() {
  const localStorage = store();
  const review = new Review(localStorage, "s", repo);
  review.save(pr.number, draft);
  review.save(pr.number, { id: "general", body: "Read the new guide" });
  const writes: Array<Array<string>> = [];
  const host = {
    viewer: "one",
    terminal: "t1",
    agent: "t2",
    branch: "topic",
    fail: false,
    head: pin.head,
    swap: false,
  };
  const { panel, actions } = view({
    localStorage,
    spaces: () => [{ id: "s", tabs: [{ id: "tab" }], active: true }],
    panes: () => [
      { tab: "tab", pane: "p", terminal: host.terminal, cwd: "/checkout", program: { agent: false } },
      {
        tab: "tab",
        pane: "other",
        terminal: host.agent,
        cwd: "/checkout",
        status: "idle",
        program: { agent: true, name: "Fixture" },
        viewport: { left: 400, right: 800, top: 0, bottom: 400 },
      },
    ],
    exec: async (cmd: string, args: Array<string>) => {
      if (cmd === "git") {
        return { code: 0, stdout: args[0] === "branch" ? host.branch : "git@github.com:" + repo + ".git", stderr: "" };
      }
      if (cmd === "hc" || args.includes("POST") || args[5]?.includes("mutation(")) {
        writes.push([cmd, ...args]);
        if (host.fail) {
          throw new Error("Lost response");
        }
        if (cmd === "hc") {
          return result({});
        }
        return result(
          args.includes("POST")
            ? { id: 15 }
            : { data: { addPullRequestReview: { pullRequestReview: { id: "review", state: "COMMENTED" } } } },
        );
      }
      if (args[3] === "graphql") {
        if (args[5].includes("HerdrReadScope(")) {
          return result(queueResponse(false, host.viewer));
        }
        if (host.swap) {
          host.viewer = "changed";
        }
        return snapshotResult({ ...pr, id: "pr" });
      }
      return result({ ...rest({ ...pr, headRefOid: host.head }), stack: null });
    },
  });
  panel.session.checkout = review;
  place(panel, { kind: "detail", pr });
  let id = 0;
  const run = (name: string, args: Args = {}) =>
    panel.requests.execute(
      {
        id: "pr" + ++id,
        name: "prs." + name,
        deadline: Date.now() + 60_000,
        args: { space: "s", pane: "p", repo, ...args },
      },
      { notify() {} },
    );
  const preview = async (action: string, extra: Args = {}) => {
    const proposal = await run("preview", { ...pin, action, ...extra });
    ok("token" in proposal && "preview" in proposal);
    return proposal;
  };
  const confirm = (token: string) => run("confirm", { token, confirm: true });
  return { panel, review, actions, writes, host, run, preview, confirm };
}

test("cancel never writes, and a used or unconfirmed preview cannot publish", async () => {
  const { review, writes, run, preview, confirm } = fixture();
  const { token } = await preview("review");
  await rejects(run("confirm", { token, confirm: "true" }), /confirm=true/);
  expect(await run("cancel", { token })).toMatchObject({ state: "cancelled" });
  await rejects(confirm(token), /already used/);
  await rejects(confirm("different"), /expired/);
  expect(writes).toHaveLength(0);
  expect(review.drafts(pr.number)).toHaveLength(2);
});

test("expired previews and results cannot be revived after the retention window", async () => {
  const { preview, confirm, run, writes } = fixture();
  const real = Date.now;
  let now = real();
  Date.now = () => now;
  try {
    const first = await preview("review");
    now = first.expires;
    await rejects(confirm(first.token), /expired/);
    expect(writes).toHaveLength(0);
    const current = await preview("review");
    const posted = await confirm(current.token);
    ok("expires" in posted);
    now = posted.expires;
    await rejects(run("result", { token: current.token }), /expired/);
    expect(writes).toHaveLength(1);
  } finally {
    Date.now = real;
  }
});

test("comments and reviews publish the exact preview once and clear only acknowledged notes", async () => {
  const { review, actions, writes, run, preview, confirm } = fixture();
  await rejects(preview("review", { id: draft.id }), /single/);
  const one = await preview("comment", { id: draft.id });
  expect(one.preview).toMatchObject({ drafts: [draft], url: pr.url });
  expect(writes).toHaveLength(0);
  expect(await confirm(one.token)).toMatchObject({ state: "posted", published: 1 });
  await rejects(confirm(one.token), /already used/);
  expect(writes).toHaveLength(1);
  expect(writes[0]).toContain("body=" + draft.body);
  expect(review.drafts(pr.number)).toHaveLength(1);
  const all = await preview("review");
  expect(await confirm(all.token)).toMatchObject({ state: "posted", published: 1 });
  expect(await run("result", { token: all.token })).toMatchObject({ state: "posted" });
  expect(writes).toHaveLength(2);
  expect(writes[1]).toContain("body=Read the new guide");
  expect(review.drafts(pr.number)).toHaveLength(0);
  expect(actions).toHaveLength(0);
});

test("confirmation rechecks recipient, both local notes and the account at dispatch", async () => {
  const { review, writes, host, preview, confirm, panel } = fixture();
  const account = await preview("review");
  host.swap = true;
  expect(await confirm(account.token)).toMatchObject({ state: "failed", ok: false });
  host.swap = false;
  const changed = await preview("review");
  review.save(pr.number, { ...draft, body: "Edited" });
  expect(await confirm(changed.token)).toMatchObject({ state: "failed", ok: false });
  const busy = await preview("review");
  panel.sending.add(draft.id);
  expect(await confirm(busy.token)).toMatchObject({ state: "failed", ok: false });
  panel.sending.delete(draft.id);
  const moved = await preview("review");
  host.head = "new";
  expect(await confirm(moved.token)).toMatchObject({ state: "failed", ok: false });
  host.head = pin.head;
  const at = await preview("review");
  host.terminal = "t3";
  await rejects(confirm(at.token), /checkout changed/);
  host.terminal = "t1";
  host.branch = "another";
  await rejects(confirm(at.token), /checkout changed/);
  expect(writes).toHaveLength(0);
});

test("handoff selects only the verified idle neighbor and retains the notes", async () => {
  const { review, writes, host, preview, confirm } = fixture();
  const first = await preview("handoff");
  expect(first.preview).toMatchObject({ recipient: { address: "t2" }, keepsDrafts: true });
  host.agent = "t3";
  expect(await confirm(first.token)).toMatchObject({ state: "failed" });
  expect(writes).toHaveLength(0);
  const next = await preview("handoff");
  expect(await confirm(next.token)).toMatchObject({ state: "handed-off", recipient: "t3", kept: 2 });
  expect(writes[0].slice(0, 5)).toEqual(["hc", "send", "--if", "idle", "t3"]);
  expect(writes[0][5]).toContain(draft.body);
  expect(writes[0][5]).not.toContain(pr.title);
  expect(review.drafts(pr.number)).toHaveLength(2);
});

test("a lost response keeps drafts, reports uncertainty and never repeats a write", async () => {
  const { review, writes, host, run, preview, confirm } = fixture();
  const { token } = await preview("review");
  host.fail = true;
  expect(await confirm(token)).toMatchObject({ state: "unconfirmed", ok: false });
  await rejects(confirm(token), /already used/);
  expect(await run("result", { token })).toMatchObject({ state: "unconfirmed" });
  expect(writes).toHaveLength(1);
  expect(review.drafts(pr.number)).toHaveLength(2);
});
