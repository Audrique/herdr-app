import { preparePage, viewContext } from "../../../../defaults/mods/prs/pages/navigation.ts";
import { Review } from "../../../../defaults/mods/prs/review/drafts.ts";
import { readPull, result, snapshotResult } from "../fixtures/github";
import { currentPage, fakeClient, pickAction, place, tasks, view, visiblePage } from "../fixtures/panel";
import { draft, pr, repo, store } from "../fixtures/pulls";
import { expect, test } from "bun:test";

test("a failed publish keeps the draft and never retries on a second activation", async () => {
  const { panel } = view();

  panel.session.checkout = new Review(store(), "s", repo);
  panel.session.review.save(pr.number, draft);
  const page = preparePage({
    kind: "confirm",
    pr,
    draft,
    parent: preparePage({ kind: "edit", pr, draft, parent: currentPage(panel) }),
  });
  panel.page = page;
  const pending = Promise.withResolvers<void>();
  const { cx, done, pending: requests } = tasks();
  panel.client = () => fakeClient({ post: () => pending.promise });
  pickAction(panel, "Post to #11", cx);
  panel.navigate("pick", cx);
  expect(requests).toHaveLength(1);
  pending.reject(new Error("offline"));
  await done();
  expect(currentPage(panel).error).toContain("offline");
  const rows = panel.rows(page);
  page.at = page.selection.reconcile(rows, page.at);
  expect(rows.map((r) => r.title)).toEqual(["Go back"]);
  panel.navigate("pick", cx);
  expect(currentPage(panel)).toBe(page);
  expect(viewContext(page, rows).row).toBe("missing");
  panel.navigate("down", cx);
  panel.navigate("pick", cx);
  expect(currentPage(panel)).toBe(page.parent);
  expect(panel.session.review.drafts(pr.number)).toEqual([draft]);
});

test("a concurrent edit while checking the revision cancels the single comment POST", async () => {
  const ready = Promise.withResolvers<ReturnType<typeof result>>();
  const calls: Array<string> = [];
  const { panel } = view({
    exec: async (_cmd: string, args: Array<string>) => {
      calls.push(args[3]);
      return ready.promise;
    },
  });
  const review = new Review(store(), "s", repo);
  panel.session.checkout = review;
  review.save(pr.number, draft);
  const parent = preparePage({ kind: "edit", pr, draft, parent: currentPage(panel) });
  const page = place(panel, { kind: "confirm", pr, draft, parent });
  const { cx, done } = tasks();
  panel.post(page, cx);
  const replacement = { ...draft, body: "Edited elsewhere" };
  review.save(pr.number, replacement);
  ready.resolve(snapshotResult(pr));
  await done();
  expect(calls).toEqual(["graphql"]);
  expect(page.error).toContain("Local comment changed");
  expect(review.drafts(pr.number)).toEqual([replacement]);
});

test("reopening the same draft cannot submit it again before the first receipt", async () => {
  const ready = Promise.withResolvers<void>();
  let sends = 0;
  const { panel } = view();
  const review = new Review(store(), "s", repo);
  panel.session.checkout = review;
  review.save(pr.number, draft);
  const parent = preparePage({ kind: "edit", pr, draft, parent: currentPage(panel) });
  const { cx, done } = tasks();
  panel.client = () =>
    fakeClient({
      post: () => {
        sends++;
        return ready.promise;
      },
    });
  const first = place(panel, { kind: "confirm", pr, draft, parent });
  panel.post(first, cx);
  const second = place(panel, { kind: "confirm", pr, draft, parent });
  panel.post(second, cx);
  ready.resolve();
  await done();
  expect(sends).toBe(1);
  expect(review.drafts(pr.number)).toEqual([]);
  expect(panel.page).toBe(second);
  expect(first.posting).toBeFalse();
  expect(panel.sending.size).toBe(0);
});

for (const change of ["missing identity", "account", "repository", "checkout"]) {
  test(`publication stops and keeps the local note on ${change === "missing identity" ? change : change + " change"}`, async () => {
    let writes = 0;
    const { panel } = view({
      exec: async (cmd: string, args: Array<string>) => {
        if (cmd === "git") {
          return { code: 0, stdout: args[0] === "branch" ? "topic" : "git@github.com:Owner/Other.git", stderr: "" };
        }
        if (readPull(args)) {
          return snapshotResult({ ...pr, id: "pr-11" });
        }
        if (args[5]?.includes("HerdrReadScope(")) {
          const viewer = { id: change === "account" ? "other-user" : "user-1" };
          const repository = { id: change === "repository" ? "other-repo" : "repo-1", nameWithOwner: repo };
          return result({ data: { viewer, repository } });
        }
        writes++;
        throw new Error("Unexpected publication");
      },
    });
    const { cx, done } = tasks();
    panel.session.checkout = new Review(store(), "s", repo);
    panel.session.review.save(pr.number, draft);
    if (change !== "missing identity") {
      panel.session.scope = { viewer: "user-1", repository: "repo-1" };
    }
    if (change === "account" || change === "missing identity") {
      const parent = preparePage({ kind: "edit", pr, draft, parent: currentPage(panel) });
      panel.post(place(panel, { kind: "confirm", pr, draft, parent }), cx);
    } else {
      place(panel, { kind: "detail", pr });
      panel.navigate("review", cx);
      pickAction(panel, "Post to GitHub…", cx);
      panel.deliver(visiblePage(panel, "deliver"), cx);
    }
    await done();
    expect(writes).toBe(0);
    expect(currentPage(panel).error).toContain(change === "checkout" ? "Checkout changed" : "account or repository");
    expect(panel.session.review.drafts(pr.number)).toEqual([draft]);
  });
}

test("GitHub batch retains all drafts on failure and newer edits on success", async () => {
  for (const failed of [true, false]) {
    const { panel } = view();

    panel.session.checkout = new Review(store(), "s", repo);
    panel.session.review.save(pr.number, draft);
    const { cx, done, pending: requests } = tasks();
    place(panel, { kind: "detail", pr });
    panel.navigate("review", cx);
    const tray = currentPage(panel);
    const rows = panel.rows(tray);
    expect(rows.find((r) => r.title === "Agent beside this review")?.action).toBeNull();
    pickAction(panel, "Post to GitHub…", cx);
    const page = visiblePage(panel, "deliver");
    const pending = Promise.withResolvers<void>();
    panel.client = () => fakeClient({ postReview: () => pending.promise });
    panel.deliver(page, cx);
    panel.deliver(page, cx);
    expect(requests).toHaveLength(1);
    if (failed) {
      pending.reject(new Error("network"));
    } else {
      panel.session.review.save(pr.number, { ...draft, body: "edited" });
      pending.resolve();
    }
    await done();
    if (failed) {
      expect(page.error).toContain("network");
    } else {
      expect(currentPage(panel)).toBe(tray);
    }
    expect(panel.session.review.drafts(pr.number)).toEqual([failed ? draft : { ...draft, body: "edited" }]);
  }
});
