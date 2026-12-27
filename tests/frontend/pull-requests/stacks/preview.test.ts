import { preparePage, rowId } from "../../../../defaults/mods/prs/pages/navigation.ts";
import { Review } from "../../../../defaults/mods/prs/review/drafts.ts";
import { ListSelection } from "../../../../defaults/shared/input/selection.ts";
import { currentPage, place, view, visiblePage } from "../fixtures/panel";
import { draft, repo, store } from "../fixtures/pulls";
import { middle, stackMembers } from "../fixtures/stacks";
import { expect, test } from "bun:test";

test("preview is local, follows keyboard selection through regrouping and rejects a stale stack click", () => {
  const { panel, actions } = view();
  const cx = { notify() {} };
  const page = place(panel, { kind: "list" });
  panel.session.checkout = new Review(store(), "s", repo);
  panel.session.review.associate([10, 11]);
  panel.session.pulls = stackMembers;

  const id = rowId;
  const before = panel.rows(page);
  expect(before.map(id)).toEqual([
    "session",
    expect.stringContaining("stack:"),
    "pr:11",
    "pr:10",
    "repository",
    "pr:12",
    "action:Link a pull request",
    "refresh",
  ]);
  page.at = page.selection.reconcile(before, 2, id);
  panel.session.review.associate([12]);
  page.at = page.selection.reconcile(panel.rows(page), page.at, id);
  expect(page.at).toBe(3);
  panel.pick(page, 1, cx, before[1].id);
  expect(currentPage(panel)).toBe(page);
  panel.navigate("first", cx);
  panel.navigate("down", cx);
  panel.navigate("pick", cx);
  expect(currentPage(panel).kind).toBe("stack");
  const map = visiblePage(panel, "stack");
  const layers = panel.rows(map);
  expect(layers.flatMap((r) => (r.pr ? [r.pr.number] : []))).toEqual([12, 11, 10]);
  map.at = map.selection.reconcile(layers, 1, id);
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
    selection: new ListSelection(),
    at: 1,
    tab: 0,
  });
  panel.page = detail;
  const rows = panel.rows(detail);
  expect(rows[2]).toMatchObject({ title: "Preview stack", tag: "2 of 3" });
  detail.selection.reconcile(rows, 1, rowId);
  panel.navigate("down", cx);
  panel.navigate("pick", cx);
  expect(currentPage(panel).kind).toBe("stack");
  expect(panel.rows(currentPage(panel))[currentPage(panel).at]).toMatchObject({ current: true, position: 2 });
  panel.navigate("first", cx);
  panel.navigate("pick", cx);
  expect(currentPage(panel)).toBe(detail);
  expect(detail.tab).toBe(0);
});

test("a partial GitHub stack keeps the real layer number and hides unlinked PRs, even at the base", () => {
  const { panel, actions } = view();
  const cx = { notify() {} };
  const page = place(panel, { kind: "list" });

  panel.session.checkout = new Review(store(), "s", repo);
  panel.session.review.associate([11]);
  panel.session.pulls = stackMembers.map((pr) => ({
    ...pr,
    stack: { number: 31, position: pr.number - 9, size: 3, base: { ref: "master" } },
  }));
  const rows = panel.rows(page);
  expect(rows[1]).toMatchObject({ title: "View stack", tag: "1 of 3 loaded" });
  expect(rows[2]).toMatchObject({ number: 11, position: 2, above: false, below: false });
  page.at = page.selection.reconcile(rows, 1, rowId);
  panel.navigate("pick", cx);
  expect(currentPage(panel).title).toBe("Stack #31");
  const map = panel.rows(currentPage(panel));
  expect(map[0]).toMatchObject({ heading: "GitHub stack", tag: "1 of 3 loaded" });
  expect(map[1]).toMatchObject({ position: 2, above: false, below: false, pr: { number: 11 } });
  expect(map[2]).toMatchObject({ trunk: "master", above: false });
  expect(map[3].text).toContain("this session");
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
  page.selection.reconcile(rows, index, rowId);
  panel.pick(page, index, { notify() {} });
  expect(currentPage(panel)).toBe(list);
  const ids = panel.rows(list).map((r) => r.id);
  expect(ids.slice(0, 5)).toEqual(["session", "pr:10", "pr:12", "repository", "pr:11"]);
  expect(panel.session.review.drafts(11)).toEqual([draft]);
});
