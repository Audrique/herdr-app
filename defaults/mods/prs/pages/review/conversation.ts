import type { PullRow } from "../../../../types/pulls.js";
import type { RowActions } from "../controls.js";
import { row } from "../controls.js";
import type { PageOf } from "../navigation.js";
import { commentRows, prose } from "../text.js";
import { settings } from "herdr";

export function conversationRows(panel: RowActions, page: PageOf<"conversation">): Array<PullRow> {
  return [
    ...(page.groups ?? []).flatMap((group, i) => [
      ...(group[0].path ? [{ heading: `${group[0].path}:${group[0].line ?? "outdated"}`, id: `thread:${i}` }] : []),
      ...(page.code && i === 0
        ? [{ id: "line", code: page.code, mono: settings().font_family ?? "JetBrains Mono" }]
        : []),
      ...group.flatMap((c, j) =>
        commentRows(`comment:${i}:${j}`, c.user?.login, c.created_at.slice(0, 10), c.body, j > 0),
      ),
    ]),
    ...(!page.groups?.length
      ? [prose(page.groups ? "No comments yet." : "Comments unavailable. Refresh PR to retry.")]
      : []),
    ...(page.groups && !page.anchor ? [prose("Up to 100 general and 100 inline comments.")] : []),
    row(page.anchor ? "New comment on this line" : "Write a comment", (cx) => panel.edit(page.pr, cx, page.anchor)),
  ];
}
