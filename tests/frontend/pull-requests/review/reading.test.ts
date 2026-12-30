import { scrollPost } from "../../../../defaults/mods/prs/pages/cursor.ts";
import { rowId } from "../../../../defaults/mods/prs/pages/navigation.ts";
import { description, reader } from "../fixtures/conversation.ts";
import { currentPage, visiblePage } from "../fixtures/panel.ts";
import { draft, file, parent, pr } from "../fixtures/pulls.ts";
import { expect, test } from "bun:test";

test("the opening post is a single document before discussion, checks, merge and local work", async () => {
  const { panel, rows, page } = await reader();
  const ids = rows.map(rowId);
  expect(ids.slice(0, 10)).toEqual([
    "summary",
    "tabs",
    "body",
    "older",
    "post:c1",
    "post:review",
    "post:c2",
    "thread:21",
    "inline:21",
    "inline:22",
  ]);
  expect(page.pr?.comments).toBe(4);
  expect(rows[2].post).toMatchObject({ author: { login: "riley" }, body: description });
  expect(description.split("```")[1].length).toBeGreaterThan(300);
  expect(description).toContain("```js\n// A literal #");
  expect(description).toContain('";\n\nconst cases');
  expect(rows[5].post).toMatchObject({ review: "APPROVED", author: { login: "alex" } });
  expect(rows[6].post?.body).toContain("// # test");
  expect(rows[7].thread).toBe(`${file.filename}:${draft.anchor.line}`);
  expect(rows[9].reply).toBeTrue();
  expect(ids.indexOf("merge-options")).toBeGreaterThan(9);
  const local = ids.indexOf(`draft:${draft.id}`);
  expect(local).toBeGreaterThan(ids.indexOf("merge-options"));
  expect(rows[local].markdown).toBe(draft.body);
  expect(rows[local].action).toBeFunction();
  expect(panel.session.pulls.map(({ number }) => number)).toEqual([pr.number, parent.number]);
});

test("missing and whitespace-only descriptions keep an empty opening post", async () => {
  for (const body of [null, "", "  \n "]) {
    const { rows } = await reader({ body });
    expect(rows[2].post).toMatchObject({ body: "", author: { login: "riley" } });
  }
});

test("Files changed, Back and prepending older activity preserve the selected comment and screen offset", async () => {
  for (const pointer of [true, false]) {
    const { panel, page, scroll, cx, dispatch, done, calls } = await reader();
    const id = "post:c2";
    if (pointer) {
      panel.pick(page, id, cx);
    } else {
      panel.navigate("down", cx);
      panel.navigate("page-down", cx);
      panel.navigate("page-down", cx);
      for (let i = 0; i < 4; i++) {
        panel.navigate("down", cx);
      }
    }
    expect(page.selection.idAt(page.at)).toBe(id);
    const at = page.at;
    scroll.position = { index: at - 2, offset: 12.25, height: 80 };
    if (pointer) {
      panel.switchTab(page, 1, cx);
    } else {
      panel.navigate("next-region", cx);
      panel.navigate("right", cx);
      panel.navigate("pick", cx);
    }
    await done();
    const files = visiblePage(panel, "files");
    const rows = panel.rows(files);
    expect(rows[2].subtitle).toContain("2 comments");
    expect(rows[2].subtitle).toContain("1 draft");
    expect(rows[3].subtitle).toBeFalsy();
    files.measuredFrom = 2;
    files.at = files.selection.reconcile(rows, 3);
    scroll.position = { index: 0, offset: 12, height: 82 };
    if (pointer) {
      panel.switchTab(files, 0, cx);
    } else {
      panel.navigate("cancel", cx);
    }
    expect(currentPage(panel)).toBe(page);
    expect(page.at).toBe(at);
    expect(page.resume).toEqual({ key: id, offset: 12.25 });
    page.resume = undefined;
    scroll.position = { index: at - 2, offset: -136.5, height: 82 };
    dispatch((event) => panel.pick(page, "older", event));
    panel.pick(page, "older", cx);
    await done();
    expect(calls.filter((args) => args.includes("before=cursor"))).toHaveLength(1);
    expect(visiblePage(panel, "detail").resume).toEqual({ key: id, offset: -136.5 });
    // A real page adds more rows than the loader it replaces. The
    // overlapping c1 is never duplicated, and the loader disappears.
    const filled = panel.rows(page);
    page.at = page.selection.reconcile(filled, page.at);
    expect(filled.map(rowId).slice(3, 8)).toEqual(["post:prior", "post:c0", "post:c1", "post:review", id]);
    expect(page.at).toBe(at + 1);
    expect(page.selection.idAt(page.at)).toBe(id);
    expect(page.timeline?.before).toBeUndefined();
    panel.navigate("browse-files", cx);
    await done();
    expect(visiblePage(panel, "files")).toMatchObject({ at: 3, resume: { key: `file:${file.filename}`, offset: 12 } });
    expect(calls.some((args) => args.includes("POST") || args.includes("PUT"))).toBeFalse();
    expect(panel.session.review.drafts(pr.number)).toEqual([draft]);
  }
});

test("a repeated history cursor and a late page after leaving never overwrite the selected feed", async () => {
  for (const stale of [false, true]) {
    const { panel, page, cx, done, switchSession } = await reader({ older: stale ? undefined : "cursor" });
    const original = page.timeline;
    panel.pick(page, "older", cx);
    if (stale) {
      switchSession();
    }
    await done();
    expect(page.timeline).toBe(original);
    if (!stale) {
      expect(page.historyError).toContain("repeated");
    }
  }
});

test("page down in pinned tabs leaves the tall description in place until returning to it", async () => {
  const { page, scroll, cx, panel } = await reader();
  panel.navigate("next-region", cx);
  expect(page.control).toBe("conversation");
  scroll.position.offset = 0;
  panel.navigate("page-down", cx);
  expect(scroll.position.offset).toBe(0);
  panel.navigate("previous-region", cx);
  panel.navigate("page-down", cx);
  expect(page.at).toBe(page.selection.indexOf("body"));
  expect(scroll.position.offset).toBe(328);
  expect(panel.reveal).toBeFalse();
});

test("j/k and paging read a tall document to its edge before moving to adjacent rows", async () => {
  const { page, scroll, cx, panel } = await reader();
  page.at = page.selection.indexOf("body");
  scroll.position.offset = 0;
  panel.navigate("down", cx);
  expect(scroll.position.offset).toBe(64);
  panel.navigate("page-down", cx);
  expect(scroll.position.offset).toBe(392);
  panel.navigate("page-down", cx);
  expect(scroll.position.offset).toBe(620);
  expect(page.at).toBe(2);
  panel.navigate("down", cx);
  expect(page.at).toBe(3);
  panel.navigate("up", cx);
  expect(scrollPost(page, "page-up", scroll)).toBeTrue();
  expect(scroll.position.offset).toBe(292);
  expect(scrollPost(page, "page-up", scroll)).toBeTrue();
  expect(scroll.position.offset).toBe(0);
  expect(scrollPost(page, "up", scroll)).toBeFalse();
});
