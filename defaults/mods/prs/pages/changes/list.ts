import { fileBatches, FILE_LIMIT } from "../../github/files.js";
import type { PullRow } from "../../../../types/pulls.js";
import type { RowActions } from "../controls.js";
import { row, tabRow } from "../controls.js";
import type { PageOf } from "../navigation.js";
import { nativeStack, stackBanner } from "../pulls/stack.js";
import { prose } from "../text.js";

export function fileRows(panel: RowActions, page: PageOf<"files">): Array<PullRow> {
  const { pr, n } = page;
  const review = panel.session.checkout;
  const stack =
    pr.stack &&
    review &&
    nativeStack(
      pr,
      review.rows(panel.session.pulls).flatMap(({ pr }) => (pr ? [pr] : [])),
      panel.session,
    );
  const comments = new Map<string, number>();
  for (const group of page.parent.groups ?? []) {
    const path = group[0]?.path;
    if (path) {
      comments.set(path, (comments.get(path) ?? 0) + group.length);
    }
  }
  const drafts = new Map<string, number>();
  for (const { anchor } of review?.drafts(pr.number) ?? []) {
    if (anchor) {
      drafts.set(anchor.path, (drafts.get(anchor.path) ?? 0) + 1);
    }
  }
  const discussion = (path: string) => {
    const count = comments.get(path) ?? 0;
    const local = drafts.get(path) ?? 0;
    return [count && `${count} comment${count === 1 ? "" : "s"}`, local && `${local} draft${local === 1 ? "" : "s"}`]
      .filter(Boolean)
      .join(" · ");
  };

  return [
    {
      id: "summary",
      pr,
      compact: panel.short,
      action: stack ? stackBanner(panel, stack, pr.number).action : undefined,
    },
    tabRow(panel, page),
    ...(n > 1 ? [row("Previous files", (cx) => panel.changes.showBatch(pr, n - 1, cx))] : []),
    ...page.files.map((file) => ({
      file,
      ...row(
        file.filename,
        (cx) => panel.changes.openFile(page, file, cx),
        [discussion(file.filename), file.previous_filename, !file.patch && "Binary or too large"]
          .filter(Boolean)
          .join(" · "),
        null,
        `file:${file.filename}`,
      ),
    })),
    ...(n < fileBatches(pr.changedFiles) ? [row("More files", (cx) => panel.changes.showBatch(pr, n + 1, cx))] : []),
    ...(pr.changedFiles > FILE_LIMIT ? [prose("GitHub returns up to 3,000 files.")] : []),
    ...(!page.files.length ? [prose("No changed files.")] : []),
  ];
}
