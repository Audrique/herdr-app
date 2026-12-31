import { viewContext } from "../../../../defaults/mods/prs/pages/navigation.ts";
import { actionPanel } from "../fixtures/merge";
import { currentPage, place, visiblePage } from "../fixtures/panel";
import { draft, repo, rest } from "../fixtures/pulls";
import { foundation, middle } from "../fixtures/stacks";
import { expect, test } from "bun:test";

test("the merge shortcut opens only visible options and never submits a confirmation", async () => {
  const { panel, cx, done, policyCalls, calls } = actionPanel(() => ({}));
  place(panel, { kind: "detail", pr: middle });
  const detail = visiblePage(panel, "detail");
  const draw = () => {
    const rows = panel.rows(detail);
    detail.selection.reconcile(rows, 1);
    return viewContext(detail, rows);
  };
  panel.navigate("merge-options", cx);
  expect(currentPage(panel)).toBe(detail);
  expect(draw()).toEqual({ page: "detail", lines: 0, action: "merge" });
  detail.pr = { ...middle, isDraft: true };
  panel.navigate("merge-options", cx);
  expect(currentPage(panel)).toBe(detail);
  expect(draw()).toEqual({ page: "detail", lines: 0 });
  expect(policyCalls).toHaveLength(0);
  detail.pr = middle;
  draw();
  detail.at = detail.selection.indexOf("body");
  panel.navigate("merge-options", cx);
  await done();
  expect(currentPage(panel).kind).toBe("merge");
  expect(panel.rows(currentPage(panel))[currentPage(panel).at].title).toBe("Cancel");
  panel.navigate("merge-options", cx);
  expect(policyCalls).toHaveLength(1);
  expect(calls).toHaveLength(0);
  panel.navigate("cancel", cx);
  expect(currentPage(panel)).toBe(detail);
  expect(detail.selection.idAt(detail.at)).toBe("body");
});

test("Overview requires method and confirmation, pins the head and preserves drafts on merge", async () => {
  const { panel, calls, pick, done, refreshed, cx } = actionPanel((args) =>
    args.includes("PUT") ? { merged: true } : rest(middle),
  );
  panel.session.review.save(11, draft);
  const page = place(panel, { kind: "detail" });

  for (const change of [{ isDraft: true }, { state: "MERGED" }, { state: "CLOSED" }]) {
    page.pr = { ...middle, ...change };
    expect(panel.rows(page).some((row) => row.title === "Merge pull request…")).toBeFalse();
  }
  page.pr = middle;
  pick("Merge pull request…");
  await done();
  pick("Squash and merge…");
  expect(currentPage(panel).at).toBe(0);
  expect(panel.rows(currentPage(panel))[0].title).toBe("Cancel");
  expect(panel.rows(currentPage(panel))[2].text).toContain("topic (b) → parent");
  const opened: Array<string> = [];
  cx.open_url = (url: string) => opened.push(url);
  pick("Commit options on GitHub ↗");
  expect(opened).toEqual([`https://github.com/${repo}/pull/11`]);
  expect(calls).toHaveLength(0);
  pick("Cancel");
  pick("Squash and merge…");
  expect(calls).toHaveLength(0);
  pick("Confirm squash and merge");
  panel.publish(visiblePage(panel, "confirm-action"), cx);
  await done();
  expect(calls.map((args) => args.slice(3))).toEqual([
    [`repos/${repo}/pulls/11`, "-H", "X-GitHub-Api-Version: 2026-03-10"],
    [
      `repos/${repo}/pulls/11/merge`,
      "-H",
      "X-GitHub-Api-Version: 2026-03-10",
      "--include",
      "--method",
      "PUT",
      "-f",
      "sha=b",
      "-f",
      "merge_method=squash",
    ],
  ]);
  expect(refreshed()).toBe("✓ Merged #11");
  expect(panel.session.review.drafts(11)).toEqual([draft]);
});

test("a refused merge stays on the error page and cannot be retried by a late activation", async () => {
  const { panel, calls, pick, done, refreshed, cx } = actionPanel((args) =>
    args.includes("PUT") ? { merged: false, message: "Required review missing" } : rest(foundation),
  );
  place(panel, { kind: "detail", pr: foundation });
  pick("Merge pull request…");
  await done();
  pick("Create a merge commit…");
  pick("Confirm merge");
  await done();
  expect(currentPage(panel).error).toContain("Required review missing");
  panel.publish(visiblePage(panel, "confirm-action"), cx);
  expect(calls).toHaveLength(2);
  expect(refreshed()).toBeUndefined();
});
