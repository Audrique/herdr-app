import type { knownAgents } from "herdr";
import type { Shared } from "../../../frontend.js";
import type { Detail, FileChange, Comment, Anchor, Draft, Activity, Timeline, PullRow } from "../../../types/pulls.js";
import type { BatchMethod, BatchPlan, MergeOptions, PullAction } from "../github/mutations.js";
import type { MergeResult } from "../github/receipts.js";
import type { Recipient } from "../review/delivery.js";
import type { PatchLine } from "../review/patch.js";
import type { FileBrowser } from "./changes/browser.js";
import type { VisualSelection } from "../shared/input/visual-lines.js";
import type { FocusTarget } from "../shared/input/focus.js";
import { ListSelection } from "../shared/input/selection.js";
import { fileBatches } from "../github/files.js";
import { visualLines, selectedRows } from "../shared/input/visual-lines.js";

export const pullKey = (repo: string, number: number) => `pull:${repo.toLowerCase()}:${number}`;

export function publicationKeys(page: PageOf<"confirm" | "deliver" | "batch" | "confirm-action">, repo: string) {
  if (page.kind === "confirm") {
    return [pullKey(repo, page.pr.number), page.draft.id];
  }
  if (page.kind === "deliver") {
    return [pullKey(repo, page.pr.number), ...page.drafts.map((draft) => draft.id)];
  }
  const pulls = page.kind === "batch" ? (page.plan?.pulls ?? []) : page.operation.layers;
  const options =
    page.kind === "batch" ? page.plan?.options : page.operation.kind === "merge" ? page.operation.options : undefined;
  const keys = pulls.map((pr) => pullKey(repo, pr.number));
  if (options) {
    keys.push(`settings:${options.policy.id}`);
  }
  return keys;
}

export const rowId = (item: PullRow) => item.id ?? (item.heading ? `heading:${item.heading}` : `text:${item.text}`);

export type PageControl =
  | "back"
  | "review"
  | "refresh"
  | "close"
  | "stack-action"
  | "view-stack"
  | "summary"
  | "conversation"
  | "files";
export type PageTarget = FocusTarget & { control?: PageControl };

// Project lightweight logical positions alongside the painted IDs. Never
// retain callbacks or assume a virtual row is mounted.
export class PageSelection extends ListSelection<PullRow> {
  targets: Array<PageTarget> = [];
  readonly stacks = new Map<number, { member: number; stack: NonNullable<Detail["stack"]> }>();
  summary = false;
  private readonly kind: Page["kind"];

  constructor(kind: Page["kind"]) {
    super(rowId);
    this.kind = kind;
  }

  override reconcile(rows: Array<PullRow>, at: number) {
    const initial = this.count === undefined;
    const index = super.reconcile(rows, at);
    this.targets = [];
    this.stacks.clear();
    this.summary = !!rows[1]?.tabs && !!rows[0].action;
    for (const [row, item] of rows.entries()) {
      if (this.kind === "list" && item.pr?.stack && item.position && !item.proposed) {
        this.stacks.set(row, { member: item.pr.number, stack: item.pr.stack });
      }
      if (item.tabs || (row === 0 && rows[1]?.tabs)) {
        continue;
      }
      const content = !!(item.number || item.file || item.post || (this.kind === "stack" && item.map && item.pr));
      if (item.action || content || item.markdown || item.status) {
        this.targets.push({ id: rowId(item), region: "body", row, start: 0, role: content ? "content" : "control" });
      }
    }
    if (this.targets.some((target) => target.row === index)) {
      return index;
    }
    // A vanished or disabled choice must never arm its replacement.
    if (!initial) {
      return -1;
    }
    return (this.targets.find((target) => target.role === "content") ?? this.targets[0])?.row ?? -1;
  }
}

export type PageUpdate = Promise<void | Partial<NewPage>>;
export type Agent = Pick<Awaited<ReturnType<typeof knownAgents>>[number], "name" | "key" | "run">;

interface PageState {
  title?: string;
  parent?: Page | null;
  at?: number;
  selection?: PageSelection;
  pr?: Detail;
  error?: string | null;
  note?: string;
  warning?: boolean;
  loading?: boolean;
  refreshing?: boolean;
  recent?: boolean;
  posting?: boolean;
  actionTitle?: string;
  expanded?: boolean;
  reports?: string;
  nextRefresh?: number;
  working?: boolean;
  control?: PageControl;
  column?: number;
  regions?: Map<string, string>;
  measuredFrom?: number;
  resume?: { key: string; offset: number };
  groups?: Array<Array<Comment>> | null;
  anchor?: Anchor;
  positions?: Map<string, ReadingPosition>;
  visual?: number;
  cardSizes?: Array<number>;
}
export type NewPage = PageState &
  (
    | { kind: "ready" }
    | { kind: "list"; range?: VisualSelection<"pull"> & { cards: Array<Detail> } }
    | {
        kind: "batch";
        plan?: BatchPlan;
        method?: BatchMethod;
        done: number;
        result?: string;
        stopped?: { status: "Failed" | "Pending" | "Merged"; message: string };
      }
    | { kind: "link"; parent: PageOf<"list"> }
    | {
        kind: "detail";
        filesRequested?: boolean;
        activity?: Activity | null;
        timeline?: Timeline | null;
        showChecks?: boolean;
        hideStack?: boolean;
        loadingOlder?: boolean;
        historyError?: string;
        previousCursors?: Set<string>;
      }
    | { kind: "stack"; member: number; key: string; current?: number; navigator?: boolean }
    | {
        kind: "merge";
        stackHeading?: "session" | "repository";
        requiredLinks?: Array<number>;
        layers: Array<Detail>;
        options?: MergeOptions;
        queueOnly?: boolean;
        reason?: string;
      }
    | { kind: "confirm-action"; operation: PullAction; editMessage?: boolean; result?: MergeResult }
    | { kind: "conversation"; pr: Detail; anchor?: Anchor; code?: string }
    | { kind: "files"; parent: Page; pr: Detail; n: number; files: Array<FileChange> }
    | {
        kind: "diff";
        pr: Detail;
        file: FileChange;
        parent: PageOf<"files">;
        fromReview?: PageOf<"review">;
        rows: Array<PatchLine>;
        hunks: Array<number>;
        digits: number;
        columns: number;
        pan: number;
        top?: number;
        browsing?: FileBrowser;
        revealFile?: boolean;
      }
    | { kind: "edit"; parent: Page; pr: Detail; draft: Draft; range?: ReturnType<typeof visualLines> }
    | { kind: "confirm"; pr: Detail; draft: Draft; parent: PageOf<"edit"> }
    | { kind: "agents"; pr: Detail; drafts: Array<Draft>; agents: Array<Agent> }
    | { kind: "review"; pr: Detail }
    | { kind: "deliver"; pr: Detail; drafts: Array<Draft>; target: Recipient | null; parent: PageOf<"review"> }
  );
type ReadingPosition = { at: number; top: number; pan: number };
export type Page = NewPage & { at: number; selection: PageSelection };
export type PageOf<K extends NewPage["kind"]> = Page & { kind: K };

// Requests capture the page by identity. Mounting or revisiting it must
// preserve both the object and any selection that has already been painted.
export function preparePage<T extends NewPage>(page: T) {
  return Object.assign(page, { at: page.at ?? 0, selection: page.selection ?? new PageSelection(page.kind) });
}

export const previousPage = (page: Page) => (page.kind === "diff" && page.fromReview) || page.parent;
export function backLabel(parent: Page) {
  switch (parent.kind) {
    case "list":
      return "PRs";
    case "detail":
      return parent.title ?? "Conversation";
    case "files":
      return "Files";
    case "diff":
      return "Diff";
    case "stack":
      return "Stack";
    case "edit":
      return "Draft";
    case "review":
      return "Review";
    case "conversation":
      return "Comments";
    default:
      return "Back";
  }
}

export function pageStatus(page: Page) {
  if (page.posting) {
    return "progress";
  }
  if (page.loading || page.kind === "ready") {
    return "loading";
  }
  if (page.error && page.kind !== "edit" && page.kind !== "link") {
    return page.parent ? "return" : "retry";
  }
}

export function reviewable(page?: Page | null) {
  return page?.pr &&
    !page.error &&
    !page.loading &&
    !page.posting &&
    ["detail", "files", "diff", "conversation", "edit"].includes(page.kind)
    ? page.pr
    : undefined;
}

// Only list-initiated merges float over the list. Keep the existing
// Conversation, stack and close flows, including their back targets.
export function mergeParent(page: NewPage) {
  if (page.kind === "batch" && page.method !== "close") {
    const parent = page.method ? page.parent?.parent : page.parent;
    return parent?.kind === "list" ? parent : undefined;
  }
  const menu = page.kind === "confirm-action" ? page.parent : page;
  return menu?.kind === "merge" && menu.parent?.kind === "list" ? menu.parent : undefined;
}

export function commentButtons(page: Page) {
  return page.kind === "edit" && page.parent?.kind === "diff";
}

export function viewContext(page: Page, rows: Array<PullRow> = []): Shared["nix-whistle.pr-view"] {
  const view = pageCommands(page, rows);
  if (mergeParent(page)) {
    view.popup = true;
  }
  if (page.control) {
    view.row =
      page.control === "back"
        ? "back"
        : page.control === "summary"
          ? "summary"
          : page.control === "conversation" || page.control === "files"
            ? "tabs"
            : "toolbar";
  } else if (page.at < 0) {
    view.row = "missing";
  } else if (commentButtons(page)) {
    view.row = "buttons";
  }
  return view;
}

function pageCommands(page: Page, rows: Array<PullRow>): Shared["nix-whistle.pr-view"] {
  const action = pageStatus(page);
  if (action) {
    return { page: page.kind, action, lines: 0 };
  }
  if (page.kind === "detail" && rows.some((row) => row.id === "merge-options")) {
    return { page: page.kind, lines: 0, action: "merge" };
  }
  if (page.kind === "stack") {
    const action = rows.at(-1)?.id;
    if (action === "extend-stack" || action === "create-stack") {
      return { page: "stack", lines: 0, action: action === "extend-stack" ? "extend" : "create" };
    }
  }
  if (page.kind === "list") {
    if (page.range) {
      return { page: "list", lines: 0, pulls: selectedRows(page.range).length };
    }
    const selected = rows[page.at];
    if (!page.control && (selected?.pr?.state === "OPEN" || (selected?.banner?.number && !selected.banner.proposed))) {
      return { page: "list", lines: 0, action: "merge" };
    }
  }
  if (page.kind === "batch" && page.plan) {
    return {
      page: "batch",
      lines: 0,
      action: page.result ? "result" : page.method ? "confirm" : "methods",
    };
  }
  if (page.kind === "files") {
    const selected = rows[page.at];
    const row = selected?.file ? "file" : "heading";
    return { page: "files", lines: 0, row };
  }
  if (page.kind === "confirm-action" && page.result) {
    return { page: page.kind, lines: 0, action: "result" };
  }
  if (page.kind === "confirm-action" && rows[page.at]?.commitField) {
    return { page: page.kind, lines: 0, row: "commit" };
  }
  if (page.kind !== "diff") {
    return { page: page.kind, lines: 0 };
  }
  if (page.browsing !== undefined) {
    return fileBatches(page.pr.changedFiles) > 1
      ? { page: "browse", lines: 0, action: "batches" }
      : { page: "browse", lines: 0 };
  }
  let lines = 0;
  if (page.visual !== undefined) {
    const { from, to } = visualLines(page.visual, page.at);
    for (let i = from; i <= to; i++) {
      if (page.rows[i].anchor) {
        lines++;
      }
    }
  }
  const selected = page.rows[page.at];
  const row = selected?.threads ? "thread" : !selected?.anchor ? "heading" : undefined;
  // The host serializes explicit undefined values as null. Omit absent
  // fields so the next render can compare the saved state directly.
  const view = { page: "diff", lines, hunks: page.hunks.length > 1 };
  return row ? { ...view, row } : view;
}
