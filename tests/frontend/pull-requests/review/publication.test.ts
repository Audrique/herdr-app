import { preparePage } from "../../../../defaults/mods/prs/pages/navigation.ts";
import { Review } from "../../../../defaults/mods/prs/review/drafts.ts";
import type { result } from "../fixtures/github";
import { snapshotResult } from "../fixtures/github";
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
  const work: Array<Promise<void>> = [];
  const cx = {
    notify() {},
    spawn(fn: (c: unknown) => Promise<void>) {
      work.push(fn(cx));
    },
  };
  panel.client = () => fakeClient({ post: () => pending.promise });
  panel.post(page, cx);
  panel.post(page, cx);
  expect(work).toHaveLength(1);
  pending.reject(new Error("offline"));
  await Promise.all(work);
  expect(currentPage(panel).error).toContain("offline");
  expect(panel.rows(page).map((r) => r.title)).toEqual(["Go back"]);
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

test("GitHub batch retains all drafts on failure and newer edits on success", async () => {
  for (const failed of [true, false]) {
    const { panel } = view();

    panel.session.checkout = new Review(store(), "s", repo);
    panel.session.review.save(pr.number, draft);
    const tasks: Array<Promise<void>> = [];
    const cx = {
      notify() {},
      spawn(fn: (cx: unknown) => Promise<void>) {
        tasks.push(fn(cx));
      },
    };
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
    expect(tasks).toHaveLength(1);
    if (failed) {
      pending.reject(new Error("network"));
    } else {
      panel.session.review.save(pr.number, { ...draft, body: "edited" });
      pending.resolve();
    }
    await Promise.all(tasks);
    if (failed) {
      expect(page.error).toContain("network");
    } else {
      expect(currentPage(panel)).toBe(tray);
    }
    expect(panel.session.review.drafts(pr.number)).toEqual([failed ? draft : { ...draft, body: "edited" }]);
  }
});
