import type { PullRow, Stack } from "../../../../types/pulls.js";
import { sessionStacks, trackedBy } from "../../review/drafts.js";
import type { RowActions } from "../controls.js";
import { refreshControl, row } from "../controls.js";
import type { PageOf } from "../navigation.js";
import type { ListWarning } from "../../session/pulls.js";
import { editHint, prose } from "../text.js";
import { repositoryStacks, stackBanner } from "./stack.js";

export function updateList(page: PageOf<"list">, hasResults: boolean, warning?: ListWarning) {
  page.loading = false;
  page.refreshing = true;
  if (!warning) {
    return;
  }
  page.warning = true;
  if (warning === "incomplete") {
    page.note ??= "Some session details unavailable. Open a PR to retry.";
  } else {
    const prefix = hasResults ? "Showing previous results. " : "";
    page.note = prefix + "Cannot update open PRs. Check gh auth status. " + warning.error;
  }
}

export function listRows(panel: RowActions): Array<PullRow> {
  const linked = panel.session.review.rows(panel.session.pulls);
  // Don't select a temporary repository heading that would scroll the
  // session group offscreen when branch matches arrive.
  if (!linked.length && !panel.session.pulls.length && panel.page?.refreshing && !panel.page.note) {
    return [];
  }
  const stacks = sessionStacks(
    linked.flatMap(({ pr }) => (pr ? [pr] : [])),
    panel.session.review.repo,
  );
  const cards = new Map(
    linked.map(({ number, pr, reason, count }) => [
      number,
      {
        ...row(pr?.title ?? `#${number}`, (cx) => panel.open(number, cx), null, reason, `pr:${number}`),
        pr,
        count,
        number,
      },
    ]),
  );
  const rows: Array<PullRow> = [];
  const section = (id: "session" | "repository", heading: string, count: number) => {
    rows.push({
      id,
      heading,
      tag: String(count),
      collapsed: panel.session.folded.has(id),
      action: (cx) => {
        const page = panel.page;
        if (page?.kind !== "list") {
          return;
        }
        if (!panel.session.folded.delete(id)) {
          panel.session.folded.add(id);
        }
        // Another key can arrive before paint. Only an explicit fold changes
        // this snapshot early. Background updates still resolve by painted ID.
        page.at = page.selection.reconcile(listRows(panel), page.at);
        cx.notify();
      },
    });
  };
  if (linked.length) {
    section("session", "This session", linked.length);
  }
  if (!panel.session.folded.has("session")) {
    rows.push(...groupCards(panel, cards, stacks, "session"));
  }
  const others = panel.session.pulls.filter((pr) => pr.state === "OPEN" && !cards.has(pr.number));
  section("repository", linked.length ? "Other open PRs" : "Open PRs", others.length);
  if (!panel.session.folded.has("repository")) {
    const saved = panel.session.review.read();
    const owners = panel.owners();
    const open = new Map<number, PullRow>();
    for (const pr of others) {
      open.set(pr.number, {
        ...row(pr.title, (cx) => panel.open(pr.number, cx), null, null, `pr:${pr.number}`),
        number: pr.number,
        pr,
        count: saved[pr.number]?.drafts?.length,
        owner: owners
          .get(pr.number)
          ?.map((space) => space.name)
          .join(", "),
      });
    }
    rows.push(...groupCards(panel, open, repositoryStacks(panel.session), "repository"));
    if (!others.length && !panel.page?.refreshing && !panel.page?.note) {
      rows.push(prose(linked.length ? "No other open pull requests." : "No open pull requests."));
    }
  }
  return [...rows, row("Link a pull request", (cx) => panel.linkForm(cx)), refreshControl(panel)];
}

function groupCards(
  panel: RowActions,
  cards: ReadonlyMap<number, PullRow>,
  stacks: Map<number, Stack>,
  section: "session" | "repository",
) {
  const rows: Array<PullRow> = [];
  const shown = new Set<Stack>();
  for (const [number, card] of cards) {
    const stack = stacks.get(number);
    if (!stack) {
      rows.push(card);
    } else if (!shown.has(stack)) {
      shown.add(stack);
      rows.push(stackBanner(panel, stack, section));
      // A linked card stays in This session. The repository map can
      // still show the full stack, but the list rail must stop at gaps.
      for (const [i, layer] of stack.layers.entries()) {
        const member = cards.get(layer.pr.number);
        if (!member) {
          continue;
        }
        rows.push({
          ...member,
          ...layer,
          above: layer.above && cards.has(stack.layers[i - 1].pr.number),
          below: layer.below && cards.has(stack.layers[i + 1].pr.number),
          proposed: !!stack.proposed && !layer.pr.stack,
        });
      }
    }
  }
  return rows;
}

export function linkRows(panel: RowActions, page: PageOf<"link">, editKey?: string): Array<PullRow> {
  const saved = Object.entries(panel.session.review.read()).flatMap(([number, item]) => {
    if (trackedBy(item) || !item.drafts?.length) {
      return [];
    }
    return [row(`Relink #${number}`, (cx) => panel.link(page, cx, number), null, `${item.drafts.length} local`)];
  });

  return [
    row("Link to this session", (cx) => panel.link(page, cx), editHint("Enter a number or URL", editKey)),
    ...(saved.length ? [{ heading: "Unlinked drafts" }] : []),
    ...saved,
  ];
}
