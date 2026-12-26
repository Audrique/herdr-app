import type { Detail, Draft, PullRow } from "../../../../types/pulls.js";
import { deliveryHost } from "../../checkout.js";
import { matches } from "../../github/client.js";
import type { Recipient } from "../../review/delivery.js";
import { recipient } from "../../review/delivery.js";
import { location } from "../../review/drafts.js";
import type { RowActions } from "../controls.js";
import { row } from "../controls.js";
import type { PageOf } from "../navigation.js";
import { editHint, paragraphs, prose } from "../text.js";
import type { Context } from "gpui-kit";

export const staleNotes = (pr: Detail, drafts: Array<Draft>) =>
  drafts.some((draft) => draft.anchor && !matches(draft.anchor, pr));

export function reviewRows(panel: RowActions, page: PageOf<"review">): Array<PullRow> {
  const { pr } = page;
  const all = panel.session.review.drafts(pr.number);
  const notes = all.filter((d) => d.body.trim());
  const target = recipient(deliveryHost);
  const stale = (d: Draft) => !!d.anchor && !matches(d.anchor, pr);
  const confirm = (cx: Context, target: Recipient | null) =>
    panel.show(
      {
        kind: "deliver",
        parent: page,
        pr,
        drafts: notes,
        target,
        title: target ? "Send to agent?" : "Publish review?",
      },
      cx,
    );
  const available = !!target && (target.status === "idle" || target.status === "done");
  return [
    row("Write a comment", (cx) => panel.edit(pr, cx), "Saved locally"),
    ...(!notes.length
      ? [prose("No comments ready. Open a file and select a line to draft a comment.")]
      : notes.some(stale)
        ? [prose("Older diff. Recheck or discard outdated notes to send this review.")]
        : [
            { heading: "Send all", tag: `${notes.length} local` },
            row("New agent…", (cx) => panel.agents(pr, notes, cx), "Address every comment in a new tab"),
            row(
              target ? `Send to ${target.name}…` : "Agent beside this review",
              available ? (cx) => confirm(cx, target) : null,
              target
                ? `${target.address} · ${available ? (target.cwd ?? "Current tab") : "Wait until idle"}`
                : "No visible agent in this tab",
              null,
              `recipient:${JSON.stringify(target)}`,
            ),
            row("Post to GitHub…", (cx) => confirm(cx, null), `One review on #${pr.number}`),
          ]),
    ...(all.length ? [{ heading: "Local comments", tag: String(all.length) }] : []),
    ...all.flatMap((d) => {
      const { anchor } = d;
      return [
        row(
          location(d.anchor),
          (cx) => panel.edit(pr, cx, null, d),
          null,
          stale(d) ? "Outdated" : "Edit",
          `edit:${d.id}`,
        ),
        ...paragraphs(d.body, `draft:${d.id}`),
        ...(anchor && !stale(d)
          ? [row("Show in diff", (cx) => panel.changes.showComment(page, anchor, cx), null, null, `jump:${d.id}`)]
          : []),
      ];
    }),
  ];
}

export function editorRows(panel: RowActions, page: PageOf<"edit">): Array<PullRow> {
  const { pr, draft } = page;

  const stale = draft.anchor && !matches(draft.anchor, pr);

  return [
    row("Done", (cx) => panel.back(cx), page.error ? "Not saved" : editHint("Auto-saved locally")),
    ...(stale
      ? [prose("Older diff · review this line again before posting.")]
      : draft.body.trim() && !page.error
        ? [
            row("Post to GitHub…", (cx) =>
              panel.show({ kind: "confirm", title: "Publish comment?", parent: page, pr, draft: { ...draft } }, cx),
            ),
          ]
        : []),
    ...(draft.body
      ? [
          row("Discard draft", (cx) => {
            panel.session.review.save(pr.number, { ...draft, body: "" });
            page.error = null;
            panel.back(cx);
          }),
        ]
      : []),
  ];
}

export function confirmDraftRows(panel: RowActions, page: PageOf<"confirm">): Array<PullRow> {
  const { pr, draft } = page;

  return [
    row("Cancel", (cx) => panel.back(cx)),
    row(`Post to #${pr.number}`, (cx) => panel.post(page, cx), location(draft.anchor)),
    prose(draft.body),
  ];
}
