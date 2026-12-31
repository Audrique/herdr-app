import type { PullRow } from "../../../../types/pulls.js";
import { urlFor } from "../../shared/projects/checkout.js";
import type { RowActions } from "../controls.js";
import { row } from "../controls.js";
import type { PageOf } from "../navigation.js";
import { batchRows } from "./batch.js";

type Popup = PageOf<"confirm-action" | "batch">;

export function affectedPulls(page: Popup) {
  return page.kind === "batch" ? (page.plan?.pulls ?? []) : page.operation.layers.filter((pr) => pr.state === "OPEN");
}

function stackOutcome(page: PageOf<"confirm-action">, number: number): PullRow {
  const title = "#" + number;
  const { result, error } = page;
  if (error) {
    const failed = error.match(/^#\d+ · /)?.[0];
    if (!failed?.startsWith(title + " ")) {
      return { title, status: "Skipped" };
    }
    return { title, status: "Failed", subtitle: error.slice(failed.length) };
  }
  if (result?.status === "rebased" && !result.changed?.includes(number)) {
    return { title, status: "Skipped", tag: "Unchanged" };
  }
  if (result?.status === "merged" || result?.status === "rebased") {
    return { title, tag: result.status === "merged" ? "Merged" : "Rebased", status: "Passed" };
  }
  const tag = result?.outcomes?.get(number) ?? "Unconfirmed";
  return {
    title,
    tag,
    status: tag === "Merged" ? "Passed" : tag === "Changed" || tag === "Closed" ? "Skipped" : "Pending",
  };
}

export function feedbackRows(panel: RowActions, page: Popup): Array<PullRow> {
  const batch = page.kind === "batch";
  const stopped = batch && page.stopped;
  const queue = batch ? page.method === "queue" : page.operation.kind === "merge" && page.operation.method === "queue";
  const rebase = !batch && page.operation.kind === "restack";
  if (page.posting) {
    return [{ id: "merge-progress", title: page.note || (rebase ? "Rebasing…" : queue ? "Queueing…" : "Merging…") }];
  }
  const pulls = affectedPulls(page);
  const error =
    stopped && stopped.status === "Failed" ? `#${pulls[page.done].number} · ${stopped.message}` : page.error;
  const waiting = batch
    ? stopped
      ? stopped.status === "Pending"
      : queue
    : page.result?.status === "pending" || page.result?.status === "enqueued";
  const rows: Array<PullRow> = [
    {
      id: "merge-feedback",
      title: page.title,
      status: error ? "Failed" : waiting ? "Pending" : "Passed",
      subtitle: page.expanded && pulls.some((pr) => error?.startsWith(`#${pr.number} · `)) ? undefined : error,
    },
  ];
  if (pulls.length >= 2) {
    rows.push({
      ...row(
        "Pull requests",
        (cx) => {
          page.expanded = !page.expanded;
          // A following G must see the rows after this explicit fold,
          // even if the next frame has not painted yet.
          page.at = page.selection.reconcile(feedbackRows(panel, page), page.at);
          cx.notify();
        },
        null,
        null,
        "merge-results",
      ),
      collapsed: !page.expanded,
    });
  }
  if (!batch && waiting) {
    rows.push(
      row(
        page.refreshing ? "Checking result…" : "Refresh result",
        (cx) => panel.refreshMerge(page, cx),
        null,
        null,
        "refresh-result",
      ),
    );
  }
  if (page.expanded && pulls.length >= 2) {
    const results = batch ? batchRows(panel, page) : pulls.map((pr) => stackOutcome(page, pr.number));
    for (const [i, result] of results.entries()) {
      const number = pulls[i].number;
      rows.push({
        ...result,
        id: "outcome:" + number,
        action: (cx) => cx.open_url(urlFor(panel.session.review.repo, number)),
      });
    }
  }
  return rows;
}
