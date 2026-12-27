import type { PageReads } from "../../session/cache.js";
import type { PullSession } from "../../session/pulls.js";
import { rememberTop } from "../cursor.js";
import type { PageOf } from "../navigation.js";
import type { ScrollHandle } from "gpui-base";
import type { Context } from "gpui-kit";

export async function readPull(number: number, api: PageReads, session: PullSession, active: () => boolean) {
  const pr = await api.pull(number);
  if (!active()) {
    return;
  }
  session.remember(pr);
  // A token that cannot access checks can still read the discussion.
  const [activity, timeline, groups] = await Promise.all([
    api.activity(pr).catch(() => null),
    api.timeline(pr).catch(() => null),
    api.inline(pr).catch(() => null),
  ]);
  if (!active()) {
    return;
  }
  // GitHub may finish computing mergeability after the initial REST read.
  if (
    activity?.mergeable &&
    activity.mergeable !== "UNKNOWN" &&
    (pr.mergeable !== activity.mergeable ||
      (activity.mergeStateStatus && pr.mergeStateStatus !== activity.mergeStateStatus))
  ) {
    const checked = {
      ...pr,
      mergeable: activity.mergeable,
      mergeStateStatus: activity.mergeStateStatus ?? pr.mergeStateStatus,
    };
    session.remember(checked);
    session.cache.remember(checked);
    return { pr: checked, activity, timeline, groups };
  }
  return { pr, activity, timeline, groups };
}

type DetailPage = PageOf<"detail">;

interface HistoryHost {
  readonly scroll: ScrollHandle;
  current(page: DetailPage): boolean;
  reviewReads(page: DetailPage): PageReads;
}

export function loadOlder(panel: HistoryHost, page: DetailPage, cx: Context) {
  const { timeline, pr } = page;
  const before = timeline?.before;
  if (!before || !timeline || !pr || page.loadingOlder || !panel.current(page)) {
    return;
  }
  page.loadingOlder = true;
  page.historyError = undefined;
  cx.notify();
  cx.spawn(async (task) => {
    try {
      const earlier = await panel.reviewReads(page).timeline(pr, before);
      if (!panel.current(page) || page.timeline !== timeline) {
        return;
      }
      const seen = (page.previousCursors ??= new Set());
      if (earlier.before && (earlier.before === before || seen.has(earlier.before))) {
        page.historyError = "GitHub repeated a history page. Refresh to retry.";
        return;
      }
      seen.add(before);
      const known = new Set(timeline.items.map((post) => post.id));
      const added = earlier.items.filter((post) => !known.has(post.id));
      const loader = page.selection.indexOf("older");
      if (loader >= 0 && loader === page.at && !earlier.before) {
        // The last page replaces the focused button at this index.
        page.selection.resetList();
      } else {
        rememberTop(page, panel.scroll, true);
      }
      page.timeline = { items: [...added, ...timeline.items], before: earlier.before };
    } catch {
      page.historyError = "Earlier activity unavailable. Try again.";
    } finally {
      page.loadingOlder = false;
      if (panel.current(page)) {
        task.notify();
      }
    }
  });
}
