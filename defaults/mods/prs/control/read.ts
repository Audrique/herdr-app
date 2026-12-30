import type { Detail, PullRow } from "../../../types/pulls.js";
import type { Visit } from "../checkout.js";
import type { Page } from "../pages/navigation.js";
import type { PullSession } from "../session/pulls.js";
import { focused, panes, shared, spaces, terminals } from "herdr";
import { activeVisit, presented, sameVisit } from "../checkout.js";
import { checkStatus, mergeStatus, withMergeState } from "../github/client.js";
import { fileBatches, FILES_PER_BATCH, FILE_LIMIT } from "../github/files.js";
import { mergeOptions, methodsFor } from "../github/mutations.js";
import { rowId, viewContext } from "../pages/navigation.js";
import { reported } from "../review/drafts.js";
import { selectedRows } from "../shared/input/visual-lines.js";
import type { Args, Target } from "./target.js";
import { candidates, positive, revisions, verifyRevision } from "./target.js";

export interface PullRequests {
  readonly session: PullSession;
  readonly page: Page | null;
  readonly visit?: Visit | null;
  readonly typing?: boolean;
  rows(page: Page): Array<PullRow>;
}

function card(pr: Detail) {
  return {
    ...revisions(pr),
    url: pr.url,
    title: pr.title,
    state: pr.state,
    draft: pr.isDraft,
    source: pr.headRepository?.nameWithOwner,
    branch: pr.headRefName,
    destination: pr.baseRefName,
    stack: pr.stack,
    membershipKnown: pr.stack !== undefined,
    updatedAt: pr.updatedAt,
    mergeable: pr.mergeable,
    mergeState: pr.mergeStateStatus,
  };
}

function selection(panel: PullRequests) {
  const { visit, page } = panel;
  if (!visit || !page || !sameVisit(visit, activeVisit(visit))) {
    return null;
  }
  const rows = panel.rows(page);
  const selected = page.selection.idAt(page.at);
  const item = !page.control && selected ? rows.find((row) => rowId(row) === selected) : undefined;
  const pr = item?.pr ?? page.pr;
  const range = page.kind === "list" && page.range;
  const diff = page.kind === "diff" ? page : undefined;
  return {
    ...viewContext(page, rows),
    space: visit.space.id,
    pane: visit.pane,
    repo: panel.session.checkout?.repo,
    visible: presented(),
    typing: !!panel.typing,
    control: page.control,
    selected: item ? selected : undefined,
    pr: pr && revisions(pr),
    stack: item?.banner?.number ?? pr?.stack?.number,
    file: item?.file?.filename ?? diff?.file?.filename,
    line: diff?.rows[diff.at]?.anchor,
    range: range ? { selected: selectedRows(range), excluded: range.skipped ?? [] } : undefined,
    visual:
      diff?.visual === undefined
        ? undefined
        : { anchor: diff.rows[diff.visual]?.anchor, cursor: diff.rows[diff.at]?.anchor },
    posting: !!page.posting,
    refreshing: !!page.refreshing,
    error: page.error,
  };
}

export function status(panel: PullRequests) {
  const focus = focused();
  const keys = shared("whistle");
  return {
    selected: { space: focus?.space, tab: focus?.tab, pane: focus?.pane },
    mode: keys?.mode,
    field: keys?.field,
    bindings: keys?.navigation,
    view: selection(panel),
    sessions: spaces().map((space) => ({
      space: space.id,
      active: space.active,
      local: !space.machine,
      panes: candidates(space).map(({ pane, tab, terminal, cwd, branch }) => ({
        pane,
        tab,
        terminal,
        cwd: cwd ?? space.folder,
        branch,
      })),
    })),
    commands: [
      "prs.status",
      "prs.list",
      "prs.inspect",
      "prs.open",
      "prs.stack",
      "prs.link",
      "prs.unlink",
      "prs.drafts",
      "prs.draft",
      "prs.discard",
      "prs.preview",
      "prs.confirm",
      "prs.cancel",
      "prs.result",
    ],
  };
}

export function projectedLinks(target: Target, pulls: Array<Detail>) {
  const { identity, review } = target;
  const reports = reported(target.assertCurrent().space, panes(), terminals(), identity.repo);
  return review.rows(pulls, { reports, branch: identity.branch });
}

export async function list(target: Target) {
  const { api, identity } = target;
  const pulls = await api.openPulls();
  const links = projectedLinks(target, pulls);
  const linked = new Set(links.map((link) => link.number));
  return {
    ...identity,
    source: "github",
    open: pulls.map((pr) => ({ ...card(pr), linked: linked.has(pr.number) })),
    linked: links.map(({ number, reason, count, pr }) => ({
      number,
      reason,
      drafts: count,
      open: !!pr,
      url: pr?.url,
    })),
  };
}

export async function inspect(target: Target, args: Args) {
  const { api, identity, review } = target;
  const page = args.page === undefined ? undefined : positive(args.page, "files page");
  const pr = await api.pull(positive(args.number, "PR number"));
  verifyRevision(args, pr);
  const pages = fileBatches(pr.changedFiles);
  if (page && page > pages) {
    throw new Error(`Files page out of range. Available pages: ${pages}.`);
  }
  const [activity, options, files] = await Promise.all([
    api.activity(pr).catch(() => null),
    mergeOptions(api, pr).catch(() => null),
    page ? api.files(pr, page) : undefined,
  ]);
  if (!activity && args.head !== undefined) {
    verifyRevision(args, await api.pull(pr.number));
  }
  const checked = withMergeState(pr, activity);
  const ready = mergeStatus(checked, activity);
  const methods = options && ready.methods !== "none" ? methodsFor(options, ready.methods === "queue") : [];
  return {
    ...identity,
    source: "github",
    pr: card(checked),
    drafts: review.drafts(pr.number).length,
    reviewDecision: activity?.reviewDecision,
    checks: activity
      ? {
          state: activity.checkState,
          total: activity.checkCount,
          items: activity.statusCheckRollup?.map((check) => ({ ...check, result: checkStatus(check) })),
        }
      : null,
    readiness: {
      label: ready.label,
      reason: ready.reason,
      methods,
      rulesKnown: !!options?.viewer && options.queue !== null,
      queue: options?.queue,
      advisory: true,
    },
    changes: {
      total: pr.changedFiles,
      pages,
      perPage: FILES_PER_BATCH,
      truncated: pr.changedFiles > FILE_LIMIT,
      page,
      files: files?.map(({ filename, status, additions, deletions }) => ({
        path: filename,
        status,
        additions,
        deletions,
      })),
    },
  };
}
