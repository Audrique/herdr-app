import type { PullRow } from "../../../../types/pulls.js";
import { checkStatus } from "../../github/client.js";
import { location, neighbors, sessionStacks } from "../../review/drafts.js";
import type { RowActions } from "../controls.js";
import { refreshControl, row, tabRow } from "../controls.js";
import { mergeControl } from "../merge/options.js";
import type { Page, PageOf } from "../navigation.js";
import { staleNotes } from "../review/drafts.js";
import { commentRows, label, paragraphs, prose, summary } from "../text.js";
import { stackBanner } from "./stack.js";

export function overviewRows(panel: RowActions, page: PageOf<"detail">): Array<PullRow> {
  const { pr, activity, groups } = page;
  if (!pr) {
    return [];
  }
  const drafts = panel.session.review.drafts(pr.number);
  const notes = drafts.filter((d) => d.body.trim());
  const checks = activity?.statusCheckRollup ?? [];
  const reviews = activity?.reviews ?? [];
  const passed = checks.filter((c) => checkStatus(c) === "Passed").length;
  const total = groups?.reduce((sum, group) => sum + group.length, 0);
  const linked = panel.session.review.rows(panel.session.pulls).flatMap((r) => (r.pr ? [r.pr] : []));
  const tracked = linked.some((other) => other.number === pr.number);
  const stack = sessionStacks(linked, panel.session.review.repo).get(pr.number);
  return [
    { id: "summary", pr, activity },
    tabRow(panel, page),
    ...(stack ? [stackBanner(panel, stack, pr.number)] : []),
    ...(pr.state === "OPEN" && !pr.isDraft ? [mergeControl(panel, pr, stack, activity)] : []),
    { heading: "Description" },
    ...paragraphs(pr.body || "No description.", "body"),
    {
      heading: "Checks",
      tag:
        activity?.checkCount && activity.checkCount > checks.length
          ? `${checks.length} of ${activity.checkCount} shown`
          : checks.length
            ? `${passed} of ${checks.length} passed`
            : null,
    },
    ...checks.map<PullRow>((check, i) => ({
      id: `check:${i}`,
      title: check.name || check.context,
      status: checkStatus(check),
    })),
    ...(!checks.length ? [prose(activity ? "No checks reported." : "Check and review details unavailable.")] : []),
    { heading: "Review activity", tag: activity?.reviewDecision?.replaceAll("_", " ").toLowerCase() },
    ...(activity?.reviewCount && activity.reviewCount > reviews.length
      ? [prose(`Showing the latest ${reviews.length} of ${activity.reviewCount} reviews.`)]
      : []),
    ...reviews.flatMap((review, i) =>
      commentRows(`review:${i}`, review.author?.login, review.state.replaceAll("_", " ").toLowerCase(), review.body),
    ),
    row(
      "Comments",
      (cx) => panel.show({ kind: "conversation", title: `#${pr.number} · Comments`, parent: page, pr, groups }, cx),
      groups ? null : "Unavailable · refresh PR to retry",
      String(total ?? "–"),
      "comments",
    ),
    row("Write a comment", (cx) => panel.edit(pr, cx), "Saved locally until you post"),
    ...(drafts.length ? [{ heading: "Local drafts", tag: String(drafts.length) }] : []),
    ...drafts.map((draft) =>
      row(draft.body, (cx) => panel.edit(pr, cx, null, draft), location(draft.anchor), "Edit", `draft:${draft.id}`),
    ),
    ...(notes.length && !staleNotes(pr, notes)
      ? [row(`Send ${notes.length} to a new agent…`, (cx) => panel.agents(pr, notes, cx))]
      : []),
    ...neighbors(pr, linked, panel.session.review.repo).map(({ label: direction, pr: other }) =>
      row(
        `${direction} · ${label(other)}`,
        (cx) => panel.open(other.number, cx),
        summary(other),
        null,
        `stack:${other.number}`,
      ),
    ),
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
        // Returning to a cached Overview could expose the removed PR.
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
