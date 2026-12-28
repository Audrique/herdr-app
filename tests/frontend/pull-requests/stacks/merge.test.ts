import { viewContext } from "../../../../defaults/mods/prs/pages/navigation.ts";
import { actionPanel, queueResponse } from "../fixtures/merge";
import { currentPage, place, visiblePage } from "../fixtures/panel";
import { repo, rest } from "../fixtures/pulls";
import { foundation, middle } from "../fixtures/stacks";
import { baseLayer, liveTip } from "./publication.test";
import { expect, test } from "bun:test";

test("a stale or hidden confirmation can't merge or create a stack under a changed session", async () => {
  for (const change of ["head", "retarget", "stack", "draft", "session", "unlink"]) {
    const { panel, calls, pick, done, switchSession, refreshed } = actionPanel(() => {
      const current = rest(foundation);
      if (change === "head") {
        current.head.sha = "new";
      }
      if (change === "retarget") {
        current.base.ref = "other";
      }
      if (change === "stack") {
        return { ...current, stack: { number: 8 } };
      }
      if (change === "draft") {
        return { ...current, draft: true };
      }
      if (change === "session") {
        switchSession();
      }
      if (change === "unlink") {
        panel.session.review.update(12, (entry) => {
          entry.reason = "Hidden";
        });
      }
      return current;
    });
    if (change === "unlink" || change === "session") {
      pick("Preview stack");
      pick("Create stack on GitHub…");
      pick("Create stack on GitHub");
    } else {
      place(panel, { kind: "detail", pr: foundation });
      pick("Merge pull request…");
      await done();
      pick("Rebase and merge…");
      pick("Confirm rebase and merge");
    }
    await done();
    expect(calls).toHaveLength(1);
    expect(refreshed()).toBeUndefined();
    if (change !== "session") {
      expect(currentPage(panel).error).toContain("changed");
    }
  }
});

test("the native stack map offers one atomic merge through the tip for every direct method", async () => {
  for (const [title, method] of [
    ["Squash and merge…", "squash"],
    ["Rebase and merge…", "rebase"],
    ["Create a merge commit…", "merge"],
  ]) {
    const { panel, calls, pick, done, cx, queueCalls, previewCalls } = actionPanel((args) => {
      if (args.includes("PUT")) {
        return { status: "merged", details: {} };
      }
      const layer = args[3].endsWith("/10") ? baseLayer : liveTip;
      return { ...rest(layer), stack: layer.stack };
    });
    panel.session.pulls = [liveTip, baseLayer];
    pick("View stack");
    const map = visiblePage(panel, "stack");
    const rows = panel.rows(map);
    expect(rows.at(-1)?.title).toBe("Merge entire stack…");
    expect(viewContext(map, rows).action).toBe("merge");
    map.selection.reconcile(rows, 1);
    panel.navigate("merge-options", cx);
    await done();
    const methods = panel.rows(currentPage(panel));
    expect(queueCalls[0]).toContain("ref=refs/heads/master");
    expect(queueCalls[0]).toContain("branch=master");
    expect(methods[0].title).toBe("Cancel");
    expect(methods.find((row) => row.title === "Squash and merge…")?.subtitle).toContain("One commit per PR");
    pick(title);
    expect(previewCalls).toHaveLength(0);
    expect(panel.rows(currentPage(panel)).some((row) => row.commitField)).toBeFalse();
    expect(calls).toHaveLength(0);
    pick("Merge 2 PRs");
    await done();
    expect(calls.map((args) => args[3])).toEqual([
      `repos/${repo}/pulls/10`,
      `repos/${repo}/pulls/11`,
      `repos/${repo}/pulls/11/merge-async`,
    ]);
    expect(calls[2].slice(-6)).toEqual([
      "-f",
      "sha=b",
      "-f",
      "merge_action=direct_merge",
      "-f",
      `merge_method=${method}`,
    ]);
  }
});

test("restacking opens the linked PR on GitHub without merging or changing the checkout", () => {
  const { panel, pick, cx, calls, policyCalls, switchSession } = actionPanel(() => ({}));
  const opened: Array<string> = [];
  cx.open_url = (url: string) => opened.push(url);
  panel.session.pulls = [baseLayer, { ...liveTip, mergeStateStatus: "BEHIND" }];
  pick("View stack");
  const map = visiblePage(panel, "stack");
  pick("Rebase stack on GitHub ↗");
  expect(currentPage(panel)).toBe(map);
  expect(opened).toEqual([`https://github.com/${repo}/pull/11`]);
  switchSession();
  panel.pick(map, "rebase-stack:11", cx);
  expect(opened).toHaveLength(1);
  expect(calls).toHaveLength(0);
  expect(policyCalls).toHaveLength(0);
});

test("a partial stack or one with a draft cannot be merged from its map", () => {
  for (const members of [
    [liveTip],
    [baseLayer],
    [baseLayer, { ...liveTip, isDraft: true }],
    [{ ...baseLayer, isDraft: true }, liveTip],
  ]) {
    const { panel, pick } = actionPanel(() => ({}));
    panel.session.pulls = members;
    pick("View stack");
    expect(panel.rows(currentPage(panel)).some((row) => row.id === "merge-options")).toBeFalse();
  }
});

test("native stack merges require every lower layer, show the full impact and poll the accepted request only", async () => {
  const stack = { number: 34, size: 2, base: { ref: "master" } };
  const lower = { ...foundation, stack: { ...stack, position: 1 } };
  const upper = { ...middle, stack: { ...stack, position: 2 } };
  const uuid = "630b9d5e-3f2a-4f7e-8b0c-2d5f9a8c1e42";
  const { panel, calls, pick, done, refreshed, cx } = actionPanel(
    (args) => {
      if (args.includes("PUT")) {
        return { status: "pending", details: { uuid } };
      }
      if (args[3].endsWith(uuid)) {
        return { status: "enqueued" };
      }
      const pr = args[3].endsWith("/10") ? lower : upper;
      return { ...rest(pr), stack: pr.stack };
    },
    undefined,
    () => queueResponse(true),
  );
  cx.sleep = async () => {};
  place(panel, { kind: "detail", pr: upper });
  for (const members of [[upper], [upper, { ...lower, isDraft: true }]]) {
    panel.session.pulls = members;
    expect(panel.rows(currentPage(panel)).some((r) => r.title === "Merge pull request…")).toBeFalse();
  }
  panel.session.pulls = [upper, lower];
  pick("Merge pull request…");
  await done();
  pick("Add to merge queue…");
  expect(panel.rows(currentPage(panel))[1].text).toContain("every open lower layer");
  pick("Queue 2 PRs");
  await done();
  expect(calls.map((args) => args[3])).toEqual([
    `repos/${repo}/pulls/10`,
    `repos/${repo}/pulls/11`,
    `repos/${repo}/pulls/11/merge-async`,
    `repos/${repo}/pulls/11/merge-async/${uuid}`,
  ]);
  expect(calls[2].slice(-6)).toEqual(["--method", "PUT", "-f", "sha=b", "-f", "merge_action=merge_queue"]);
  expect(calls.filter((args) => args.includes("PUT"))).toHaveLength(1);
  expect(refreshed()).toContain("is in the merge queue");
});

test("one open stack layer accepts a single edited message on the SHA-pinned asynchronous merge", async () => {
  const { panel, calls, pick, done } = actionPanel(
    (args) =>
      args.includes("PUT") ? { status: "merged", details: {} } : { ...rest(baseLayer), stack: baseLayer.stack },
    undefined,
    undefined,
    { ...baseLayer, squashTitle: "Foundation (#10)", squashBody: "" },
  );
  panel.session.pulls = [liveTip, baseLayer];
  place(panel, { kind: "detail", pr: baseLayer });
  pick("Merge pull request…");
  await done();
  pick("Squash and merge…");
  expect(panel.commitTitle.value()).toBe("Foundation (#10)");
  panel.commitBody.set_value("First layer only");
  pick("Confirm squash and merge");
  await done();
  expect(calls.map((args) => args[3])).toEqual([`repos/${repo}/pulls/10`, `repos/${repo}/pulls/10/merge-async`]);
  expect(calls[1].slice(-10)).toEqual([
    "-f",
    "sha=a",
    "-f",
    "merge_action=direct_merge",
    "-f",
    "merge_method=squash",
    "-f",
    "commit_title=Foundation (#10)",
    "-f",
    "commit_message=First layer only",
  ]);
});
