import type { Comment, Post, PullRow } from "../../../../types/pulls.js";
import type { RowActions } from "../controls.js";
import { row } from "../controls.js";
import type { PageOf } from "../navigation.js";
import { prose } from "../text.js";

function threadRows(group: Array<Comment>, code?: string): Array<PullRow> {
  const first = group[0];
  const anchor = first.path && `${first.path}:${first.line ?? "outdated"}`;
  return [
    ...(anchor ? [{ thread: anchor, id: `thread:${first.id}` }] : []),
    ...(code ? [{ id: `code:${first.id}`, code }] : []),
    ...group.map((comment) => ({
      id: `inline:${comment.id}`,
      post: {
        id: `inline:${comment.id}`,
        author: comment.user,
        body: comment.body,
        createdAt: comment.created_at,
      },
      reply: !!comment.in_reply_to_id,
    })),
  ];
}

const activityRow = (post: Post): PullRow => ({ id: `post:${post.id}`, post });

export function discussion(panel: RowActions, page: PageOf<"detail">): Array<PullRow> {
  const { groups, timeline } = page;
  // Keep each thread intact at the time its root was posted. Its replies
  // retain the same REST anchors used by Files changed.
  const entries = [
    ...(timeline?.items ?? []).map((post) => ({ at: Date.parse(post.createdAt), rows: [activityRow(post)] })),
    ...(groups ?? []).map((group) => ({ at: Date.parse(group[0].created_at), rows: threadRows(group) })),
  ];
  const inlineCount = groups?.reduce((sum, group) => sum + group.length, 0) ?? 0;
  return [
    ...(timeline?.before
      ? [
          row(
            page.loadingOlder ? "Loading earlier activity…" : "Load earlier activity",
            page.loadingOlder ? null : (cx) => panel.older(page, cx),
            page.historyError,
            null,
            "older",
          ),
        ]
      : []),
    ...(timeline === null ? [prose("Comments and reviews unavailable. Refresh to retry.")] : []),
    ...(groups === null ? [prose("Inline comments unavailable. Refresh to retry.")] : []),
    ...(inlineCount >= 100 ? [prose("Showing the latest 100 inline comments. Earlier replies may be missing.")] : []),
    ...entries.sort((a, b) => a.at - b.at).flatMap((entry) => entry.rows),
  ];
}

export function conversationRows(panel: RowActions, page: PageOf<"conversation">): Array<PullRow> {
  return [
    ...(page.groups ?? []).flatMap((group, i) => threadRows(group, i === 0 ? page.code : undefined)),
    ...(!page.groups?.length
      ? [prose(page.groups ? "No comments yet." : "Comments unavailable. Refresh PR to retry.")]
      : []),
    row(page.anchor ? "New comment on this line" : "Write a comment", (cx) => panel.edit(page.pr, cx, page.anchor)),
  ];
}
