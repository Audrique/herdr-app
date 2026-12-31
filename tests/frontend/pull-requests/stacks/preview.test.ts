import { preparePage, rowId } from "../../../../defaults/mods/prs/pages/navigation.ts";
import { Review } from "../../../../defaults/mods/prs/review/drafts.ts";
import { currentPage, place, tasks, view, visiblePage } from "../fixtures/panel";
import { draft, repo, store } from "../fixtures/pulls";
import { foundation, middle, stackMembers, top } from "../fixtures/stacks";
import { expect, test } from "bun:test";

test("preview is local, follows keyboard selection through regrouping and rejects a stale stack click", () => {
  const { panel, actions } = view();
  const cx = { notify() {} };
  const page = place(panel, { kind: "list" });
  panel.session.checkout = new Review(store(), "s", repo);
  panel.session.review.associate([10, 11]);
  panel.session.pulls = stackMembers;

  const before = panel.rows(page);
  expect(before.map(rowId)).toEqual([
    "session",
    expect.stringContaining("stack:"),
    "pr:11",
    "pr:10",
    "repository",
    "pr:12",
    "action:Link a pull request",
  ]);
  page.at = page.selection.reconcile(before, 2);
  panel.session.review.associate([12]);
  page.at = page.selection.reconcile(panel.rows(page), page.at);
  expect(page.at).toBe(3);
  panel.pick(page, rowId(before[1]), cx);
  expect(currentPage(panel)).toBe(page);
  panel.navigate("first", cx);
  panel.navigate("up", cx);
  panel.navigate("pick", cx);
  expect(currentPage(panel).kind).toBe("stack");
  const map = visiblePage(panel, "stack");
  const layers = panel.rows(map);
  expect(layers.flatMap((r) => (r.pr ? [r.pr.number] : []))).toEqual([12, 11, 10]);
  map.at = map.selection.reconcile(layers, 1);
  panel.session.review.update(12, (e) => {
    e.reason = "Hidden";
  });
  panel.navigate("pick", cx);
  expect(currentPage(panel)).toBe(map);
  expect(panel.rows(map)[0].text).toContain("changed");
  panel.navigate("cancel", cx);
  expect(currentPage(panel)).toBe(page);
  expect(actions).toEqual([]);
});

test("a stack preview from Overview starts on the current layer and Back preserves the original tab", () => {
  const { panel } = view();
  panel.session.checkout = new Review(store(), "s", repo);
  panel.session.review.associate([10, 11, 12]);
  panel.session.pulls = stackMembers;
  const cx = { notify() {} };
  const detail = preparePage({
    kind: "detail",
    pr: middle,
    parent: currentPage(panel),
    at: 1,
  });
  panel.page = detail;
  const rows = panel.rows(detail);
  expect(rows[2]).toMatchObject({ title: "Preview stack", tag: "2 of 3" });
  detail.at = detail.selection.reconcile(rows, 2);
  panel.navigate("pick", cx);
  expect(currentPage(panel).kind).toBe("stack");
  expect(panel.rows(currentPage(panel))[currentPage(panel).at]).toMatchObject({ current: true, position: 2 });
  panel.navigate("previous-region", cx);
  panel.navigate("pick", cx);
  expect(currentPage(panel)).toBe(detail);
  expect(detail.at).toBe(2);
});

test("a partial GitHub stack keeps the real layer number and hides unlinked PRs, even at the base", async () => {
  const { panel, actions } = view();
  const { cx, done } = tasks();
  const page = place(panel, { kind: "list" });

  panel.session.checkout = new Review(store(), "s", repo);
  panel.session.review.associate([11]);
  panel.session.pulls = stackMembers.map((pr) => ({
    ...pr,
    stack: { number: 31, position: pr.number - 9, size: 3, base: { ref: "master" } },
  }));
  const rows = panel.rows(page);
  expect(rows[1]).toMatchObject({ title: "Stack actions…", tag: "1 of 3 loaded" });
  expect(rows[2]).toMatchObject({ number: 11, position: 2, above: false, below: false });
  page.at = page.selection.reconcile(rows, 1);
  panel.navigate("pick", cx);
  await done();
  expect(visiblePage(panel, "merge").error).toContain("1 of 3");
  panel.navigate("close-popup", cx);
  expect(currentPage(panel)).toBe(page);
  expect(actions).toEqual([]);
});

test("unlinking from a nested preview retires the old map and preserves the local draft", () => {
  const { panel } = view();
  const list = place(panel, { kind: "list" });

  panel.session.checkout = new Review(store(), "s", repo);
  panel.session.review.associate([10, 11, 12]);
  panel.session.review.save(11, draft);
  panel.session.pulls = stackMembers;
  const original = preparePage({ kind: "detail", pr: middle, parent: list });
  const page = place(panel, {
    kind: "detail",
    pr: middle,
    parent: preparePage({ kind: "stack", member: middle.number, key: "stack", parent: original }),
  });

  const rows = panel.rows(page);
  const index = rows.findIndex((r) => r.title === "Unlink from session");
  page.selection.reconcile(rows, index);
  panel.pick(page, index, { notify() {} });
  expect(currentPage(panel)).toBe(list);
  const ids = panel.rows(list).map((r) => r.id);
  expect(ids.slice(0, 5)).toEqual(["session", "pr:10", "pr:12", "repository", "pr:11"]);
  expect(panel.session.review.drafts(11)).toEqual([draft]);
});

test("the header badge follows GitHub membership independently of session suggestions and links", () => {
  for (const tracked of [false, true]) {
    const { panel, actions } = view();
    const cx = { notify() {} };
    panel.session.checkout = new Review(store(), "s", repo);
    const stack = { number: 7, size: 2, base: { ref: foundation.baseRefName } };
    const pr = { ...middle, stack: { ...stack, position: 2 } };
    panel.session.pulls = [{ ...foundation, stack: { ...stack, position: 1 } }, pr, top];
    panel.session.review.associate(tracked ? [10, 11, 12] : [12]);
    const page = place(panel, { kind: "detail", pr });
    const rows = panel.rows(page);
    expect(rows.some((r) => r.title === "Preview stack")).toBe(tracked);
    if (!tracked) {
      expect(rows.some((r) => r.id === "merge-options")).toBeFalse();
    }
    page.at = page.selection.reconcile(rows, 0);
    panel.navigate("next-region", cx);
    panel.navigate("up", cx);
    expect(page.control).toBe("summary");
    panel.navigate("pick", cx);
    const map = visiblePage(panel, "stack");
    const layers = panel.rows(map);
    expect(layers.filter((r) => r.pr).map((r) => r.pr?.number)).toEqual([11, 10]);
    expect(layers[0]).toMatchObject({ current: true, position: 2, compact: true });
    expect(layers.some((r) => r.id === "merge-options" || r.id === "extend-stack")).toBeFalse();
    expect(actions).toEqual([]);
  }
});
