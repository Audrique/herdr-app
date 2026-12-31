import type { Args } from "../../../../defaults/mods/prs/control/target.ts";
import type { Detail } from "../../../../defaults/types/pulls.ts";
import { Review } from "../../../../defaults/mods/prs/review/drafts.ts";
import { expect, test } from "bun:test";
import { ok, rejects } from "node:assert/strict";
import { feed, result } from "../fixtures/github";
import { queueResponse } from "../fixtures/merge";
import { place, required, view } from "../fixtures/panel";
import { repo, rest, store } from "../fixtures/pulls";
import { baseLayer, foundation, liveTip, middle, top } from "../fixtures/stacks";

function fixture(append = false) {
  const localStorage = store();
  const review = new Review(localStorage, "s", repo);
  review.associate([10, 11, 12]);
  const writes: Array<Array<string>> = [];
  const pulls: Array<typeof foundation | typeof middle | typeof top | typeof baseLayer | typeof liveTip> = append
    ? [baseLayer, liveTip, top]
    : [foundation, middle, top];
  const host = { wrong: false, change: false, drop: false, account: "viewer" };
  const { panel, actions } = view({
    localStorage,
    spaces: () => [{ id: "s", tabs: [{ id: "tab" }], active: true }],
    terminals: () => [],
    exec: async (cmd: string, args: Array<string>) => {
      if (cmd === "git") {
        return { code: 0, stdout: args[0] === "branch" ? "unrelated" : "git@github.com:" + repo + ".git", stderr: "" };
      }
      if (args.includes("POST")) {
        writes.push(args);
        return result({
          number: 42,
          pull_requests: (host.wrong ? [middle, top] : pulls).map(({ number }) => ({ number })),
        });
      }
      if (args[3] === "graphql") {
        if (args[5].includes("HerdrReadScope(")) {
          return result(queueResponse(false, host.account));
        }
        return feed(
          pulls
            .map((pr: Detail) => ({
              ...pr,
              stackEntry: pr.stack
                ? {
                    position: pr.stack.position,
                    stack: { number: 42, baseRefName: "master", size: 2 },
                  }
                : null,
            }))
            .reverse(),
        );
      }
      const current = required(pulls.find((pr) => args[3].endsWith("/" + pr.number)));
      if (host.drop && current.number === 11) {
        review.setLinked(12, false);
      }
      return result({
        ...rest(host.change && current.number === 11 ? { ...current, headRefOid: "new" } : current),
        stack: "stack" in current ? current.stack : null,
      });
    },
  });
  panel.session.checkout = review;
  const page = place(panel, { kind: "list" });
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
  const targets = (append ? [liveTip, top] : pulls).map(({ number, headRefOid: head, baseRefOid: base }) => ({
    number,
    head,
    base,
  }));
  const preview = async (extra: Args = {}) => {
    const proposal = await run("preview", { action: append ? "append" : "create", targets, ...extra });
    ok("token" in proposal && "preview" in proposal);
    return proposal;
  };
  const confirm = (token: string) => run("confirm", { token, confirm: true });
  return { panel, page, actions, writes, targets, preview, confirm, run, host };
}

test("stack inspection and creation use the complete session proposal in base-first order", async () => {
  const { panel, page, actions, writes, targets, preview, confirm, run } = fixture();
  expect(await run("stack", { number: 11 })).toMatchObject({
    github: null,
    session: { size: 3, destination: "master", partial: false },
    proposal: { action: "create", targets },
  });
  expect(panel.page).toBe(page);
  expect(actions).toHaveLength(0);
  const proposal = await preview();
  expect(proposal.preview).toMatchObject({ adding: [10, 11, 12], stack: null });
  expect(writes).toHaveLength(0);
  expect(await confirm(proposal.token)).toMatchObject({ state: "created", stack: 42, added: 3 });
  expect(writes[0][3]).toBe("repos/" + repo + "/stacks");
  expect(writes[0].slice(-6)).toEqual([
    "-F",
    "pull_requests[]=10",
    "-F",
    "pull_requests[]=11",
    "-F",
    "pull_requests[]=12",
  ]);
});

test("append verifies the existing native tip but never submits it as a new layer", async () => {
  const { run, preview, confirm, writes, targets } = fixture(true);
  expect(await run("stack", { number: 11 })).toMatchObject({
    github: { number: 42, size: 2 },
    session: { size: 3 },
    proposal: { action: "append", targets },
  });
  const proposal = await preview();
  expect(proposal.preview).toMatchObject({ adding: [12], tip: 11, stack: 42 });
  expect(await confirm(proposal.token)).toMatchObject({ state: "appended", stack: 42, added: 1 });
  expect(writes[0][3]).toBe("repos/" + repo + "/stacks/42/add");
  expect(writes[0].filter((arg) => arg.startsWith("pull_requests"))).toEqual(["pull_requests[]=12"]);
});

test("reject malformed targets, changed commits, reordered selections and incomplete proposals", async () => {
  const { preview, targets, writes } = fixture();
  for (const selection of [
    [],
    [targets[0], targets[0]],
    [...targets].reverse(),
    targets.slice(0, 2),
    [{ ...targets[0], base: "stale" }, ...targets.slice(1)],
    [{ ...targets[0], other: true }, ...targets.slice(1)],
  ]) {
    await rejects(preview({ targets: selection }), /target|base-to-tip|distinct|proposal|changed/);
  }
  await rejects(preview({ number: 11 }), /only targets/);
  expect(writes).toHaveLength(0);
});

test("late tip and session-link changes abort append, and an ambiguous response is never replayed", async () => {
  for (const failure of ["change", "drop", "wrong"] as const) {
    const { host, preview, confirm, writes } = fixture(true);
    const { token } = await preview();
    host[failure] = true;
    expect(await confirm(token)).toMatchObject({ state: failure === "wrong" ? "unconfirmed" : "failed", ok: false });
    await rejects(confirm(token), /already used/);
    expect(writes).toHaveLength(failure === "wrong" ? 1 : 0);
  }
});
