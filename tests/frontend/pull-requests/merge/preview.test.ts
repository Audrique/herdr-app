import { mergePreview } from "../../../../defaults/mods/prs/pages/merge/preview.ts";
import { actionPanel } from "../fixtures/merge";
import { currentPage, place, visiblePage } from "../fixtures/panel";
import { rest } from "../fixtures/pulls";
import { baseLayer, foundation, liveTip } from "../fixtures/stacks";
import { expect, test } from "bun:test";

test("preview distinguishes individual PRs, a prefix and the entire stack, including a merged ancestor", () => {
  const single = mergePreview([foundation]);
  expect(single).toMatchObject({ kind: "single", scope: "PR #10", pulls: "1 PR" });
  expect(single.effect.squash).toBe("1 squashed commit on master");
  const prefix = mergePreview([baseLayer]);
  expect(prefix).toMatchObject({ kind: "prefix", scope: "Through #10 · 1 PR" });
  const stack = mergePreview([baseLayer, liveTip]);
  expect(stack).toMatchObject({ kind: "stack", scope: "Full stack · 2 PRs" });
  expect(stack.effect).toMatchObject({
    squash: "2 squashed commits on master",
    merge: "2 merge commits on master · keep history",
    rebase: "Replay original commits on master",
  });
  expect(stack.effect.queue).toContain("separate groups");
  const remaining = mergePreview([{ ...baseLayer, state: "MERGED" }, liveTip]);
  expect(remaining.scope).toBe("Full stack · 1 PR");
  expect(remaining.effect.squash).toBe("1 squashed commit on master");
  expect(remaining.destination).not.toBe(liveTip.baseRefName);
});

test("a large stack counts the unmerged prefix against its destination, never the number of local cards", () => {
  const layers = Array.from({ length: 100 }, (_, index) => ({
    ...liveTip,
    number: index + 10,
    state: index < 3 ? "MERGED" : "OPEN",
    stack: { ...liveTip.stack, position: index + 1, size: 100, base: { ref: "release/next" } },
  }));
  const partial = mergePreview(layers.slice(0, 27));
  expect(partial.scope).toBe("Through #36 · 24 PRs");
  expect(partial.effect.squash).toBe("24 squashed commits on release/next");
  const all = mergePreview(layers);
  expect(all.scope).toBe("Full stack · 97 PRs");
  expect(all.effect.merge).toBe("97 merge commits on release/next · keep history");
  expect(all.effect.squash).toBe("97 squashed commits on release/next");
});

test("click and m show the same effect before and after choosing squash, without publishing", async () => {
  for (const pointer of [true, false]) {
    const { panel, cx, done, calls, pick } = actionPanel((args) => {
      const pr = args[3].endsWith("/10") ? baseLayer : liveTip;
      return { ...rest(pr), stack: pr.stack };
    });
    panel.session.pulls = [liveTip, baseLayer];
    const list = visiblePage(panel, "list");
    const rows = panel.rows(list);
    list.at = list.selection.reconcile(
      rows,
      rows.findIndex((r) => !!r.banner),
    );
    if (pointer) {
      panel.pick(list, list.at, cx);
    } else {
      panel.navigate("merge-options", cx);
    }
    await done();
    const methods = panel.rows(visiblePage(panel, "merge"));
    expect(methods[0].heading).toBe("Full stack · 2 PRs → master");
    expect(methods.find((r) => r.id === "method:squash")?.subtitle).toBe("2 squashed commits on master");
    pick("Squash and merge…");
    const confirm = visiblePage(panel, "confirm-action");
    expect(panel.rows(confirm).at(-1)?.subtitle).toBe("2 PRs → 2 squashed commits on master");
    expect(confirm.control).toBeUndefined();
    expect(panel.rows(confirm)[confirm.at].primary).toBeTrue();
    expect(calls.some((args) => args.includes("PUT"))).toBeFalse();
    place(panel, { kind: "detail", pr: baseLayer });
    pick("Merge pull request…");
    await done();
    expect(panel.rows(currentPage(panel))[1].heading).toBe("Through #10 · 1 PR → master");
    pick("Squash and merge…");
    expect(panel.rows(currentPage(panel))[1].text).toBe("Through #10 · 1 PR · 1 squashed commit on master");
  }
});
