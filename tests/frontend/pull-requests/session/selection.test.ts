import { cardSizes, cardStep } from "../../../../defaults/mods/prs/pages/measurements.ts";
import type { NewPage } from "../../../../defaults/mods/prs/pages/navigation.ts";
import { preparePage, rowId, viewContext } from "../../../../defaults/mods/prs/pages/navigation.ts";
import { Review } from "../../../../defaults/mods/prs/review/drafts.ts";
import { patchView } from "../../../../defaults/mods/prs/review/patch.ts";
import { currentPage, place, required, tasks, view, visiblePage } from "../fixtures/panel";
import { draft, file, parent, pr, pull, repo, store } from "../fixtures/pulls";
import { stackMembers } from "../fixtures/stacks";
import { expect, test } from "bun:test";

test("a report moving another PR ahead of the selected one cannot redirect Enter or a click", () => {
  const { panel } = view();
  panel.session.checkout = new Review(store(), "s", repo);
  // Once unlinked, a closed PR disappears instead of moving to Other open PRs.
  panel.session.pulls = [{ ...pr, state: "CLOSED" }, parent];
  panel.session.review.associate([pr.number]);
  const page = place(panel, { kind: "list" });

  const rows = panel.rows(page);
  page.at = page.selection.reconcile(rows, 1);
  const opened: Array<number> = [];
  panel.open = (n: number) => opened.push(n);
  panel.session.review.associate([parent.number]);
  panel.navigate("pick", { notify() {} });
  page.at = page.selection.reconcile(panel.rows(page), page.at);
  expect(page.at).toBe(2);
  panel.pick(page, rowId(rows[1]), { notify() {} });
  panel.session.review.update(pr.number, (item) => {
    item.reason = "Hidden";
  });
  panel.navigate("pick", { notify() {} });
  // A delayed click must stay cancelled even if the PR reappears before the next paint.
  page.at = page.selection.reconcile(panel.rows(page), page.at);
  panel.session.review.update(pr.number, (item) => {
    item.reason = "Reported";
  });
  expect(panel.rows(page).some((row) => row.id === rows[1].id)).toBeTrue();
  panel.pick(page, rowId(rows[1]), { notify() {} });
  expect(opened).toEqual([11, 11]);
});

test("navigation immediately after a fold uses the new rows before the next paint", () => {
  const { panel } = view();
  panel.session.checkout = new Review(store(), "s", repo);
  panel.session.pulls = [{ ...pr, state: "OPEN" }];
  const page = place(panel, { kind: "list" });

  const paint = () => {
    const rows = panel.rows(page);
    page.at = page.selection.reconcile(rows, page.at);
    return rows[page.at];
  };
  const keys = (...sequence: Array<string>) => {
    for (const key of sequence) {
      panel.navigate(key, { notify() {} });
    }
  };
  expect(paint().id).toBe("repository");
  keys("pick", "down");
  expect(paint()?.title).toBe("Link a pull request");
  keys("up", "pick", "first");
  expect(paint()?.id).toBe(`pr:${pr.number}`);
});

test("Back is reachable from every PR child, including a loading page and a virtual diff", () => {
  const { panel } = view();
  const list = preparePage({ kind: "list" });
  const detail = preparePage({ kind: "detail", pr, parent: list });
  const files = preparePage({ kind: "files", pr, parent: detail, n: 1, files: [file] });
  const edit = preparePage({ kind: "edit", pr, parent: detail, draft });
  const cx = { notify() {} };
  const children: Array<NewPage> = [
    { kind: "link", parent: list },
    detail,
    files,
    { kind: "diff", parent: files, pr, file, ...patchView(pr, file, []), pan: 0 },
    { kind: "conversation", parent: detail, pr },
    edit,
    { kind: "confirm", pr, draft, parent: edit },
    { kind: "agents", pr, parent: detail, drafts: [draft], agents: [] },
    { kind: "stack", key: "example", member: pr.number, parent: list },
  ];
  Object.assign(panel, { lines: { offset: () => ({ y: 0 }), viewport_size: () => ({ height: 300 }) } });
  for (const child of children) {
    const page = place(panel, child);
    panel.navigate("previous-region", cx);
    expect(page.control).toBe("back");
    panel.navigate("pick", cx);
    expect(currentPage(panel)).toBe(required(page.parent));
  }
  place(panel, { kind: "detail", parent: list, loading: true, at: 1 });
  panel.navigate("previous-region", cx);
  currentPage(panel).loading = false;
  panel.navigate("pick", cx);
  expect(currentPage(panel)).toBe(list);
});

test("Overview publishes the action Enter will take when a request fails", async () => {
  const { panel } = view({ exec: async () => ({ code: 1, stderr: "offline", stdout: "" }) });
  panel.session.checkout = new Review(store(), "s", repo);
  const list = place(panel, { kind: "list" });
  const { cx, done } = tasks();
  panel.open(pr.number, cx);
  const page = visiblePage(panel, "detail");
  const paint = () => {
    const rows = panel.rows(page);
    if (rows.length) {
      page.at = page.selection.reconcile(rows, page.at);
    }
    return viewContext(page, rows);
  };
  const pending = paint();
  await done();
  const failed = paint();
  panel.navigate("pick", cx);
  expect(currentPage(panel)).toBe(list);
  expect(failed).toEqual({ page: "detail", action: "return", lines: 0 });
  expect(pending.action).toBe("loading");
});

test("a queued activation cannot run a replacement agent command under the same name", () => {
  const { panel, actions } = view();
  const page = place(panel, { kind: "agents", pr, drafts: [draft], agents: [{ name: "A", key: "a", run: ["agent"] }] });

  const rows = panel.rows(page);
  page.at = page.selection.reconcile(rows, 2);
  page.agents[0].run = ["other"];
  panel.navigate("pick", { notify() {} });
  panel.pick(page, rowId(rows[2]), { notify() {} });
  expect(actions).toEqual([]);
});

test("paging across a stack and the repository heading lands on the first standalone PR", () => {
  const { panel } = view();
  panel.session.checkout = new Review(store(), "s", repo);
  panel.session.review.associate([10, 11, 12]);
  panel.session.pulls = [...stackMembers, ...Array.from({ length: 10 }, (_, i) => pull(20 + i, `topic-${i}`, "main"))];
  const page = place(panel, { kind: "list" });
  const rows = panel.rows(page);
  const sizes = required(cardSizes(rows));
  expect(rows[0]).toMatchObject({ id: "session", tag: "3" });
  expect(rows[5]).toMatchObject({ id: "repository", tag: "10" });
  expect(sizes.slice(0, 7)).toEqual([32, 36, 40, 40, 40, 32, 40]);
  const next = cardStep(sizes, 0, 220, 1);
  expect(rowId(rows[next])).toBe("pr:20");
  expect(next + cardStep(sizes, next, 220, -1)).toBe(0);
});

test("page movement counts the actual card heights, including beyond the last visible card", () => {
  const sizes = [38, 68, 122, 122, 158, 158, 38];
  expect(cardStep(sizes, 0, 228, 1)).toBe(3);
  expect(cardStep(sizes, 3, 228, -1)).toBe(-3);
  expect(cardStep(sizes, sizes.length, 250, -1)).toBe(-3);
  expect(cardStep(sizes, 2, 80, 1)).toBe(1);
});

test("long Files changed lists page by measured file height and preserve file identity below the pinned tabs", () => {
  const { panel } = view();
  const { cx } = tasks();
  const files = Array.from({ length: 100 }, (_, i) => ({ ...file, filename: `batch-${i}.ts`, status: "modified" }));
  place(panel, {
    kind: "files",
    files,
    parent: currentPage(panel),
    n: 1,
    pr: { ...pr, changedFiles: 103 },
    at: 2,
  });
  const page = visiblePage(panel, "files");
  const rows = panel.rows(page);
  page.selection.reconcile(rows, page.at);
  page.measuredFrom = 2;
  const height = 47;
  Object.assign(panel, {
    scroll: {
      viewport_size: () => ({ height: 5 * height }),
      list_position: (index = 0) => ({ index, height, offset: 0 }),
    },
  });
  panel.navigate("page-down", cx);
  expect(rows[page.at].file).toBe(files[5]);
  panel.navigate("page-up", cx);
  expect(page.at).toBe(2);
  panel.navigate("left", cx);
  expect(rows[page.at].file).toBe(files[0]);
  panel.navigate("next-region", cx);
  expect(page.control).toBe("files");
  expect(viewContext(page, rows).row).toBe("tabs");
  panel.navigate("previous-region", cx);
  panel.navigate("page-down", cx);
  expect(rows[page.at].file).toBe(files[5]);
  expect(viewContext(page, rows)).toEqual({ page: "files", lines: 0, row: "file" });
  expect(viewContext({ ...page, control: "back" }, rows).row).toBe("back");
  panel.navigate("last", cx);
  expect(viewContext(page, rows).row).toBe("file");
  panel.navigate("down", cx);
  expect(viewContext(page, rows).row).not.toBe("file");
  panel.navigate("up", cx);
  expect(rows[page.at].file).toBe(files.at(-1));
  const last = files.at(-1);
  files.reverse();
  panel.pick(page, rowId(rows[page.at]), cx);
  expect(visiblePage(panel, "diff").file).toBe(required(last));
});

test("tab motions never launch helpers and Back keeps priority over a pending activation", () => {
  const { panel } = view();
  const list = currentPage(panel);
  const page = preparePage({ kind: "detail", pr, parent: list, at: 1 });
  panel.page = page;
  panel.session.pulls = [pr];
  panel.session.checkout = new Review(store(), "s", repo);
  const cx = { notify() {} };
  const calls: Array<number> = [];
  panel.changes.showBatch = (_pr: object, n: number) => calls.push(n);
  page.at = page.selection.reconcile(panel.rows(page), 1);
  for (const key of ["last", "page-up", "page-down", "left", "right", "first"]) {
    panel.navigate(key, cx);
  }
  expect(calls).toEqual([]);
  panel.navigate("previous-region", cx);
  panel.navigate("pick", cx);
  expect(currentPage(panel)).toBe(list);
  panel.page = page;
  for (const key of ["previous-region", "right", "pick"]) {
    panel.navigate(key, cx);
  }
  expect(calls).toEqual([1]);
});

test("virtual diff page motions use the viewport, clamp, and leave the header reachable", () => {
  const { panel } = view();
  const cx = { notify() {} };
  const files = preparePage({ kind: "files", pr, files: [file], parent: currentPage(panel), n: 1 });
  const page = place(panel, {
    kind: "diff",
    pr,
    file,
    ...patchView(pr, file, []),
    pan: 0,
    at: 5,
    parent: files,
    rows: Array.from({ length: 10 }, () => ({ text: "line" })),
  });
  Object.assign(panel, { lines: { viewport_size: () => ({ height: 72 }), offset: () => ({ y: 0 }) } });

  for (const [key, index] of [
    ["page-down", 8],
    ["page-down", 9],
    ["down", 9],
    ["page-up", 6],
    ["page-up", 3],
    ["page-up", 0],
  ] as const) {
    panel.navigate(key, cx);
    expect(page.at).toBe(index);
    expect(page.control).toBeUndefined();
  }
  panel.navigate("page-up", cx);
  expect(page.control).toBeUndefined();
  panel.navigate("last", cx);
  expect(page.at).toBe(9);
  expect(page.control).toBeUndefined();
  panel.navigate("first", cx);
  expect(page.at).toBe(0);
  panel.navigate("previous-region", cx);
  expect(page.control).toBe("back");
  panel.navigate("pick", cx);
  expect(currentPage(panel)).toBe(page.parent);
});

test("Overview keeps G on content and refreshes independently with local drafts", () => {
  const { panel } = view();
  const cx = { notify() {} };
  const page = preparePage({ kind: "detail", pr, parent: currentPage(panel), at: 1 });
  panel.page = page;
  panel.session.checkout = new Review(store(), "s", repo);
  panel.session.review.associate([pr.number]);
  panel.session.review.save(pr.number, draft);
  const seen: Array<number> = [];
  panel.open = (number: number) => seen.push(number);
  page.at = page.selection.reconcile(panel.rows(page), page.at);
  panel.navigate("last", cx);
  expect(currentPage(panel).control).toBeUndefined();
  expect(seen).toEqual([]);
  panel.navigate("refresh", cx);
  expect(seen).toEqual([pr.number]);
  expect(panel.session.review.rows([])[0].reason).toBe("Reported");
});

test("direct neighbor PRs preserve the referring Overview while a refresh replaces it", () => {
  const { panel } = view();
  const { cx } = tasks();
  const list = currentPage(panel);
  panel.loadReview = (page) => panel.show(page, cx);
  const detail = preparePage({ kind: "detail", pr, parent: list, at: 4 });
  panel.page = detail;
  panel.open(10, cx);
  expect(currentPage(panel).parent).toBe(detail);
  panel.navigate("back", cx);
  expect(currentPage(panel)).toBe(detail);
  panel.open(11, cx);
  expect(currentPage(panel).parent).toBe(list);
});
