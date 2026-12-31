import { expect, test } from "bun:test";
import { rejects } from "node:assert/strict";
import { resolveScope } from "../../../../defaults/mods/prs/github/scope.ts";
import { Review } from "../../../../defaults/mods/prs/review/drafts.ts";
import { actionPanel } from "../fixtures/merge";
import { currentPage, fakeClient, visiblePage } from "../fixtures/panel";
import { repo, rest, store } from "../fixtures/pulls";
import { baseLayer, liveTip, top } from "../fixtures/stacks";

const bottom = { ...baseLayer, stack: { ...baseLayer.stack, size: 3 } };
const middle = { ...liveTip, stack: { ...liveTip.stack, size: 3 } };
const tip = { ...top, stack: { ...liveTip.stack, size: 3, position: 3 } };

test("m on a middle PR reviews just the lower prefix and confirms once through its pinned head", async () => {
  for (const owner of ["linked", "other", "mixed", "removed"]) {
    const { panel, calls, pick, cx, done } = actionPanel((args) => {
      if (args.includes("PUT")) {
        return { status: "merged", details: {} };
      }
      const layer = args[3].endsWith("/10") ? bottom : middle;
      return { ...rest(layer), stack: layer.stack };
    });
    if (owner !== "linked") {
      panel.session.checkout = new Review(store(), "s", repo);
      if (owner !== "other") {
        panel.session.review.associate([11]);
      }
    }
    panel.session.pulls = [middle, tip, bottom];
    const page = visiblePage(panel, "list");
    const rows = panel.rows(page);
    page.at = page.selection.reconcile(
      rows,
      rows.findIndex((row) => row.pr?.number === 11),
    );
    panel.navigate("merge-options", cx);
    await done();
    const menu = visiblePage(panel, "merge");
    expect(menu.layers.map((layer) => layer.number)).toEqual([10, 11]);
    expect(panel.rows(menu)[0].heading).toBe("Through #11 · 2 PRs → master");
    expect(calls.map((args) => args[3])).toEqual([`repos/${repo}/pulls/10`, `repos/${repo}/pulls/11`]);
    pick("Squash and merge…");
    expect(currentPage(panel).title).toBe("Merge through #11?");
    if (owner === "removed") {
      panel.session.review.update(11, (entry) => {
        entry.reason = "Hidden";
      });
    }
    panel.navigate("pick", cx);
    await done();
    const writes = calls.filter((args) => args.includes("PUT"));
    if (owner === "removed") {
      expect(currentPage(panel).error).toContain("Session links changed");
      expect(writes).toHaveLength(0);
    } else {
      expect(writes).toHaveLength(1);
      expect(writes[0][3]).toBe(`repos/${repo}/pulls/11/merge-async`);
      expect(writes[0]).toContain("sha=b");
    }
    expect(calls.some((args) => args[3].includes("/12"))).toBeFalse();
  }
});

test("incomplete open lists resolve verified membership without expanding explicit selections", async () => {
  for (const state of ["OPEN", "MERGED"]) {
    const layer = { ...baseLayer, state };
    const api = fakeClient({
      pullApi: async (path) => {
        expect(path).toBe("stacks/42");
        return { number: 42, pull_requests: [{ number: 10 }, { number: 11 }] };
      },
      pull: async (number) => {
        expect(number).toBe(10);
        return layer;
      },
    });
    expect(await resolveScope(api, [liveTip], [liveTip], "card")).toEqual([layer, liveTip]);
    for (const source of ["repository", "visual"] as const) {
      const resolved = resolveScope(api, [liveTip], [liveTip], source);
      if (state === "MERGED") {
        expect(await resolved).toEqual([layer, liveTip]);
      } else {
        await rejects(resolved, /complete stack/);
      }
    }
  }
});

test("ambiguous or changed GitHub membership cannot fill a gap", async () => {
  for (const numbers of [[10, 10], [11, 10], [10], [0, 11], [10, 12], [10, 11, 12]]) {
    const api = fakeClient({
      pullApi: async () => ({ number: 42, pull_requests: numbers.map((number) => ({ number })) }),
      pull: async () => baseLayer,
    });
    await rejects(resolveScope(api, [liveTip], [liveTip], "card"), /complete stack/);
  }
});
