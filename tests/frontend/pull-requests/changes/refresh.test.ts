import { Review } from "../../../../defaults/mods/prs/review/drafts.ts";
import { currentPage, fakeClient, place, tasks, view, visiblePage } from "../fixtures/panel";
import { file, pr, repo, store } from "../fixtures/pulls";
import { expect, test } from "bun:test";

for (const revision of ["same", "headRefOid", "baseRefOid"] as const) {
  test(`Conversation refresh retains a batch-2 file and diff only for the same revisions (${revision})`, async () => {
    const { panel } = view();
    const { cx, done } = tasks();
    const initial = { ...pr, changedFiles: 103 };
    let live = initial;
    const files = Array.from({ length: 103 }, (_, i) => ({ ...file, filename: `folder/${i}.ts` }));
    const batches: Array<number> = [];
    panel.client = () =>
      fakeClient({
        pull: async () => live,
        files: async (_, n) => {
          batches.push(n);
          return files.slice((n - 1) * 100, n * 100);
        },
      });
    panel.session.checkout = new Review(store(), "s", repo);
    const original = place(panel, { kind: "detail", pr: initial, parent: currentPage(panel) });
    panel.changes.showBatch(initial, 2, cx);
    await done();
    const changes = visiblePage(panel, "files");
    const rows = panel.rows(changes);
    const index = rows.findIndex((row) => row.file === files[102]);
    expect(index).toBeGreaterThan(1);
    changes.at = changes.selection.reconcile(rows, index);
    panel.navigate("pick", cx);
    const diff = visiblePage(panel, "diff");
    Object.assign(diff, { at: 4, top: 2, pan: 48 });
    panel.navigate("back", cx);
    const resume = { key: "file:folder/102.ts", offset: 13 };
    changes.resume = resume;
    panel.navigate("back", cx);
    expect(currentPage(panel)).toBe(original);
    live = revision === "same" ? { ...initial } : { ...initial, [revision]: "changed" };
    panel.navigate("refresh", cx);
    await done();
    expect(visiblePage(panel, "detail").pr).toEqual(live);
    panel.navigate("browse-files", cx);
    await done();
    const reopened = visiblePage(panel, "files");
    expect(batches).toEqual([2, revision === "same" ? 2 : 1]);
    if (revision !== "same") {
      expect(reopened.positions?.size).toBe(0);
      expect(reopened.resume).toBeUndefined();
      return;
    }
    expect(reopened.resume).toEqual(resume);
    expect(panel.rows(reopened)[reopened.at].file).toBe(files[102]);
    panel.navigate("pick", cx);
    expect(visiblePage(panel, "diff")).toMatchObject({ at: 4, top: 2, pan: 48, file: files[102] });
  });
}
