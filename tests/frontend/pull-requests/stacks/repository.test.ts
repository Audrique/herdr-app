import { listing } from "../fixtures/listing";
import { currentPage, visiblePage } from "../fixtures/panel";
import { pull } from "../fixtures/pulls";
import { expect, test } from "bun:test";

function member(position: number, size = 24, number = 80) {
  return {
    ...pull(number + position, `topic-${position}`, "main"),
    stackEntry: { position, stack: { number, size, baseRefName: "main" } },
  };
}

test("the open PR list groups confirmed stacks by GitHub position without linking or fetching each layer", async () => {
  const { host, panel, tick, rows, calls, cx } = listing();
  const layers = Array.from({ length: 24 }, (_, i) => member(i + 1));
  host.open = [member(2, 2, 40), ...layers, member(1, 2, 40), pull(9, "standalone", "main")];
  await tick();
  const page = currentPage(panel);
  const cards = rows();
  expect(cards[0]).toMatchObject({ id: "repository", tag: "27" });
  expect(cards[1]).toMatchObject({ banner: { number: 40 }, tag: "2 PRs" });
  expect(cards[4]).toMatchObject({ banner: { number: 80 }, tag: "24 PRs" });
  const expected = layers.reverse().map((pr) => pr.number);
  expect(cards.slice(5, 29).map((row) => row.number)).toEqual(expected);
  expect(cards[29]).toMatchObject({ id: "pr:9" });
  page.at = page.selection.reconcile(cards, 4);
  panel.navigate("pick", cx);
  expect(visiblePage(panel, "stack").title).toBe("Stack #80");
  expect(rows().flatMap((row) => (row.pr ? [row.pr.number] : []))).toEqual(expected);
  expect(rows().at(-1)?.trunk).toBe("main");
  expect(panel.session.review.rows(panel.session.pulls)).toEqual([]);
  expect(calls).toEqual(["graphql"]);
  panel.session.pulls = panel.session.pulls.slice(0, -3);
  expect(rows()[0].text).toContain("changed");
});

test("a split stack preserves session scope and never connects across a missing card", async () => {
  const { host, panel, tick, rows, cx } = listing();
  const middle = member(2, 3);
  host.labels = { "herdr.pr.82": middle.url };
  const lower = pull(10, "lower", "main");
  const upper = { ...pull(11, "upper", "lower"), baseRefOid: lower.headRefOid };
  host.open = [member(1, 3), middle, member(3, 3), lower, upper];
  await tick();
  const cards = rows();
  expect(cards.filter((row) => row.banner).map((row) => row.tag)).toEqual(["1 of 3 loaded", "3 PRs"]);
  expect(cards.flatMap((row) => (row.number ? [row.number] : []))).toEqual([82, 83, 81, 10, 11]);
  expect(cards[5]).toMatchObject({ position: 3, below: false });
  expect(cards[6]).toMatchObject({ position: 1, above: false });
  const page = currentPage(panel);
  page.at = page.selection.reconcile(cards, 4);
  panel.navigate("pick", cx);
  expect(rows().flatMap((row) => (row.pr ? [row.pr.number] : []))).toEqual([83, 82, 81]);
  expect(rows().some((row) => row.id === "merge-options")).toBeFalse();
  expect(panel.session.review.rows(panel.session.pulls).map((r) => r.number)).toEqual([82]);
});
