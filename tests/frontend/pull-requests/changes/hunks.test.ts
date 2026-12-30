import { preparePage, viewContext } from "../../../../defaults/mods/prs/pages/navigation.ts";
import { emphasize, patchRows, readingCenter } from "../../../../defaults/mods/prs/review/patch.ts";
import { currentPage, place, required, tasks, view, visiblePage } from "../fixtures/panel";
import { file, pr } from "../fixtures/pulls";
import { expect, test } from "bun:test";

test("old/new side line numbers reset at each hunk and skip metadata", () => {
  expect(
    patchRows(pr, file)
      .filter((r) => r.anchor)
      .map((r) => [r.oldLine, r.newLine]),
  ).toEqual([
    [3, 4],
    [4, null],
    [null, 5],
    [5, 6],
    [30, null],
    [null, 90],
  ]);
  expect(patchRows(pr, file).map((r) => r.anchor && [r.anchor.side, r.anchor.line])).toEqual([
    undefined,
    ["RIGHT", 4],
    ["LEFT", 4],
    ["RIGHT", 5],
    ["RIGHT", 6],
    undefined,
    ["LEFT", 30],
    undefined,
    ["RIGHT", 90],
  ]);
});

test("a large deleted line reserves both line-number gutters without counting patch metadata", () => {
  const { panel } = view();
  panel.page = preparePage({ kind: "files", parent: currentPage(panel), files: [], n: 1, pr });
  panel.changes.openFile(
    visiblePage(panel, "files"),
    { ...file, filename: "long.txt", patch: "@@ -100000,1 +1,0 @@\n-old" },
    { notify() {} },
  );
  expect(visiblePage(panel, "diff").digits).toBe(6);
  expect(visiblePage(panel, "diff").rows[1].oldLine).toBe(100_000);
  expect(visiblePage(panel, "diff").rows[1].newLine).toBeNull();
});

test("paired patches emphasize only the changed span and leave unpaired and oversized lines untouched", () => {
  const long = "x".repeat(513);
  const input = {
    ...file,
    patch: `@@ -1,3 +1,4 @@\n-let value = "😀";\n-${long}true\n+let value = "😄";\n+${long}false\n+extra\n context`,
  };
  const rows = emphasize(patchRows(pr, input));
  expect(rows[1].emphasis).toEqual(['let value = "', "😀", '";']);
  expect(rows[3].emphasis).toEqual(['let value = "', "😄", '";']);
  expect(rows.filter((r) => r.emphasis)).toHaveLength(2);
  expect(rows.map((r) => r.text).join("\n")).toBe(input.patch);
});

test("returning to a file restores the saved viewport with the cursor on screen even after resizing", () => {
  expect(readingCenter(37, 32, 200, 21 * 24, 24)).toBe(42);
  expect(readingCenter(37, 32, 200, 3 * 24, 24)).toBe(36);
  expect(readingCenter(37, 63, 200, 7 * 24, 24)).toBe(40);
  expect(readingCenter(190, 188, 200, 25 * 24, 24)).toBe(199);
  expect(readingCenter(118, 98.5, 124, 612, 24)).toBe(123);
  expect(readingCenter(118, 98, 124, 617, 24)).toBe(123);
  expect(readingCenter(99, 98.5, 124, 312, 24)).toBe(105);
  expect(readingCenter(10, 0, 32, 15, 24)).toBe(10);
  expect(readingCenter(1, 0, 2, 0, 24)).toBe(1);
});

test("hunk controls reveal the next group with its heading and never wrap into another file", () => {
  const { panel } = view();
  const { cx } = tasks();
  place(panel, { kind: "files", files: [file], parent: currentPage(panel), n: 1, pr });
  panel.changes.openFile(visiblePage(panel, "files"), file, cx);
  const page = visiblePage(panel, "diff");
  panel.navigate("next-hunk", cx);
  expect(page.rows[page.at].oldLine).toBe(30);
  expect(page.rows[required(page.top)].text).toStartWith("@@ -30");
  panel.navigate("next-hunk", cx);
  expect(page.rows[page.at].oldLine).toBe(30);
  panel.navigate("previous-hunk", cx);
  expect(page.at).toBe(1);
  panel.navigate("previous-hunk", cx);
  expect(page.at).toBe(1);
});

test("Visual Line skips discussions, extends backwards, cancels and opens the local editor on c", () => {
  const { panel, actions } = view();
  const cx = { notify() {} };
  const source = {
    ...file,
    filename: "test.ts",
    patch: "@@ -1,2 +1,5 @@\n before\n+one\n+two\n+three\n after\n@@ -12 +15 @@\n end",
  };
  Object.assign(panel, { lines: { offset: () => ({ y: 0 }), viewport_size: () => ({ height: 120 }) } });
  place(panel, {
    kind: "files",
    pr,
    n: 1,
    files: [source],
    parent: preparePage({
      kind: "detail",
      pr,
      groups: [
        [
          {
            id: 1,
            created_at: "today",
            body: "example",
            path: source.filename,
            line: 3,
            side: "RIGHT",
            commit_id: pr.headRefOid,
          },
        ],
      ],
    }),
  });
  panel.changes.openFile(visiblePage(panel, "files"), source, cx);
  const page = visiblePage(panel, "diff");
  page.at = 5;
  for (const key of ["visual", "up", "up"]) {
    panel.navigate(key, cx);
  }
  expect(viewContext(page)).toEqual({ page: "diff", lines: 3, hunks: true });
  expect(viewContext(page)).not.toHaveProperty("row");
  expect(viewContext({ ...page, control: "back" }).row).toBe("back");
  expect(viewContext({ ...page, at: 0 }).row).toBe("heading");
  expect(viewContext({ ...page, at: 4 }).row).toBe("thread");
  expect(page.at).toBe(2);
  panel.navigate("cancel", cx);
  expect(currentPage(panel)).toBe(page);
  expect(page.visual).toBeUndefined();
  for (const key of ["visual", "down", "down", "comment"]) {
    panel.navigate(key, cx);
  }
  expect(currentPage(panel)).toMatchObject({
    kind: "edit",
    range: { from: 2, to: 5 },
    draft: { anchor: { path: "test.ts", side: "RIGHT", startLine: 2, line: 4 } },
  });
  expect(page.visual).toBeUndefined();
  const popup = currentPage(panel);
  panel.pick(page, 1, cx); // A click through the popup cannot retarget the draft.
  expect(currentPage(panel)).toBe(popup);
  expect(actions).toEqual([]);
  panel.back(cx);
  expect(currentPage(panel)).toBe(page);
  expect(page.at).toBe(5);
  for (const key of ["visual", "last"]) {
    panel.navigate(key, cx);
  }
  expect(page.at).toBe(6);
  panel.navigate("cancel", cx);
  panel.typing = true;
  panel.navigate("visual", cx);
  panel.navigate("comment", cx);
  panel.navigate("review", cx);
  expect(currentPage(panel)).toBe(page);
  expect(page.visual).toBeUndefined();
});
