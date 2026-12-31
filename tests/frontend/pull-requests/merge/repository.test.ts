import { actionPanel, queueResponse, repository } from "../fixtures/merge";
import { currentPage, place } from "../fixtures/panel";
import { repo } from "../fixtures/pulls";
import { middle } from "../fixtures/stacks";
import { expect, test } from "bun:test";

test("Merge loads the branch queue and repository settings on demand, then filters disallowed methods", async () => {
  for (const [changes, queued, titles] of [
    [{ allow_merge_commit: false, allow_rebase_merge: false }, false, ["Squash and merge…"]],
    [{ allow_squash_merge: false }, false, ["Create a merge commit…", "Rebase and merge…"]],
    [{ permissions: { push: false } }, true, []],
    [{ archived: true }, false, []],
    [{}, true, ["Add to merge queue…"]],
    [{ allow_merge_commit: false, allow_rebase_merge: false, allow_squash_merge: false }, false, []],
  ] as const) {
    const { panel, pick, done, calls, policyCalls, queueCalls } = actionPanel(
      () => {
        throw Error("unexpected PR request");
      },
      () => ({ ...repository, ...changes }),
      () => queueResponse(queued),
    );
    place(panel, { kind: "detail", pr: middle });
    panel.rows(currentPage(panel));
    expect(policyCalls).toHaveLength(0);
    expect(queueCalls).toHaveLength(0);
    pick("Merge pull request…");
    expect(panel.rows(currentPage(panel))).toEqual([]);
    await done();
    expect(policyCalls.map((args) => args.slice(3))).toEqual([
      [`repos/${repo}`, "-H", "X-GitHub-Api-Version: 2026-03-10"],
    ]);
    expect(queueCalls[0].slice(-6)).toEqual(["-f", "owner=Owner", "-f", "name=Repo", "-f", "branch=parent"]);
    expect(
      panel
        .rows(currentPage(panel))
        .filter((row) => row.action)
        .map((row) => row.title),
    ).toEqual(["Cancel", ...titles]);
    pick("Cancel");
    expect(calls).toHaveLength(0);
  }
});

test("unknown queue status is explicit and a different or incomplete repository cannot open merge options", async () => {
  for (const bad of [null, undefined, { id: 0 }, { default_branch: "" }, { full_name: "Someone/Else" }]) {
    const { panel, pick, done } = actionPanel(
      () => ({}),
      () => (bad ? { ...repository, ...bad } : repository),
      () => {
        throw Error("access denied");
      },
    );
    if (bad === undefined) {
      panel.session.scope = undefined;
    }
    place(panel, { kind: "detail", pr: middle });
    pick("Merge pull request…");
    await done();
    const rows = panel.rows(currentPage(panel));
    if (bad) {
      expect(currentPage(panel).error).toContain("Cannot verify repository settings");
      expect(rows.map((row) => row.title)).toEqual(["Go back"]);
    } else if (panel.session.scope) {
      expect(currentPage(panel).error).toContain("Cannot verify merge rules");
      expect(rows.map((row) => row.title)).toEqual(["Go back"]);
    } else {
      expect(rows.some((row) => row.text?.includes("Cannot verify merge rules"))).toBeTrue();
      expect(rows.some((row) => row.title === "Add to merge queue…")).toBeFalse();
      expect(rows.some((row) => row.title === "Squash and merge…")).toBeFalse();
    }
  }
});

test("even admins can only choose merge methods, not change repository settings", async () => {
  const { panel, pick, done, calls, policyCalls } = actionPanel(
    () => ({}),
    () => ({ ...repository, permissions: { admin: true, push: true }, delete_branch_on_merge: true }),
  );
  place(panel, { kind: "detail", pr: middle });
  pick("Merge pull request…");
  await done();
  const rows = () =>
    panel
      .rows(currentPage(panel))
      .map((row) => row.title ?? row.text)
      .join(" ");
  expect(rows()).not.toMatch(/cleanup|delete|remote branches/i);
  pick("Squash and merge…");
  expect(rows()).not.toMatch(/cleanup|delete|remote branches/i);
  expect(calls).toHaveLength(0);
  expect(policyCalls).toHaveLength(1);
  expect(policyCalls[0]).not.toContain("PATCH");
});

test("a policy change between selection and confirmation stops the write even with an unchanged PR", async () => {
  for (const change of [
    { id: 999 },
    { default_branch: "another" },
    { archived: true },
    { permissions: { push: false } },
    { allow_squash_merge: false },
    { queue: true },
  ]) {
    let confirmed = false;
    const { panel, pick, done, calls, policyCalls, queueCalls } = actionPanel(
      () => {
        throw Error("a write was attempted");
      },
      () => (confirmed ? { ...repository, ...change } : repository),
      () => queueResponse(confirmed && !!change.queue),
    );
    place(panel, { kind: "detail", pr: middle });
    pick("Merge pull request…");
    await done();
    pick("Squash and merge…");
    confirmed = true;
    pick("Confirm squash and merge");
    await done();
    expect(policyCalls).toHaveLength(2);
    expect(queueCalls).toHaveLength(2);
    expect(calls).toHaveLength(0);
    expect(currentPage(panel).error).toContain("settings changed");
  }
});

test("the GitHub viewer's default is checked only when the repository and queue permit it", async () => {
  for (const [preferred, allowSquash, queue, expected] of [
    ["SQUASH", true, false, "method:squash"],
    ["SQUASH", false, false, "method:merge"],
    ["REBASE", true, false, "method:merge"],
    ["SQUASH", true, true, "method:queue"],
  ] as const) {
    const { panel, pick, done, queueCalls, calls, cx } = actionPanel(
      () => {
        throw Error("unexpected write");
      },
      () => ({ ...repository, allow_rebase_merge: false }),
      () => ({
        data: {
          ...queueResponse(queue).data,
          repository: {
            ...queueResponse(queue).data.repository,
            viewerDefaultMergeMethod: preferred,
            mergeCommitAllowed: true,
            squashMergeAllowed: allowSquash,
            rebaseMergeAllowed: true,
          },
        },
      }),
    );
    place(panel, { kind: "detail", pr: middle });
    pick("Merge pull request…");
    await done();
    expect(queueCalls[0][5]).toContain("viewerDefaultMergeMethod");
    const rows = panel.rows(currentPage(panel));
    expect(rows.filter((row) => row.preferred).map((row) => row.id)).toEqual([expected]);
    expect(rows[currentPage(panel).at]?.id).toBe(expected);
    expect(rows.some((row) => row.id === "method:rebase")).toBeFalse();
    expect(rows.some((row) => row.id === "method:squash")).toBe(allowSquash && !queue);
    const menu = currentPage(panel);
    menu.selection.reconcile(rows, menu.at);
    panel.navigate("pick", cx);
    const confirmation = currentPage(panel);
    expect(confirmation.kind).toBe("confirm-action");
    expect(panel.rows(confirmation)[confirmation.at].title).toBe("Cancel");
    expect(calls).toEqual([]);
  }
});

function restrictions(nodes: Array<object>, linear = false, more = false) {
  return {
    data: {
      ...queueResponse(false).data,
      repository: {
        ...queueResponse(false).data.repository,
        viewerDefaultMergeMethod: "MERGE",
        ref: { refUpdateRule: { requiresLinearHistory: linear }, rules: { nodes, pageInfo: { hasNextPage: more } } },
      },
    },
  };
}

const restrict = (...allowedMergeMethods: Array<string>) => ({
  type: "PULL_REQUEST",
  parameters: { allowedMergeMethods },
});

test("only methods compatible with every rule on the target branch are offered", async () => {
  for (const [rules, expected] of [
    [restrictions([restrict("SQUASH", "REBASE"), restrict("MERGE", "SQUASH")]), ["method:squash"]],
    [restrictions([], true), ["method:squash", "method:rebase"]],
    [restrictions([{ type: "REQUIRED_LINEAR_HISTORY" }, restrict("MERGE")]), []],
    [restrictions([{ type: "MERGE_QUEUE" }]), ["method:queue"]],
    [restrictions([], false, true), []],
  ] as const) {
    const { panel, pick, done, calls, queueCalls } = actionPanel(
      () => ({}),
      undefined,
      () => rules,
    );
    place(panel, { kind: "detail", pr: middle });
    pick("Merge pull request…");
    await done();
    expect(queueCalls[0]).toContain("ref=refs/heads/parent");
    expect(queueCalls[0][5]).toContain("allowedMergeMethods");
    const rows = panel.rows(currentPage(panel));
    expect(rows.filter((row) => row.id?.startsWith("method:")).map((row) => row.id)).toEqual([...expected]);
    expect(calls).toEqual([]);
  }
});

test("a newly restricted method is rejected before sending a previously confirmed merge", async () => {
  let reviewed = false;
  const { panel, pick, done, calls } = actionPanel(
    () => ({}),
    undefined,
    () => restrictions(reviewed ? [restrict("REBASE")] : []),
  );
  place(panel, { kind: "detail", pr: middle });
  pick("Merge pull request…");
  await done();
  pick("Squash and merge…");
  reviewed = true;
  pick("Confirm squash and merge");
  await done();
  expect(currentPage(panel).error).toContain("settings changed");
  expect(calls).toEqual([]);
});
