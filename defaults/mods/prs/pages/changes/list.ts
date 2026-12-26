import { fileBatches, FILE_LIMIT } from "../../github/files.js";
import type { PullRow } from "../../../../types/pulls.js";
import type { RowActions } from "../controls.js";
import { row, tabRow } from "../controls.js";
import type { PageOf } from "../navigation.js";
import { prose } from "../text.js";

export function fileRows(panel: RowActions, page: PageOf<"files">): Array<PullRow> {
  const { pr, n } = page;

  return [
    { id: "summary", pr, compact: panel.short },
    tabRow(panel, page),
    ...(n > 1 ? [row("Previous files", (cx) => panel.changes.showBatch(pr, n - 1, cx))] : []),
    ...page.files.map((file) => ({
      file,
      ...row(
        file.filename,
        (cx) => panel.changes.openFile(page, file, cx),
        file.patch ? (file.previous_filename ?? file.status) : "No patch provided · binary or too large",
        null,
        `file:${file.filename}`,
      ),
    })),
    ...(n < fileBatches(pr.changedFiles) ? [row("More files", (cx) => panel.changes.showBatch(pr, n + 1, cx))] : []),
    ...(pr.changedFiles > FILE_LIMIT ? [prose("GitHub returns up to 3,000 files.")] : []),
    ...(!page.files.length ? [prose("No changed files.")] : []),
  ];
}
