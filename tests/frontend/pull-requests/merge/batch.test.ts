import { viewContext } from "../../../../defaults/mods/prs/pages/navigation.ts";
import { actionPanel } from "../fixtures/merge";
import { currentPage, required, visiblePage } from "../fixtures/panel";
import { draft, pull, rest } from "../fixtures/pulls";
import { baseStack } from "../stacks/publication.test";
import { expect, test } from "bun:test";

function selectedPulls(response: (args: Array<string>, number: number, card: ReturnType<typeof pull>) => object) {
  const cards = [10, 11, 12].map((n) => ({
    ...pull(n, `feature-${n}`, "master"),
    headRefOid: `head-${n}`,
    state: "OPEN",
    isDraft: false,
  }));
  const fixture = actionPanel((args) => {
    const number = Number(args[3].split("/")[4]);
    return response(args, number, cards.find((card) => card.number === number)!);
  });
  const { panel, cx } = fixture;
  panel.session.pulls = cards;
  const list = visiblePage(panel, "list");
  const rows = panel.rows(list);
  list.at = list.selection.reconcile(rows, 0, (row) => row.id ?? `text:${row.text}`);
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
  expect(panel.rows(currentPage(panel))[0].title).toBe("Cancel");
  expect(calls.every((args) => !args.includes("PUT"))).toBeTrue();
  pick("Merge 2 PRs");
  panel.submitBatch(visiblePage(panel, "batch"), cx);
  await done();
  expect(progress).toEqual(["Merging #10 · 1 / 2", "Merging #12 · 2 / 2"]);
  expect(visiblePage(panel, "batch").result).toBe("Merged 2 of 2 PRs.");
  expect(panel.rows(currentPage(panel)).filter((row) => row.text?.startsWith("✓"))).toHaveLength(2);
  key("cancel");
  expect(refreshed()).toBe("Merged 2 of 2 PRs.");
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
  expect(visiblePage(panel, "batch").result).toContain("Closed 1 of 3. Stopped at #11");
  expect(panel.session.review.drafts(10)).toEqual([draft]);
  expect(panel.rows(currentPage(panel)).at(-1)?.text).toStartWith("Not attempted · #12");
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
    pick("Merge 3 PRs");
    await done();
    expect(writes).toBe(1);
    expect(visiblePage(panel, "batch").result).toContain("Merged 1 of 3");
  }
});
