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
    ...(n > 1 ? [row("Previous files", (cx) => panel.files(pr, n - 1, cx))] : []),
    ...page.files.map((file) => ({
      file,
      ...row(
        file.filename,
        (cx) => panel.diff(page, file, cx),
        file.patch ? (file.previous_filename ?? file.status) : "No patch provided · binary or too large",
        null,
        `file:${file.filename}`,
      ),
    })),
    ...(n * 100 < Math.min(pr.changedFiles, 3000) ? [row("More files", (cx) => panel.files(pr, n + 1, cx))] : []),
    ...(pr.changedFiles > 3000 ? [prose("GitHub returns up to 3,000 files.")] : []),
    ...(!page.files.length ? [prose("No changed files.")] : []),
  ];
}
