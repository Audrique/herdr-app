import { preparePage } from "../../../../defaults/mods/prs/pages/navigation.ts";
import { Review } from "../../../../defaults/mods/prs/review/drafts.ts";
import { FileBrowser, commonDirectory } from "../../../../defaults/mods/prs/pages/changes/browser.ts";
import { fileBatches } from "../../../../defaults/mods/prs/github/files.ts";
import { ListSelection } from "../../../../defaults/shared/input/selection.ts";
import type { FileChange } from "../../../../defaults/types/pulls.ts";
import { currentPage, fakeClient, place, required, tasks, view, visiblePage } from "../fixtures/panel";
import { file, pr, repo, store } from "../fixtures/pulls";
import { expect, test } from "bun:test";

test("previous and next files share one Changes page and retain the cursor, scroll and pan per file", () => {
  const { panel } = view();
  const { cx } = tasks();
  const changed = { ...pr, changedFiles: 3 };
  const files = [file, { ...file, filename: "next" }, { ...file, filename: "image.png", patch: undefined }];
  const parent = preparePage({
    kind: "files",
    files,
    parent: currentPage(panel),
    n: 1,
    selection: new ListSelection(),
    pr: changed,
  });
  panel.page = parent;
  Object.assign(panel, { lines: { offset: () => ({ y: 48 }) } });
  panel.changes.openFile(visiblePage(panel, "files"), file, cx);
  visiblePage(panel, "diff").top = undefined;
  visiblePage(panel, "diff").pan = 48;
  currentPage(panel).at = 4;
  const first = visiblePage(panel, "diff");
  panel.navigate("previous-file", cx);
  expect(currentPage(panel)).toBe(first);
  panel.navigate("next-file", cx);
  expect(visiblePage(panel, "diff").file.filename).toBe("next");
  panel.changes.stepFile(first, 1, cx);
  expect(visiblePage(panel, "diff").file.filename).toBe("next");
  panel.navigate("next-file", cx);
  expect(visiblePage(panel, "diff").rows[0].text).toContain("No patch");
  panel.navigate("previous-file", cx);
  panel.navigate("previous-file", cx);
  expect(currentPage(panel)).toMatchObject({ at: 4, top: 2, pan: 48, title: file.filename });
  panel.navigate("next-file", cx);
  panel.navigate("back", cx);
  expect(currentPage(panel)).toBe(parent);
  expect(panel.rows(currentPage(panel))[currentPage(panel).at].file?.filename).toBe("next");
});

test("the diff file browser is a reversible second cursor, even when compact or invoked by a late click", () => {
  const { panel, switchSession } = view();
  const { cx } = tasks();
  const files = Array.from({ length: 10 }, (_, n) => ({ ...file, filename: `dir-${n}/index.ts` }));
  const changed = { ...pr, changedFiles: files.length };
  place(panel, { kind: "files", files, parent: currentPage(panel), n: 1, selection: new ListSelection(), pr: changed });
  panel.changes.openFile(visiblePage(panel, "files"), files[2], cx);
  const original = visiblePage(panel, "diff");
  original.at = 4;
  original.pan = 80;
  original.visual = 2;
  expect(panel.changes.fileCount(original)).toBe(3);
  panel.short = true;
  expect(panel.changes.fileCount(original)).toBe(0);
  for (const key of ["browse-files", "down", "page-down"]) {
    panel.navigate(key, cx);
  }
  expect(panel.changes.fileCount(original)).toBe(3);
  expect(required(original.browsing).at).toBe(6);
  expect(original.visual).toBeUndefined();
  panel.navigate("cancel", cx);
  expect(currentPage(panel)).toBe(original);
  expect(original).toMatchObject({ at: 4, pan: 80 });
  expect(original.browsing).toBeUndefined();
  for (const key of ["browse-files", "first", "up", "last", "down", "pick"]) {
    panel.navigate(key, cx);
  }
  expect(visiblePage(panel, "diff").file).toBe(files[9]);
  panel.changes.chooseFile(original, files[0].filename, cx);
  expect(visiblePage(panel, "diff").file).toBe(files[9]);
  panel.changes.chooseFile(visiblePage(panel, "diff"), files[2].filename, cx);
  expect(currentPage(panel)).toMatchObject({ file: files[2], at: 4, pan: 80 });
  panel.navigate("next-hunk", cx);
  expect(visiblePage(panel, "diff").rows[currentPage(panel).at].oldLine).toBe(30);
  panel.navigate("previous-hunk", cx);
  expect(currentPage(panel).at).toBe(1);
  switchSession();
  panel.changes.chooseFile(visiblePage(panel, "diff"), files[5].filename, cx);
  expect(visiblePage(panel, "diff").file).toBe(files[2]);
});

const common = (...paths: Array<string>) => commonDirectory(paths.map((filename) => ({ ...file, filename })));

test("the side column shortens only whole directories shared by every file", () => {
  expect(common()).toBe("");
  expect(common("src/index.ts")).toBe("");
  expect(common("src/api/read.ts", "src/api/retry.ts")).toBe("src/api/");
  expect(common("src/a/file.ts", "src/ab/file.ts")).toBe("src/");
  expect(common("src/a/file.ts", "source/ab/file.ts")).toBe("");
  expect(common("src/a/file.ts", "LICENSE")).toBe("");
});

test("the side file column pages by its actual viewport and keeps the selected file on resize", () => {
  const { panel } = view();
  const { cx } = tasks();
  const files = Array.from({ length: 60 }, (_, i) => ({ ...file, filename: `src/${i}.ts` }));
  const changed = { ...pr, changedFiles: files.length };
  place(panel, { kind: "files", files, parent: currentPage(panel), n: 1, selection: new ListSelection(), pr: changed });
  panel.changes.openFile(visiblePage(panel, "files"), files[2], cx);
  const original = visiblePage(panel, "diff");
  original.at = 4;
  original.pan = 80;
  panel.columnWidth = 256;
  Object.assign(panel, { fileScroll: { viewport_size: () => ({ height: 493 }) } });
  expect(panel.changes.fileColumn(original)).toBe(256);
  expect(panel.changes.fileCount(original)).toBe(20);
  for (const key of ["browse-files", "page-down"]) {
    panel.navigate(key, cx);
  }
  expect(required(original.browsing).at).toBe(22);
  panel.columnWidth = 0;
  expect(panel.changes.fileCount(original)).toBe(8);
  panel.navigate("page-up", cx);
  expect(required(original.browsing).at).toBe(14);
  panel.columnWidth = 280;
  panel.navigate("pick", cx);
  expect(visiblePage(panel, "diff").file).toBe(files[14]);
  panel.changes.chooseFile(visiblePage(panel, "diff"), files[2].filename, cx);
  expect(currentPage(panel)).toMatchObject({ file: files[2], at: 4, pan: 80 });
  visiblePage(panel, "diff").parent.files = [files[2]];
  expect(panel.changes.fileColumn(visiblePage(panel, "diff"))).toBe(0);
  expect(panel.changes.fileCount(visiblePage(panel, "diff"))).toBe(0);
});

test("path filtering includes previous names, preserves matches and never treats the query as a pattern", async () => {
  const files = [
    { ...file, filename: "lib/input.test.ts" },
    { ...file, filename: "lib/input.ts", previous_filename: "source/[old].ts" },
  ];
  const chooser = new FileBrowser(1, files, files[1]);
  chooser.filter(" LIB input ");
  expect(chooser.at).toBe(1);
  chooser.filter("[old] input");
  expect(chooser.matches).toEqual([files[1]]);
  expect(chooser.at).toBe(0);
  chooser.filter("nothing");
  expect(chooser.matches).toEqual([]);
  chooser.filter("");
  expect(chooser.matches).toEqual(files);

  await chooser.turn(1, 2, async () => {
    throw new Error("diff changed");
  });
  expect(chooser.error).toContain("diff changed");
  expect(chooser.files).toBe(files);
  expect(chooser.n).toBe(1);
  expect(chooser.pending).toBeUndefined();
  expect(fileBatches(3003)).toBe(30);
  expect(fileBatches(100)).toBe(1);
});

test("browsing across batches keeps the patch in place until selection and ignores abandoned results", async () => {
  for (const action of ["cancel", "select", "return", "session"]) {
    const { panel, switchSession } = view();
    const { cx, done } = tasks();
    const changed = { ...pr, changedFiles: 101 };
    const overview = currentPage(panel);
    const files = Array.from({ length: 100 }, (_, i) => ({ ...file, filename: `folder/${i}.ts` }));
    const last = { ...file, filename: "folder/last.ts" };
    const request = Promise.withResolvers<Array<FileChange>>();
    const reads: Array<number> = [];
    panel.client = () =>
      fakeClient({
        files: async (target, n) => {
          expect(target).toBe(changed);
          reads.push(n);
          return request.promise;
        },
      });
    panel.session.checkout = new Review(store(), "s", repo);
    place(panel, { kind: "files", files, parent: overview, n: 1, pr: changed, at: 4, selection: new ListSelection() });
    panel.navigate("browse-files", cx);
    const original = visiblePage(panel, "diff");
    expect(original.file).toBe(files[2]);
    required(original.browsing).filter("last");
    panel.navigate("pick", cx);
    expect(currentPage(panel)).toBe(original);
    panel.navigate("right", cx);
    panel.navigate("right", cx);
    panel.navigate("pick", cx);
    expect(currentPage(panel)).toBe(original);
    if (action === "cancel") {
      panel.navigate("cancel", cx);
    }
    if (action === "session") {
      switchSession();
    }
    request.resolve([last]);
    await done();
    expect(reads).toEqual([2]);
    expect(currentPage(panel)).toBe(original);
    expect(visiblePage(panel, "diff").file).toBe(files[2]);
    if (action === "cancel") {
      expect(visiblePage(panel, "diff").browsing).toBeUndefined();
      continue;
    }
    if (action === "session") {
      panel.changes.chooseFile(original, last.filename, cx);
      expect(currentPage(panel)).toBe(original);
      continue;
    }
    expect(required(original.browsing).matches).toEqual([last]);
    expect(required(original.browsing).query).toBe("last");
    if (action === "return") {
      panel.navigate("left", cx);
      await done();
      expect(required(original.browsing).n).toBe(1);
      expect(required(original.browsing).matches).toEqual([]);
      expect(reads).toEqual([2]);
      continue;
    }
    panel.navigate("pick", cx);
    expect(visiblePage(panel, "diff").file).toBe(last);
    panel.navigate("back", cx);
    expect(visiblePage(panel, "files").n).toBe(2);
    expect(panel.rows(currentPage(panel))[currentPage(panel).at].file).toBe(last);
    panel.navigate("back", cx);
    expect(currentPage(panel)).toBe(overview);
  }
});

test("file navigation crosses a verified page boundary, and leaving during the read cancels the transition", async () => {
  for (const canceled of [true, false]) {
    const { panel } = view();
    const { cx, dispatch, done } = tasks();
    const changed = { ...pr, changedFiles: 101 };
    const files = Array.from({ length: 100 }, (_, i) => ({ ...file, filename: String(i) }));
    const overview = currentPage(panel);
    panel.session.checkout = new Review(store(), "s", repo);
    panel.client = () =>
      fakeClient({
        files: async (target: object, n: number) => {
          expect(target).toBe(changed);
          expect(n).toBe(2);
          return [file];
        },
      });
    place(panel, { kind: "files", files, parent: overview, n: 1, selection: new ListSelection(), pr: changed });
    panel.changes.openFile(visiblePage(panel, "files"), files[99], cx);
    const previous = visiblePage(panel, "diff");
    dispatch((event) => panel.navigate("next-file", event));
    if (canceled) {
      panel.navigate("back", cx);
    }
    await done();
    if (canceled) {
      expect(currentPage(panel)).toBe(previous);
    } else {
      expect(visiblePage(panel, "diff").file.filename).toBe(file.filename);
      panel.navigate("back", cx);
      expect(visiblePage(panel, "files").n).toBe(2);
      expect(panel.rows(currentPage(panel))[currentPage(panel).at].file?.filename).toBe(file.filename);
      panel.navigate("back", cx);
      expect(currentPage(panel)).toBe(overview);
    }
  }
});
