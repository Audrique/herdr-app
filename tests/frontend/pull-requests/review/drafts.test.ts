import { Review } from "../../../../defaults/mods/prs/review/drafts.ts";
import { currentPage, fakeClient, pickAction, place, view, visiblePage } from "../fixtures/panel";
import { anchor, draft, file, pr, repo, store } from "../fixtures/pulls";
import { expect, test } from "bun:test";

test("unreadable local reviews cannot be overwritten by checkout discovery or a later edit", () => {
  const db = store();
  const notes = new Review(db, "s", repo);
  for (const raw of [
    "{",
    "null",
    "[]",
    JSON.stringify({ 11: { drafts: [{ ...draft, anchor: { ...anchor, line: "3" } }] } }),
    JSON.stringify({ 11: { drafts: [{ id: "pending" }] } }),
  ]) {
    db.setItem(notes.key, raw);
    expect(() => notes.associate([12])).toThrow();
    expect(() => notes.save(11, draft)).toThrow();
    expect(db.getItem(notes.key)).toBe(raw);
  }
});

test("drafts survive reload without crossing sessions, repositories, or PRs; late success cannot erase an edit", () => {
  const db = store();
  const r = new Review(db, "s", repo);
  r.save(11, draft);
  expect(new Review(db, "s", repo).drafts(11)).toEqual([draft]);
  expect(new Review(db, "s", "another/repo").drafts(11)).toEqual([]);
  expect(new Review(db, "s2", repo).drafts(11)).toEqual([]);
  expect(r.drafts(10)).toEqual([]);
  r.save(11, { ...draft, body: "edited" });
  r.remove(11, draft);
  expect(r.drafts(11)[0].body).toBe("edited");
  r.save(11, { ...draft, body: "" });
  expect(r.rows([])).toEqual([]);
});

test("Show in diff and repeated Review shortcuts return to the same tray without nesting pages", async () => {
  const { panel } = view();
  panel.session.checkout = new Review(store(), "s", repo);
  panel.session.review.save(pr.number, draft);
  Object.assign(panel, { lines: { offset: () => ({ y: 0 }) } });
  const tasks: Array<Promise<void>> = [];
  const cx = {
    notify() {},
    spawn(fn: (cx: unknown) => Promise<void>) {
      tasks.push(fn(cx));
    },
  };
  const overview = place(panel, { kind: "detail", pr });
  panel.navigate("review", cx);
  const tray = currentPage(panel);
  panel.client = () => fakeClient({ files: async () => [file] });
  for (const key of ["back", "review", "cancel"]) {
    pickAction(panel, "Show in diff", cx);

    await Promise.all(tasks);
    expect(currentPage(panel).kind).toBe("diff");
    expect(visiblePage(panel, "diff").rows[currentPage(panel).at].oldLine).toBe(anchor.line);
    panel.navigate(key, cx);
    expect(currentPage(panel)).toBe(tray);
  }
  panel.back(cx);
  expect(currentPage(panel)).toBe(overview);
});

test("older draft coordinates block the Overview shortcut and the review destinations", () => {
  const { panel, actions } = view();
  panel.session.checkout = new Review(store(), "s", repo);
  const stale = { ...draft, anchor: { ...anchor, head: "old" } };
  panel.session.review.save(pr.number, stale);
  const cx = { notify() {} };
  place(panel, { kind: "detail", pr });
  const titles = () => panel.rows(currentPage(panel)).map((r) => r.title);
  expect(titles()).not.toContain("Send 1 to a new agent…");
  panel.navigate("review", cx);
  expect(titles()).not.toContain("Post to GitHub…");
  expect(titles()).not.toContain("New agent…");
  place(panel, { kind: "agents", pr, drafts: [stale], agents: [] });
  panel.start(visiblePage(panel, "agents"), { run: ["agent"] }, cx);
  expect(actions).toHaveLength(0);
  expect(currentPage(panel).error).toContain("outdated");
});
