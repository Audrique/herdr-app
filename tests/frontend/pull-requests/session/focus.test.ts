import { listing } from "../fixtures/listing";
import { currentPage, tasks, view } from "../fixtures/panel";
import { pr } from "../fixtures/pulls";
import { expect, test } from "bun:test";

function split() {
  const first = { tab: "tab", pane: "left", terminal: "t", cwd: "/checkout", branch: "topic" };
  const next = { ...first, pane: "right", terminal: "other" };
  const focus = { space: "s", tab: first.tab, pane: first.pane };
  const sources = { focused: () => focus, panes: () => [first, next] };
  return { sources, first, next, focus };
}

test("switching panes keeps the exact list, scroll state, grouping and selection until a real update", async () => {
  const { sources, first, next, focus } = split();
  const { panel, host, calls, tick, rows, cx } = listing(sources);
  host.labels = { "herdr.pr.11": pr.url };
  await tick();
  const page = currentPage(panel);
  const old = [...calls];
  page.at = page.selection.reconcile(rows(), 1);
  page.resume = { key: "pr:11", offset: 7 };
  panel.session.folded.add("repository");
  panel.reveal = false;
  for (const pane of [next, first, next, first, next]) {
    focus.pane = pane.pane;
    panel.syncVisit();
    await tick();
    expect(panel.page).toBe(page);
    expect(page.selection.idAt(page.at)).toBe("pr:11");
    expect(page.resume).toEqual({ key: "pr:11", offset: 7 });
    expect(page.loading || page.refreshing).toBeFalsy();
    expect(panel.reveal).toBeFalse();
    expect(rows().find((row) => row.id === "repository")?.collapsed).toBeTrue();
    expect(calls).toEqual(old);
  }
  host.status = "working";
  await tick();
  expect(calls).toEqual(old);
  host.status = "idle";
  await tick();
  expect(calls.filter((name) => name === "graphql")).toHaveLength(2);
  panel.navigate("refresh", cx);
  await tick();
  expect(calls.filter((name) => name === "graphql")).toHaveLength(3);
  expect(currentPage(panel).selection).toBe(page.selection);
});

test("a sibling in another checkout cannot silently retarget publication or a manual refresh of a PR", async () => {
  const { sources, next, focus } = split();
  const { panel, calls, tick, rows, cx } = listing(sources);
  await tick();
  const page = currentPage(panel);
  page.at = page.selection.reconcile(rows(), 1);
  next.cwd = "/other";
  focus.pane = next.pane;
  panel.syncVisit();
  await tick();
  expect(panel.page).toBe(page);
  page.posting = true;
  expect(() => panel.execFor(page)("gh", [])).toThrow("Checkout changed");
  expect(calls).toEqual(["graphql"]);
  page.posting = false;
  panel.navigate("refresh", cx);
  await tick();
  expect(calls).toEqual(["graphql", "graphql"]);
  expect(panel.visit?.cwd).toBe("/other");
  expect(currentPage(panel).selection).not.toBe(page.selection);
});

test("a list read survives a sibling focus change but cannot land after the session changes", async () => {
  const { sources, next, focus } = split();
  const { panel } = view(sources);
  const { cx, done } = tasks();
  const page = currentPage(panel);
  const pending = Promise.withResolvers<{ title: string }>();
  panel.schedule(page, cx, () => pending.promise);
  focus.pane = next.pane;
  panel.syncVisit();
  pending.resolve({ title: "Still here" });
  await done();
  expect(currentPage(panel).title).toBe("Still here");
  const stale = Promise.withResolvers<{ title: string }>();
  panel.schedule(page, cx, () => stale.promise);
  focus.space = "other";
  panel.syncVisit();
  stale.resolve({ title: "Previous session" });
  await done();
  expect(panel.page).toBeNull();
  expect(page.title).toBe("Still here");
});
