import { viewContext } from "../../../../defaults/mods/prs/pages/navigation.ts";
import { actionPanel, queueResponse } from "../fixtures/merge";
import { currentPage, required, visiblePage } from "../fixtures/panel";
import { draft, pull, rest } from "../fixtures/pulls";
import { baseLayer, baseStack, liveTip } from "../fixtures/stacks";
import { expect, test } from "bun:test";

function selectedPulls(
  response: (args: Array<string>, number: number, card: ReturnType<typeof pull>) => object,
  queue = false,
  activity?: (number: number) => object,
  branches?: { bases: Array<string>; allowed: (base: string) => Array<string> },
) {
  const cards = [10, 11, 12].map((n) => ({
    ...pull(n, `feature-${n}`, branches?.bases[n - 10] ?? "master"),
    headRefOid: `head-${n}`,
    state: "OPEN",
    isDraft: false,
  }));
  const fixture = actionPanel(
    (args) => {
      const number = Number(args[3].split("/")[4]);
      return response(args, number, cards.find((card) => card.number === number)!);
    },
    undefined,
    (args) => {
      if (!args[5].includes("reviewDecision")) {
        const response = queueResponse(queue);
        if (!branches) {
          return response;
        }
        const allowedMergeMethods = branches.allowed(required(args.at(-1)).slice("branch=".length));
        const rule = { type: "PULL_REQUEST", parameters: { allowedMergeMethods } };
        const ref = { rules: { nodes: [rule], pageInfo: { hasNextPage: false } } };
        return {
          data: {
            ...response.data,
            repository: { ...response.data.repository, ref, viewerDefaultMergeMethod: "SQUASH" },
          },
        };
      }
      const number = Number(args.at(-1)?.split("=")[1]);
      return {
        data: {
          repository: { pullRequest: { ...cards.find((card) => card.number === number), ...activity?.(number) } },
        },
      };
    },
  );
  const { panel, cx } = fixture;
  panel.session.pulls = cards;
  const list = visiblePage(panel, "list");
  const rows = panel.rows(list);
  list.at = list.selection.reconcile(rows, 0);
  const key = (key: string) => panel.navigate(key, cx);
  key("visual");
  key("last");
  expect(viewContext(list)).toEqual({ page: "list", lines: 0, pulls: 3 });
  return { ...fixture, key, list };
}

test("PR range skips cards, confirms a method, merges serially and accepts only our new base", async () => {
  let base = "abcdef012";
  const progress: Array<string> = [];
  const { panel, key, list, pick, done, calls, cx, refreshed } = selectedPulls((args, number, card) => {
    if (!args.includes("PUT")) {
      return { ...rest({ ...card, baseRefOid: base }), draft: false };
    }
    progress.push(required(currentPage(panel).note));
    expect(args).toContain(`sha=head-${number}`);
    expect(args).toContain("merge_method=squash");
    base = `merged-${number}`;
    return { merged: true, sha: base };
  });
  key("up");
  key("skip");
  key("down");
  expect(viewContext(list).pulls).toBe(2);
  key("merge-options");
  await done();
  expect(calls).toHaveLength(2);
  pick("Squash and merge…");
  const confirm = visiblePage(panel, "batch");
  expect(confirm.title).toBe("Merge 2 PRs?");
  expect(viewContext(confirm).popup).toBeTrue();
  expect(confirm.control).toBeUndefined();
  expect(panel.rows(confirm).map((row) => row.title)).toEqual(["Squash and merge"]);
  key("last");
  expect(calls.every((args) => !args.includes("PUT"))).toBeTrue();
  pick("Squash and merge");
  panel.submitBatch(visiblePage(panel, "batch"), cx);
  await done();
  expect(progress).toEqual(["Merging #10 · 1 / 2", "Merging #12 · 2 / 2"]);
  expect(visiblePage(panel, "batch").result).toBe("Merged 2 PRs");
  expect(currentPage(panel).title).toBe("Merged 2 PRs");
  expect(panel.rows(confirm)[1].collapsed).toBeTrue();
  pick("Pull requests");
  expect(
    panel
      .rows(confirm)
      .slice(2)
      .map((row) => row.title),
  ).toEqual(["#10", "#12"]);
  pick("Pull requests");
  expect(panel.rows(confirm)).toHaveLength(2);
  key("cancel");
  expect(refreshed()).toBe("Merged 2 PRs");
});

test("PR range cancels on reorder, empty ranges and Escape never act on the card underneath", () => {
  const { panel, list, key, calls } = selectedPulls(() => ({}));
  key("cancel");
  expect(list.range).toBeUndefined();
  key("visual");
  key("skip");
  key("close-selection");
  expect(viewContext(list).pulls).toBe(0);
  key("first");
  panel.session.review.update(10, (item) => {
    item.reason = "Hidden";
  });
  key("merge-options");
  expect(list.range).toBeUndefined();
  expect(calls).toHaveLength(0);
  expect(currentPage(panel)).toBe(list);
});

test("closing PRs requires confirmation, preserves drafts and stops at the first changed head", async () => {
  const closed: Array<number> = [];
  const { panel, key, pick, done } = selectedPulls((args, number, card) => {
    if (!args.includes("PATCH")) {
      return { ...rest(closed.length ? { ...card, headRefOid: "moved" } : card), draft: false };
    }
    expect(args).toContain("state=closed");
    closed.push(number);
    return { number, state: "closed", merged: false };
  });
  panel.session.review.save(10, draft);
  key("close-list");
  await done();
  expect(closed).toEqual([]);
  pick("Close 3 PRs");
  await done();
  expect(closed).toEqual([10]);
  expect(visiblePage(panel, "batch").result).toBe("Closed 1 of 3 PRs");
  expect(panel.session.review.drafts(10)).toEqual([draft]);
  expect(panel.rows(currentPage(panel))[2].status).toBe("Skipped");
});

test("batch preflight rejects conflicts and native stacks; later base changes and hidden visits stop writes", async () => {
  for (const reason of ["dirty", "stack", "base", "hidden"]) {
    let writes = 0;
    const { panel, key, pick, done, switchSession } = selectedPulls((args, number, card) => {
      if (args.includes("PUT")) {
        writes++;
        if (reason === "hidden") {
          switchSession();
        }
        return { merged: true, sha: "expected" };
      }
      const snapshot = { ...rest({ ...card, baseRefOid: writes ? "unrelated" : card.baseRefOid }), draft: false };
      if (number === 12 && reason === "dirty") {
        return { ...snapshot, mergeable: false, mergeable_state: "dirty" };
      }
      return number === 12 && reason === "stack" ? { ...snapshot, stack: baseStack } : snapshot;
    });
    key("merge-options");
    await done();
    if (reason === "dirty" || reason === "stack") {
      expect(currentPage(panel).error).toContain("#12");
      expect(writes).toBe(0);
      continue;
    }
    pick("Squash and merge…");
    key("last");
    pick("Squash and merge");
    await done();
    expect(writes).toBe(1);
    expect(visiblePage(panel, "batch").result).toContain("Merged 1 of 3");
  }
});

test("m on a single painted card or a one-card range uses the regular merge confirmation", async () => {
  for (const visual of [false, true]) {
    const { panel, key, list, pick, done, calls, refreshed } = selectedPulls((args, _, card) =>
      args.includes("PUT") ? { merged: true } : { ...rest(card), mergeable_state: "unstable" },
    );
    key("cancel");
    key("first");
    key("up");
    key("merge-options");
    expect(currentPage(panel)).toBe(list);
    key("down");
    expect(viewContext(list, panel.rows(list)).action).toBe("merge");
    if (visual) {
      key("visual");
    }
    key("merge-options");
    await done();
    const menu = visiblePage(panel, "merge");
    expect(menu.layers.map((pr) => pr.number)).toEqual([10]);
    expect(menu.reason).toBe("Check status");
    expect(panel.rows(menu).some((row) => row.title === "Cancel")).toBeFalse();
    pick("Squash and merge…");
    expect(currentPage(panel).at).toBe(0);
    expect(calls.some((args) => args.includes("PUT"))).toBeFalse();
    expect(currentPage(panel).title).toBe("Merge #10?");
    expect(currentPage(panel).control).toBeUndefined();
    key("pick");
    await done();
    expect(calls.at(-1)).toContain("sha=head-10");
    expect(currentPage(panel).title).toBe("Merged #10");
    expect(panel.rows(currentPage(panel)).map((row) => row.status)).toEqual(["Passed"]);
    expect(refreshed()).toBeUndefined();
    key("close-popup");
    expect(refreshed()).toContain("Merged #10");
  }
});

test("nonblocking CI warns while a required review or hard blocker prevents direct batch writes", async () => {
  for (const state of ["unstable", "has_hooks", "unknown", "behind", "blocked", "draft", "required", "checking"]) {
    const { panel, key, done, calls } = selectedPulls(
      (_, number, card) => ({
        ...rest(card),
        mergeable: number === 11 && state === "checking" ? null : true,
        mergeable_state: number === 11 && state !== "required" ? state : "clean",
      }),
      false,
      (number) => (number === 11 && state === "required" ? { reviewDecision: "REVIEW_REQUIRED" } : {}),
    );
    key("merge-options");
    await done();
    const page = visiblePage(panel, "batch");
    if (["unstable", "has_hooks", "unknown"].includes(state)) {
      expect(page.plan?.methods).toContain("squash");
      expect(page.plan?.warnings?.[0]).toContain("#11");
    } else {
      expect(page.error).toContain("#11");
      expect(page.plan).toBeUndefined();
    }
    expect(calls.some((args) => args.includes("PUT"))).toBeFalse();
  }
});

test("a required review arriving during confirmation blocks the first write even after advisory CI failures", async () => {
  let required = false;
  const { panel, key, done, calls, pick } = selectedPulls(
    (_, __, card) => rest(card),
    false,
    (number) => ({
      reviewDecision: required ? "REVIEW_REQUIRED" : null,
      commits: {
        nodes: [
          {
            commit: {
              oid: `head-${number}`,
              statusCheckRollup: { state: "FAILURE", contexts: { nodes: [], totalCount: 0 } },
            },
          },
        ],
      },
    }),
  );
  key("merge-options");
  await done();
  expect(visiblePage(panel, "batch").plan?.warnings).toContain("#10 · Checks failed");
  pick("Squash and merge…");
  required = true;
  key("last");
  pick("Squash and merge");
  await done();
  expect(calls.some((args) => args.includes("PUT"))).toBeFalse();
  expect(visiblePage(panel, "batch").stopped?.message).toContain("Review required");
  expect(panel.rows(currentPage(panel))[0].subtitle).toContain("Review required");
});

test("queue-only PRs offer only the queue and never claim they have merged", async () => {
  const { panel, key, done, calls, pick } = selectedPulls(
    (args, _, card) => (args.includes("PUT") ? { status: "enqueued" } : { ...rest(card), mergeable_state: "blocked" }),
    true,
  );
  key("merge-options");
  await done();
  expect(visiblePage(panel, "batch").plan?.methods).toEqual(["queue"]);
  pick("Add to merge queue…");
  expect(calls.some((args) => args.includes("PUT"))).toBeFalse();
  key("last");
  pick("Add to merge queue");
  await done();
  expect(calls.filter((args) => args.includes("merge_action=merge_queue"))).toHaveLength(3);
  expect(visiblePage(panel, "batch").result).toBe("Queued 3 PRs");
  expect(panel.rows(currentPage(panel))[0].status).toBe("Pending");
  pick("Pull requests");
  expect(
    panel
      .rows(currentPage(panel))
      .slice(2)
      .map((row) => row.tag),
  ).toEqual(["Queued", "Queued", "Queued"]);
});

test("visual selection never adds an unselected lower layer, including a one-card range", async () => {
  const { panel, cx, done, calls } = actionPanel((args) => {
    const layer = args[3].endsWith("/10") ? baseLayer : liveTip;
    return { ...rest(layer), stack: layer.stack };
  });
  panel.session.pulls = [liveTip, baseLayer];
  const list = visiblePage(panel, "list");
  const rows = panel.rows(list);
  list.at = list.selection.reconcile(
    rows,
    rows.findIndex((row) => row.pr?.number === 11),
  );
  panel.navigate("visual", cx);
  panel.navigate("merge-options", cx);
  await done();
  expect(currentPage(panel).error).toContain("complete stack");
  expect(calls).toHaveLength(0);
  for (const key of ["cancel", "visual", "last", "merge-options"]) {
    panel.navigate(key, cx);
  }
  await done();
  expect(visiblePage(panel, "merge").layers.map((layer) => layer.number)).toEqual([10, 11]);
  expect(calls.some((args) => args.includes("PUT"))).toBeFalse();
});

test("the popup close control and x dismiss the whole merge without a write", async () => {
  for (const action of ["close-popup", "pick"]) {
    const { panel, key, list, pick, done, calls } = selectedPulls((_, __, card) => rest(card));
    key("merge-options");
    await done();
    expect(viewContext(currentPage(panel)).popup).toBeTrue();
    pick("Squash and merge…");
    if (action === "pick") {
      key("up");
      expect(currentPage(panel).control).toBe("close");
    }
    key(action);
    expect(currentPage(panel)).toBe(list);
    key("close-popup");
    expect(currentPage(panel)).toBe(list);
    expect(calls.some((args) => args.includes("PUT"))).toBeFalse();
  }
});

test("a partial merge shows the failed PR and reason separately from skipped PRs", async () => {
  const writes: Array<number> = [];
  const { panel, pick, key, done } = selectedPulls((args, number, card) => {
    if (!args.includes("PUT")) {
      return rest(writes.length ? { ...card, baseRefOid: "merged-10" } : card);
    }
    writes.push(number);
    return number === 10 ? { merged: true, sha: "merged-10" } : { merged: false, message: "Approval required" };
  });
  key("merge-options");
  await done();
  pick("Squash and merge…");
  key("last");
  pick("Squash and merge");
  await done();
  const result = visiblePage(panel, "batch");
  expect(writes).toEqual([10, 11]);
  expect(result.title).toBe("Merged 1 of 3 PRs");
  expect(result.at).toBe(1);
  expect(panel.rows(result)[0].subtitle).toBe("#11 · Approval required");
  pick("Pull requests");
  expect(panel.rows(result)[0].subtitle).toBeUndefined();
  expect(
    panel
      .rows(result)
      .slice(2)
      .map((row) => [row.title, row.status, row.subtitle]),
  ).toEqual([
    ["#10", "Passed", undefined],
    ["#11", "Failed", "Approval required"],
    ["#12", "Skipped", undefined],
  ]);
});

test("the menu intersects all three bases regardless of order and omits disjoint methods", async () => {
  for (const order of ["ABC", "ACB", "BAC", "BCA", "CAB", "CBA"]) {
    for (const disjoint of [false, true]) {
      const { panel, key, done, calls } = selectedPulls((_, __, card) => rest(card), false, undefined, {
        bases: order.split(""),
        allowed: (base) => (base === "B" ? ["REBASE"] : disjoint ? ["SQUASH"] : ["SQUASH", "REBASE"]),
      });
      key("merge-options");
      await done();
      const menu = visiblePage(panel, "batch");
      const methods = panel.rows(menu).filter((row) => row.id?.startsWith("method:"));
      expect(methods.map((row) => row.id)).toEqual(disjoint ? [] : ["method:rebase"]);
      if (disjoint) {
        expect(menu.error).toContain("No common merge method");
      } else {
        expect(methods[0].preferred).toBeTrue();
      }
      expect(calls.some((args) => args.includes("PUT"))).toBeFalse();
    }
  }
});

test("a new restriction on a later base stops the batch before writing that PR", async () => {
  const writes: Array<number> = [];
  const { panel, key, pick, done } = selectedPulls(
    (args, number, card) => {
      if (!args.includes("PUT")) {
        return rest(card);
      }
      writes.push(number);
      return { merged: true, sha: "merged" };
    },
    false,
    undefined,
    {
      bases: ["A", "B", "C"],
      allowed: (base) => (base === "B" && writes.length ? ["REBASE"] : ["SQUASH", "REBASE"]),
    },
  );
  key("merge-options");
  await done();
  pick("Squash and merge…");
  key("last");
  pick("Squash and merge");
  await done();
  expect(writes).toEqual([10]);
  expect(panel.rows(currentPage(panel))[0].subtitle).toContain("settings changed");
});

test("a pending queue request stops polling and dismissing the result never repeats the write", async () => {
  const uuid = "630b9d5e-3f2a-4f7e-8b0c-2d5f9a8c1e42";
  const { panel, key, pick, done, calls, cx, refreshed } = selectedPulls((args, number, card) => {
    if (args.includes("PUT") && number === 10) {
      return { status: "enqueued" };
    }
    return args[3].includes("merge-async") ? { status: "pending", details: { uuid } } : rest(card);
  }, true);
  cx.sleep = async () => {};
  key("merge-options");
  await done();
  pick("Add to merge queue…");
  key("last");
  pick("Add to merge queue");
  await done();
  const page = visiblePage(panel, "batch");
  expect(calls.filter((args) => args[3].endsWith(uuid))).toHaveLength(5);
  pick("Pull requests");
  expect(
    panel
      .rows(page)
      .slice(2)
      .map((row) => [row.title, row.status, row.tag]),
  ).toEqual([
    ["#10", "Pending", "Queued"],
    ["#11", "Pending", undefined],
    ["#12", "Skipped", undefined],
  ]);
  key("close-popup");
  panel.submitBatch(page, cx);
  await done();
  expect(refreshed()).toContain("#11");
  expect(calls.filter((args) => args.includes("PUT"))).toHaveLength(2);
});

test("a queue request already merged by GitHub is neither queued nor failed", async () => {
  const { panel, key, pick, done, calls } = selectedPulls(
    (args, _, card) => (args.includes("PUT") ? { status: "merged" } : rest(card)),
    true,
  );
  key("merge-options");
  await done();
  pick("Add to merge queue…");
  key("last");
  pick("Add to merge queue");
  await done();
  const page = visiblePage(panel, "batch");
  expect(page.title).toBe("Merged #10");
  pick("Pull requests");
  expect(panel.rows(page)[2]).toMatchObject({ status: "Passed", tag: "Merged" });
  expect(panel.rows(page)[3].status).toBe("Skipped");
  expect(calls.filter((args) => args.includes("PUT"))).toHaveLength(1);
});
