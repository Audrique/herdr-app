import { github, mergeStatus } from "../../../../defaults/mods/prs/github/client.ts";
import { Review } from "../../../../defaults/mods/prs/review/drafts.ts";
import type { Activity } from "../../../../defaults/types/pulls.ts";
import { readPull, result, snapshotResult } from "../fixtures/github";
import { actionPanel, queueResponse } from "../fixtures/merge";
import { currentPage, place, required, tasks, view } from "../fixtures/panel";
import { pr, repo, rest, store } from "../fixtures/pulls";
import { middle } from "../fixtures/stacks";
import { baseLayer, liveTip } from "../stacks/publication.test";
import { expect, test } from "bun:test";

test("REST conflict detection is independent of merge restrictions, checks, reviews and draft state", async () => {
  for (const [mergeable, mergeable_state, label, methods] of [
    [true, "clean", "Mergeable", "all"],
    [true, "draft", "Draft", "none"],
    [false, "dirty", "Conflicts", "none"],
    [false, "clean", "Conflicts", "none"],
    [null, "unknown", "Checking", "none"],
    [true, "behind", "Behind", "queue"],
    [true, "blocked", "Blocked", "queue"],
    [true, "unstable", "Check status", "all"],
    [true, "has_hooks", "Hooks", "all"],
    [true, "unknown", "No conflicts", "all"],
  ]) {
    const api = github(async () => result({ ...rest(pr), mergeable, mergeable_state }), repo);
    const response = await api.pull(11);
    expect(mergeStatus(response)).toMatchObject({ label, methods });
  }
  for (const [activity, label] of [
    [{ ...middle, statusCheckRollup: [{ ...middle, status: "IN_PROGRESS" }] }, "Checks pending"],
    [{ ...middle, statusCheckRollup: [{ ...middle, conclusion: "FAILURE" }] }, "Checks failed"],
    [{ ...middle, reviewDecision: "CHANGES_REQUESTED" }, "Changes requested"],
    [{ ...middle, reviewDecision: "REVIEW_REQUIRED" }, "Review required"],
  ] satisfies Array<[Activity, string]>) {
    expect(mergeStatus(middle, activity).label).toBe(label);
  }
  expect(mergeStatus({ ...middle, isDraft: true }).label).toBe("Draft");
  expect(mergeStatus({ ...middle, state: "MERGED" }).label).toBe("Merged");
  expect(mergeStatus({ ...middle, state: "CLOSED" }).label).toBe("Closed");
});

test("when GitHub resolves mergeability between reads, only activity for the same commits can complete it", async () => {
  for (const moved of [false, true]) {
    const { panel } = view({
      exec: async (_: string, args: Array<string>) => {
        if (readPull(args)) {
          return snapshotResult({ ...middle, headRefOid: moved ? "moved" : middle.headRefOid });
        }
        return result(
          args[3].includes("/comments?") ? [] : { ...rest(middle), mergeable: null, mergeable_state: "unknown" },
        );
      },
    });
    const { cx, done } = tasks();
    panel.session.checkout = new Review(store(), "s", repo);
    panel.open(11, cx);
    await done();
    expect(required(currentPage(panel).pr).mergeable).toBe(moved ? "UNKNOWN" : "MERGEABLE");
    const title = moved ? "Refresh merge status" : "Merge pull request…";
    expect(panel.rows(currentPage(panel)).some((row) => row.title === title)).toBeTrue();
  }
});

test("Overview updates a clean REST badge when newer activity reports a blocker on the same revision", async () => {
  const { panel } = view({
    exec: async (_: string, args: Array<string>) => {
      if (readPull(args)) {
        return snapshotResult({ ...middle, mergeStateStatus: "BLOCKED" });
      }
      return result(args[3].includes("/comments?") ? [] : rest(middle));
    },
  });
  const { cx, done } = tasks();
  panel.session.checkout = new Review(store(), "s", repo);
  panel.open(11, cx);
  await done();
  expect(required(currentPage(panel).pr).mergeStateStatus).toBe("BLOCKED");
  expect(panel.rows(currentPage(panel)).find((row) => row.id === "merge-options")?.tag).toBe("Queue only");
});

test("blocked rules leave a queue route while conflicts and unknown lower layers prevent merging", async () => {
  const { panel, pick, calls, done } = actionPanel(
    () => {
      throw Error("unexpected request");
    },
    undefined,
    () => queueResponse(true),
  );
  place(panel, { kind: "detail", pr: liveTip });
  for (const mergeable of ["UNKNOWN", "CONFLICTING"] as const) {
    panel.session.pulls = [{ ...baseLayer, mergeable }, liveTip];
    expect(panel.rows(currentPage(panel)).some((row) => row.title === "Review #10")).toBeTrue();
    expect(panel.rows(currentPage(panel)).some((row) => row.id === "merge-options")).toBeFalse();
  }
  panel.session.pulls = [{ ...baseLayer, mergeStateStatus: "BLOCKED" }, liveTip];
  pick("Merge pull request…");
  await done();
  expect(
    panel
      .rows(currentPage(panel))
      .filter((row) => row.action)
      .map((row) => row.title),
  ).toEqual(["Cancel", "Add to merge queue…"]);
  expect(calls).toHaveLength(0);
});

test("a changed merge status invalidates an otherwise identical confirmation before the PUT", async () => {
  for (const change of [
    { mergeable: false },
    { mergeable: null },
    { mergeable_state: "blocked" },
    { mergeable_state: "unstable" },
  ]) {
    const { panel, pick, calls, done, refreshed } = actionPanel(() => ({ ...rest(middle), ...change }));
    place(panel, { kind: "detail", pr: middle });
    pick("Merge pull request…");
    await done();
    pick("Squash and merge…");
    pick("Confirm squash and merge");
    await done();
    expect(calls).toHaveLength(1);
    expect(calls[0].includes("PUT")).toBeFalse();
    expect(currentPage(panel).error).toContain("#11");
    expect(refreshed()).toBeUndefined();
  }
});
