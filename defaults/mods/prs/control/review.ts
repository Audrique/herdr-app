import type { AsyncContext } from "gpui-kit";
import type { Detail, Draft } from "../../../types/pulls.js";
import { matches } from "../github/client.js";
import { pullKey } from "../pages/navigation.js";
import { newDraft, rangeAnchor } from "../review/drafts.js";
import { patchRows } from "../review/patch.js";
import { changedFile } from "./show.js";
import type { ShowPanel } from "./show.js";
import type { Args, Target } from "./target.js";
import { positive, revisions, string, verifyRevision } from "./target.js";

export interface ReviewPanel extends ShowPanel {
  readonly sending: Set<string>;
}

function draftById(target: Target, number: number, id: unknown) {
  const key = string(id, "draft ID");
  const entry = target.review.drafts(number).find((note) => note.id === key);
  if (!entry) {
    throw new Error("No such local draft in this session and PR.");
  }
  return entry;
}

export function drafts(target: Target, args: Args) {
  const number = positive(args.number, "PR number");
  const notes = args.id === undefined ? target.review.drafts(number) : [draftById(target, number, args.id)];
  return { ...target.identity, source: "local", number, drafts: notes };
}

async function makeDraft(target: Target, pr: Detail, args: Args) {
  const body = string(args.body, "comment");
  const inline = [args.path, args.page, args.side, args.line, args.start].some((value) => value !== undefined);
  if (args.id !== undefined || args.previous !== undefined) {
    if (inline) {
      throw new Error("Editing a draft keeps its location. Create a new draft to move it.");
    }
    const note = draftById(target, pr.number, args.id);
    if (note.anchor && !matches(note.anchor, pr)) {
      throw new Error("Draft belongs to an older diff.");
    }
    return { ...note, body };
  }
  if (!inline) {
    return newDraft(body);
  }
  const path = string(args.path, "changed file path");
  const page = args.page === undefined ? undefined : positive(args.page, "files page");
  const end = positive(args.line, "line");
  const start = args.start === undefined ? end : positive(args.start, "start line");
  const side = args.side ?? "RIGHT";
  if ((side !== "LEFT" && side !== "RIGHT") || start > end) {
    throw new Error("Choose LEFT or RIGHT and an inclusive line range.");
  }
  const { file } = await changedFile(target, pr, path, page);
  if (!file?.patch) {
    throw new Error("No reviewable patch for this file.");
  }
  const rows = patchRows(pr, file);
  const key = side === "LEFT" ? "oldLine" : "newLine";
  const first = rows.findIndex((row) => row[key] === start);
  const last = rows.findIndex((row) => row[key] === end);
  if (first < 0 || last < first) {
    throw new Error("The requested lines are outside the diff.");
  }
  const anchor = rangeAnchor(rows, first, last);
  if (anchor.side !== side || anchor.line !== end || (anchor.startLine ?? anchor.line) !== start) {
    throw new Error("Select context lines on the RIGHT or include a deletion on the LEFT.");
  }
  return newDraft(body, anchor);
}

function editable(panel: ReviewPanel, target: Target, number: number) {
  const { page, visit, sending } = panel;
  const local = visit?.space.id === target.identity.space && panel.session.checkout?.key === target.review.key;
  if (
    sending.has(pullKey(target.identity.repo, number)) ||
    target.review.drafts(number).some((draft) => sending.has(draft.id)) ||
    (local &&
      page &&
      (panel.typing ||
        page.posting ||
        (page.kind === "list" && page.range) ||
        !["ready", "list", "detail", "files", "diff", "review"].includes(page.kind)))
  ) {
    throw new Error("Finish the current review action first.");
  }
  return local;
}

export async function change(panel: ReviewPanel, target: Target, name: string, args: Args, cx: AsyncContext) {
  const { review, identity } = target;
  const number = positive(args.number, "PR number");
  const result = { ...identity, source: "local", number };
  editable(panel, target, number);
  const pr = name === "prs.link" || name === "prs.draft" ? await target.api.pull(number) : undefined;
  let draft: Draft | undefined;
  if (pr) {
    verifyRevision(args, pr, name === "prs.draft");
    if (name === "prs.draft") {
      draft = await makeDraft(target, pr, args);
    }
  }
  // Recheck local state immediately before the single synchronous update.
  await target.verify();
  const local = editable(panel, target, number);
  if (name === "prs.discard" || (draft && args.id !== undefined)) {
    const current = draftById(target, number, args.id);
    if (typeof args.previous !== "string" || args.previous !== current.body) {
      throw new Error("Local comment changed or previous body missing. Read the draft again.");
    }
    if (name === "prs.discard") {
      review.remove(number, current);
      cx.notify();
      return { ...result, discarded: current.id };
    }
  }
  if (draft && pr) {
    review.save(number, draft);
    cx.notify();
    return { ...result, pr: revisions(pr), draft };
  }
  if (name !== "prs.link" && name !== "prs.unlink") {
    throw new Error("Unsupported review change.");
  }
  const linked = name === "prs.link";
  review.setLinked(number, linked);
  if (local && pr) {
    panel.session.remember(pr);
    panel.session.cache.remember(pr);
    panel.session.folded.delete("session");
  }
  cx.notify();
  return { ...result, linked, pr: pr && revisions(pr) };
}
