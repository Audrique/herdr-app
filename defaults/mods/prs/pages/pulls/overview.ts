import type { PullRow } from "../../../../types/pulls.js";
import { checkStatus } from "../../github/client.js";
import { location, neighbors, sessionStacks } from "../../review/drafts.js";
import type { RowActions } from "../controls.js";
import { refreshControl, row, tabRow } from "../controls.js";
import { discussion } from "../review/conversation.js";
import type { Page, PageOf } from "../navigation.js";
import { staleNotes } from "../review/drafts.js";
import { draftPreview, label, prose, summary } from "../text.js";
import { mergeBox, stackBanner } from "./stack.js";

export function overviewRows(panel: RowActions, page: PageOf<"detail">): Array<PullRow> {
  const { pr, activity } = page;
  if (!pr) {
    return [];
  }
  const drafts = panel.session.review.drafts(pr.number);
  const notes = drafts.filter((d) => d.body.trim());
  const linked = panel.session.review.rows(panel.session.pulls).flatMap((r) => (r.pr ? [r.pr] : []));
  const tracked = linked.some((other) => other.number === pr.number);
  const stack = sessionStacks(linked, panel.session.review.repo).get(pr.number);
  const navigator = stack && stackBanner(panel, stack, pr.number);
  const checks = activity?.statusCheckRollup ?? [];
  const count = activity?.checkCount ?? checks.length;
  const pass = checks.filter((check) => checkStatus(check) === "Passed").length;
  const showChecks = page.showChecks ?? checks.length <= 3;
  const linkedSessions = (panel.owners().get(pr.number) ?? []).map(({ id, name }) =>
    row(`Resume ${name}`, () => panel.resume(id), "Linked session", null, `resume:${JSON.stringify([id, name])}`),
  );
  // A single owner can be reached from the title, even when the discussion
  // is long. Keep a choice of sessions when more than one has linked it.
  const resume = !tracked && !pr.stack && linkedSessions.length === 1 ? linkedSessions[0] : undefined;
  return [
    {
      id: resume?.id ?? "summary",
      title: resume?.title,
      pr,
      activity,
      checks: count ? `${pass}/${count}` : undefined,
      // GitHub puts native stack navigation beside the state badge.
      // Keep locally inferred previews visibly distinct from membership.
      action: pr.stack && !stack?.proposed ? navigator?.action : resume?.action,
    },
    tabRow(panel, page),
    ...(navigator && (!pr.stack || stack?.proposed) ? [navigator] : []),
    {
      id: "body",
      post: { id: "body", author: pr.author, createdAt: pr.createdAt ?? "", body: pr.body?.trim() ? pr.body : "" },
    },
    ...discussion(panel, page),
    ...(activity?.reviewDecision ? [{ id: "review-decision", heading: decision(activity.reviewDecision) }] : []),
    ...(count
      ? [
          {
            id: "checks",
            heading: pass === count ? "All checks have passed" : "Checks",
            tag: count > checks.length ? `${checks.length} of ${count} shown` : `${pass} of ${count} passed`,
            collapsed: !showChecks,
            action: (cx) => {
              page.showChecks = !showChecks;
              cx.notify();
            },
          } satisfies PullRow,
          ...(showChecks
            ? checks.map<PullRow>((check, i) => ({
                id: `check:${check.id ?? i}`,
                title: check.name || check.context,
                status: checkStatus(check),
              }))
            : []),
        ]
      : activity === null
        ? [prose("Checks and review status unavailable.")]
        : []),
    ...mergeBox(panel, page, pr, stack),
    row("Write a comment", (cx) => panel.edit(pr, cx), "Saved locally until you post"),
    ...(drafts.length ? [{ heading: "Local drafts", tag: String(drafts.length) }] : []),
    ...drafts.map<PullRow>((draft) => ({
      ...draftPreview(draft),
      title: `Edit · ${location(draft.anchor)}`,
      action: (cx) => panel.edit(pr, cx, null, draft),
    })),
    ...(notes.length && !staleNotes(pr, notes)
      ? [row(`Send ${notes.length} to a new agent…`, (cx) => panel.agents(pr, notes, cx))]
      : []),
    ...neighbors(pr, linked, panel.session.review.repo)
      .filter(({ pr: other }) => !pr.stack || !stack?.layers.some((layer) => layer.pr.number === other.number))
      .map(({ label: direction, pr: other }) =>
        row(
          `${direction} · ${label(other)}`,
          (cx) => panel.open(other.number, cx),
          summary(other),
          null,
          `stack:${other.number}`,
        ),
      ),
    ...(resume ? [] : linkedSessions),
    row(
      tracked ? "Unlink from session" : "Link to session",
      (cx) => {
        panel.session.review.update(pr.number, (entry) => {
          entry.reason = tracked ? "Hidden" : "Pinned";
          if (!tracked) {
            panel.session.folded.delete("session");
          }
        });
        // Removing a layer invalidates all previews in the history.
        // Returning to a cached Conversation could expose the removed PR.
        let list: Page = page;
        while (list.parent) {
          list = list.parent;
        }
        panel.show(list, cx);
      },
      tracked && drafts.length ? "Relink to restore your local drafts" : null,
    ),
    refreshControl(panel, pr),
  ];
}

function decision(state: string) {
  if (state === "APPROVED") {
    return "Changes approved";
  }
  return state === "CHANGES_REQUESTED" ? "Changes requested" : "Review required";
}
