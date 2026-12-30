import type { AsyncContext } from "gpui-kit";
import type { Detail } from "../../../types/pulls.js";
import { focused, run, shared } from "herdr";
import { activeVisit, presented, sameVisit } from "../checkout.js";
import type { Visit } from "../checkout.js";
import type { ChangeNavigator } from "../pages/changes/navigation.js";
import { fileBatches, FILE_LIMIT } from "../github/files.js";
import { changesPage } from "../pages/changes/navigation.js";
import { preparePage } from "../pages/navigation.js";
import type { Page } from "../pages/navigation.js";
import { readOverview } from "../pages/pulls/read.js";
import type { PullRequests } from "./read.js";
import type { Args, Target } from "./target.js";
import { candidates, positive, revisions, string, verifyRevision } from "./target.js";

export interface ShowPanel extends PullRequests {
  readonly changes: Pick<ChangeNavigator, "openFile">;
  readonly nav: { select(): void };
  reset(visit: Visit): void;
  tick(cx: AsyncContext): void;
  show(page: Page, cx: AsyncContext): void;
}

function destination(args: Args) {
  const view = args.view ?? "overview";
  if (view !== "overview" && view !== "file" && view !== "changes") {
    throw new Error("Expected overview, changes or file.");
  }
  if ((args.page !== undefined && view === "overview") || (args.path !== undefined && view !== "file")) {
    throw new Error("Pass page for changes or file, and path only for file.");
  }
  return {
    view,
    number: positive(args.number, "PR number"),
    path: view === "file" ? string(args.path, "changed file path") : undefined,
    page: args.page === undefined ? undefined : positive(args.page, "files page"),
  };
}

type Destination = ReturnType<typeof destination>;

function matching(page: Page | null, pr: Detail, want: Destination) {
  if (
    page?.pr?.url !== pr.url ||
    page.pr.headRefOid !== pr.headRefOid ||
    page.pr.baseRefOid !== pr.baseRefOid ||
    page.loading ||
    page.error
  ) {
    return false;
  }
  switch (want.view) {
    case "overview":
      return page.kind === "detail";
    case "changes":
      return page.kind === "files" && page.n === (want.page ?? 1);
    default:
      return page.kind === "diff" && (!want.page || page.parent.n === want.page) && page.file.filename === want.path;
  }
}

export async function changedFile(target: Target, pr: Detail, path?: string, page?: number) {
  const pages = fileBatches(pr.changedFiles);
  if (page && page > pages) {
    throw new Error(`Files page out of range. Available pages: ${pages}.`);
  }
  for (let n = page ?? 1; n <= (page ?? pages); n++) {
    const files = await target.api.files(pr, n);
    const file = files.find((item) => item.filename === path);
    if (!path || file) {
      return { n, files, file };
    }
  }
  if (!path) {
    return { n: 1, files: [], file: undefined };
  }
  throw new Error(
    pr.changedFiles > FILE_LIMIT ? "File missing from GitHub’s first 3,000 files." : "Changed file not found.",
  );
}

// Showing is explicit. Never displace an editor, confirmation, visual
// selection or active submission, even if it appeared during the read.
function checkPanel(panel: PullRequests) {
  const page = panel.page;
  if (!presented()) {
    throw new Error("Desktop is hidden. Show the window first.");
  }
  if (
    shared("whistle")?.utilityInput ||
    panel.typing ||
    page?.posting ||
    (page && !["ready", "list", "detail", "files", "diff"].includes(page.kind)) ||
    (page?.kind === "list" && page.range) ||
    (page?.kind === "diff" && (page.browsing || page.visual !== undefined))
  ) {
    throw new Error("Finish the current utility interaction before opening a PR.");
  }
}

async function reveal(panel: ShowPanel, target: Target, cx: AsyncContext) {
  const { space, pane } = target.identity;
  const tab = candidates(target.assertCurrent().space).find((candidate) => candidate.pane === pane)?.tab;
  if (!tab) {
    throw new Error("The requested pane has closed.");
  }
  const wait = async (test: () => boolean) => {
    const until = Date.now() + 5000;
    while (!test()) {
      if (Date.now() >= until) {
        throw new Error("Desktop could not show the requested session and PR panel.");
      }
      await cx.sleep(30);
      target.assertCurrent();
      checkPanel(panel);
    }
  };
  if (focused()?.space !== space) {
    run("space.select", { id: space });
    await wait(() => focused()?.space === space);
  }
  if (focused()?.tab !== tab) {
    run("tab.select", { id: tab });
    await wait(() => focused()?.tab === tab);
  }
  if (focused()?.pane !== pane || focused()?.shown) {
    run("pane.focus", { pane });
    await wait(() => focused()?.pane === pane && !focused()?.shown);
  }
  if (!activeVisit()) {
    run("layout.select", { stack: "panel-body", child: "prs" });
    run("layout.show", { id: "panel" });
    await wait(() => sameVisit(activeVisit(), target.visit));
  }
  const visit = activeVisit();
  if (!visit || !sameVisit(target.visit, visit)) {
    throw new Error("The focused checkout changed.");
  }
  if (
    !sameVisit(panel.visit, visit) ||
    (panel.session.checkout && panel.session.checkout.repo !== target.identity.repo)
  ) {
    panel.reset(visit);
  }
  if (panel.page?.kind === "ready") {
    panel.tick(cx);
  }
  await wait(() => (!!panel.session.checkout && !panel.page?.loading) || !!panel.page?.error);
  if (!sameVisit(panel.visit, visit) || panel.session.checkout?.repo !== target.identity.repo) {
    throw new Error(panel.page?.error ?? "The active checkout changed.");
  }
}

export async function open(panel: ShowPanel, target: Target, args: Args, cx: AsyncContext) {
  const want = destination(args);
  checkPanel(panel);
  const pr = await target.api.pull(want.number);
  verifyRevision(args, pr);
  const result = { ...target.identity, pr: revisions(pr), view: want.view, path: want.path };
  if (
    sameVisit(activeVisit(target.visit), target.visit) &&
    sameVisit(panel.visit, target.visit) &&
    matching(panel.page, pr, want)
  ) {
    return { ...result, changed: false };
  }
  // Resolve the complete target before changing the person's session.
  const batch = want.view === "overview" ? undefined : await changedFile(target, pr, want.path, want.page);
  const detail = await readOverview(pr, target.api);
  verifyRevision(revisions(pr), await target.api.pull(pr.number), true);
  await target.verify();
  checkPanel(panel);
  await reveal(panel, target, cx);
  await target.verify();
  checkPanel(panel);
  if (!sameVisit(activeVisit(), target.visit) || !sameVisit(panel.visit, target.visit)) {
    throw new Error("The session changed while opening a PR.");
  }
  let parent = panel.page;
  while (parent && parent.kind !== "list") {
    parent = parent.parent ?? null;
  }
  if (!parent) {
    throw new Error("The PR list is no longer available.");
  }
  panel.session.remember(detail.pr);
  panel.session.cache.remember(detail.pr);
  const overview = preparePage({ kind: "detail", title: `#${pr.number}`, parent, at: 1, ...detail });
  if (batch) {
    const files = changesPage(detail.pr, batch.n, overview, overview);
    files.files = batch.files;
    if (batch.file) {
      panel.changes.openFile(files, batch.file, cx);
    } else {
      panel.show(files, cx);
    }
  } else {
    panel.show(overview, cx);
  }
  panel.nav.select();
  return { ...result, changed: true, page: batch?.n };
}
