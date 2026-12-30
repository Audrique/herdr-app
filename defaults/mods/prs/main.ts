import type { Anchor, Detail, Draft, MergeMessage, PullRow } from "../../types/pulls.js";
import type { PageReads } from "./session/cache.js";
import { activeVisit, deliveryHost, presented, sameVisit } from "./checkout.js";
import { Requests } from "./control/requests.js";
import { github, linkNumber } from "./github/client.js";
import { refreshOutcome } from "./github/receipts.js";
import { sameScope } from "./github/responses.js";
import { rebaseStack } from "./github/rebase.js";
import type { PullAction } from "./github/mutations.js";
import { mergeMethods, publishAction, publishBatch, suggestedMessage } from "./github/mutations.js";
import type { Request } from "./pages/controls.js";
import { loadOlder, readPull } from "./pages/pulls/read.js";
import { stackBanner, stackMap } from "./pages/pulls/stack.js";
import {
  canRefresh,
  listPosition,
  moveCursor,
  pageTargets,
  reconcileCursor,
  rememberTop,
  scrollPost,
  selectedStack,
  stackAction,
} from "./pages/cursor.js";
import { pageRows } from "./pages/rows.js";
import { affectedPulls } from "./pages/merge/feedback.js";
import { mergeTitle, resultTitle, progressTitle } from "./pages/merge/confirmation.js";
import { prepareBatch } from "./pages/merge/batch.js";
import type { Agent, NewPage, Page, PageOf, PageUpdate, PageControl } from "./pages/navigation.js";
import {
  mergeParent,
  preparePage,
  previousPage,
  publicationKeys,
  reviewable,
  rowId,
  viewContext,
} from "./pages/navigation.js";
import { ChangeNavigator } from "./pages/changes/navigation.js";
import { listRows, updateList } from "./pages/pulls/list.js";
import { rangeCards, selectPulls } from "./pages/pulls/selection.js";
import { staleNotes } from "./pages/review/drafts.js";
import { patchHeight, patchMetrics } from "./render/diff/geometry.js";
import { renderPanel } from "./render/panel.js";
import { recipient, sendNotes } from "./review/delivery.js";
import type { Review } from "./review/drafts.js";
import { handoff, newDraft, rangeAnchor, reported, trackedBy } from "./review/drafts.js";
import { otherLinks } from "./session/links.js";
import { PullSession } from "./session/pulls.js";
import type { Visit } from "./session/pulls.js";
import { Utility } from "./shared/desktop/utility.js";
import { rowMotion } from "./shared/input/focus.js";
import { visualLines } from "./shared/input/visual-lines.js";
import { InputState, ScrollHandle, TextareaState, VirtualListScrollHandle } from "gpui-base";
import type { AsyncContext, Context } from "gpui-kit";
import { View } from "gpui-kit";
import { checking, exec, knownAgents, panes, run, setShared, shared, spaces, terminals, theme } from "herdr";

function failureReason(error: unknown) {
  return (error instanceof Error ? error.message : String(error)).trim() || "GitHub did not confirm the action.";
}

export default class PullRequests extends View {
  readonly session = new PullSession();
  readonly requests = new Requests(this);
  readonly changes = new ChangeNavigator(this);

  declare nav: Utility;

  readonly sending = new Set<string>();

  page: Page | null = null;

  declare typing?: boolean;

  declare scroll: ScrollHandle;
  declare popupScroll: ScrollHandle;

  declare cards: VirtualListScrollHandle;
  private declare stackCards: VirtualListScrollHandle;

  declare lines: VirtualListScrollHandle;

  declare fileScroll: VirtualListScrollHandle;

  declare patchWidth?: number;

  declare input: TextareaState;

  declare commitTitle: InputState;
  declare commitBody: TextareaState;
  private commitField: keyof MergeMessage = "title";

  declare linkInput: InputState;

  declare fileInput: InputState;

  declare visit?: Visit | null;
  private returning?: { checking: boolean };

  declare reveal: boolean;

  declare short?: boolean;

  declare narrow?: boolean;

  declare columnWidth?: number;

  init(_props: unknown, cx: AsyncContext) {
    this.nav = new Utility("prs", cx, (key, cx) => this.navigate(key, cx));
    if (!checking()) {
      this.requests.listen(cx);
      cx.timer.every(200, (cx) => this.tick(cx));
    }
    this.scroll = ScrollHandle.new();
    this.popupScroll = ScrollHandle.new();
    this.cards = VirtualListScrollHandle.new();
    this.stackCards = VirtualListScrollHandle.new();
    this.lines = VirtualListScrollHandle.new();
    this.fileScroll = VirtualListScrollHandle.new();
    this.input = TextareaState.new({ placeholder: "Write a review note…", rows: 4 });
    this.commitTitle = InputState.new({ placeholder: "Commit message" });
    this.commitBody = TextareaState.new({ placeholder: "Add an optional extended description…", rows: 4 });
    this.linkInput = InputState.new({ placeholder: "#42 or a GitHub PR URL" });
    this.fileInput = InputState.new({ placeholder: "Filter paths in this batch" });
    for (const [editor, kind] of [
      [this.input, "edit"],
      [this.commitTitle, "confirm-action"],
      [this.commitBody, "confirm-action"],
      [this.linkInput, "link"],
      [this.fileInput, "diff"],
    ] as const) {
      editor.on("focus", (_e, cx) => {
        if (
          this.page?.kind !== kind ||
          !this.current(this.page) ||
          (this.page.kind === "diff" && !this.page.browsing) ||
          (this.page.kind === "confirm-action" &&
            (this.page.posting || this.page.error || this.page.result || !suggestedMessage(this.page.operation)))
        ) {
          return editor.blur();
        }
        if (kind === "confirm-action") {
          this.page.control = undefined;
          this.commitField = editor === this.commitTitle ? "title" : "body";
          const at = this.page.selection.indexOf(`commit:${this.commitField}`);
          if (at >= 0) {
            this.page.at = at;
            this.reveal = true;
          }
        }
        this.typing = true;
        this.nav.input(true);
        cx.notify();
      });
      editor.on("blur", (_e, cx) => {
        if (this.page?.kind !== kind || (kind === "confirm-action" && this.editor() !== editor)) {
          return;
        }
        this.typing = false;
        this.nav.input(false);
        cx.notify();
      });
    }
    this.commitTitle.on("change", (_e, cx) => {
      const page = this.page;
      if (page?.kind === "confirm-action" && page.warning && this.commitTitle.value().trim()) {
        page.note = undefined;
        page.warning = false;
        cx.notify();
      }
    });
    this.commitTitle.on("submit", () => {
      if (this.page?.kind === "confirm-action" && this.current(this.page) && this.typing) {
        this.focusCommit("body");
      }
    });
    this.fileInput.on("change", (_e, cx) => {
      const page = this.page;
      if (page?.kind !== "diff" || !page.browsing || !this.current(page)) {
        return;
      }
      page.browsing.filter(this.fileInput.value());
      page.revealFile = true;
      cx.notify();
    });
    this.fileInput.on("submit", (_e, cx) => {
      const page = this.page;
      if (page?.kind === "diff" && page.browsing && this.typing) {
        this.changes.browse(page, "pick", cx);
      }
    });
    this.linkInput.on("submit", (_e, cx) => {
      if (this.page?.kind === "link") {
        this.link(this.page, cx);
      }
    });
    this.input.on("change", (_e, cx) => {
      const page = this.page;
      if (page?.kind !== "edit" || !this.current(page)) {
        return;
      }
      page.draft.body = this.input.value();
      try {
        this.session.review.save(page.pr.number, page.draft);
        page.error = null;
      } catch (error) {
        page.error = `Not saved: ${error}`;
      }
      cx.notify();
    });
  }

  // The stack preview has taller rows than the PR list. Keep the list's
  // exact offset while browsing a stack, even when both are virtualized.
  cardScroll(page: Page) {
    return page.kind === "stack" ? this.stackCards : this.cards;
  }

  // A visit owns its requests, even if we leave and return to the same cwd.
  current(page: NewPage | null): this is this & { visit: Visit; page: Page } {
    return !!this.visit && !!page && this.page === page && sameVisit(this.visit, activeVisit(this.visit));
  }

  // Keep reads attached to the original visit. A publication cannot
  // continue its preflight across a visibility or checkout change.
  execFor(page: NewPage) {
    return (...args: Parameters<typeof exec>) => {
      if (!this.current(page)) {
        throw new Error("Review is no longer visible.");
      }
      // Reads belong to the session. Each publication step also requires
      // the focused terminal to be in the checkout the user reviewed.
      if (page.posting && (this.returning || !presented())) {
        throw new Error("Window hidden during confirmation. Review again.");
      }
      if (page.posting && this.visit.key !== activeVisit()?.key) {
        throw new Error("Checkout changed. Return to the reviewed checkout and confirm again.");
      }
      // Another copy of this utility may have unlinked a layer since
      // confirmation, even while the preflight reads were in progress.
      // A repository heading explicitly selects the full GitHub stack,
      // independent of local links. publishAction rechecks every layer.
      if (page.kind === "confirm-action" && (page.operation.layers.length > 1 || page.parent?.kind === "merge")) {
        const required = page.parent?.kind === "merge" ? page.parent.requiredLinks : undefined;
        const linked = new Set(this.session.review.rows(this.session.pulls).map((row) => row.number));
        const members =
          required ?? (page.operation.layers.length > 1 ? page.operation.layers.map((pr) => pr.number) : []);
        if (members.some((number) => !linked.has(number))) {
          throw new Error("Session links changed. Review the stack again.");
        }
      }
      return exec(...args);
    };
  }

  client(page: NewPage) {
    return github(this.execFor(page), this.session.review.repo);
  }

  // Reading a long stack or preparing a rebase can take minutes. Verify
  // the GitHub identity again after those reads, just before publication.
  async checkPublication(page: Page) {
    if (!this.current(page)) {
      throw new Error("Review is no longer visible.");
    }
    const { scope } = this.session;
    if (!scope || !sameScope(scope, await this.client(page).scope())) {
      throw new Error("Cannot verify GitHub account or repository. Refresh the list.");
    }
    await this.session.verifyCheckout(this.visit, this.execFor(page));
  }

  reset(visit: Visit | null | undefined, note?: string) {
    this.returning = undefined;
    this.session.reset(listPosition(this.page, this.cards));
    if (this.typing) {
      this.editor().blur();
    }
    this.visit = visit;
    this.page = visit ? preparePage({ kind: "ready", note }) : null;
    this.reveal = true;
    if (this.typing) {
      this.typing = false;
      this.nav.input(false);
    }
  }

  show(page: NewPage, cx: Context) {
    if (this.page && this.page !== page) {
      rememberTop(this.page, this.scroll);
      if (this.page.kind === "list" && !this.page.resume && page.parent === this.page) {
        const top = listPosition(this.page, this.cards)?.top;
        if (top) {
          this.page.resume = { key: top, offset: 0 };
        }
      }
      if (this.page.kind === "files") {
        this.changes.remember(this.page);
      }
    }
    if (this.page?.kind === "diff" && this.page.file) {
      const current = this.page;
      if (this.typing) {
        this.leaveInput(cx);
      }
      current.visual = undefined;
      current.browsing = undefined;
      current.note = undefined;
      const saved = (current.parent.positions ??= new Map());
      const top = current.top ?? this.lines.offset().y / patchHeight();
      saved.set(current.file.filename, { at: current.at, top, pan: current.pan });
      current.top = top;
    }
    // Leaving even briefly retires a list refresh. Returning from a child
    // must not resume a chain from the previous visit.
    if (this.page?.refreshing && this.page !== page) {
      this.page.refreshing = false;
      this.page.nextRefresh = 0;
    }
    this.page = preparePage(page);
    if (!page.refreshing) {
      this.reveal = true;
    }
    if (page.kind === "edit") {
      this.input.set_value(page.draft.body);
    }
    cx.notify();
  }

  load(page: NewPage, cx: Context, request: Request) {
    this.schedule(page, cx, (task) => request(this.client(page), task));
  }

  reviewReads(page: NewPage, active = () => this.current(page)) {
    return this.session.cache.forPage(this.client(page), active);
  }

  loadReview(
    page: NewPage & { kind: "files" | "detail" },
    cx: Context,
    read: (api: PageReads, task: AsyncContext) => PageUpdate,
  ) {
    this.schedule(page, cx, (task) => read(this.reviewReads(page), task));
  }

  schedule(page: NewPage, cx: Context, request: (task: AsyncContext) => PageUpdate) {
    page.loading = !page.refreshing;
    this.show(page, cx);
    cx.spawn(async (cx) => {
      try {
        const result = await request(cx);
        if (this.current(page)) {
          Object.assign(page, result);
          if (this.page.kind === "detail" && this.page.filesRequested && this.page.pr) {
            this.page.filesRequested = false;
            this.switchTab(this.page, 1, cx);
          }
        }
      } catch (error) {
        if (this.current(page) && (page.kind !== "list" || page.loading || page.refreshing)) {
          page.error = mergeParent(page)
            ? failureReason(error)
            : `${error}${page.kind === "list" ? " Check gh installation and gh auth status." : ""}`;
        }
      } finally {
        // A closed panel can remain mounted without another render.
        if (this.page === page && !this.current(page)) {
          this.reset(null);
        }
        page.loading = false;
        page.refreshing = false;
        cx.notify();
      }
    });
  }

  // Observe unmapping even when the window manager stops drawing frames.
  // Keep the entire page tree and its scroll handles. No poll or activation
  // should be triggered by hiding the window.
  tick(cx: Context) {
    const page = this.page;
    if (!page) {
      return;
    }
    const visit = this.syncVisit();
    if (page !== this.page) {
      return cx.notify();
    }
    if (!visit || !presented()) {
      return;
    }
    if (page.kind === "ready") {
      this.returning = undefined;
      return this.refresh(cx, false, page.note);
    }
    if (!this.session.checkout && !page.loading && !page.refreshing) {
      this.returning = undefined;
    }
    if (this.returning && this.session.checkout) {
      const check = this.returning;
      if (check.checking || page.posting) {
        return;
      }
      check.checking = true;
      cx.spawn(async (task) => {
        try {
          await this.session.verifyCheckout(visit, exec);
          if (this.returning === check) {
            this.returning = undefined;
          }
        } catch (error) {
          if (this.returning === check) {
            this.reset(activeVisit(visit), failureReason(error));
            task.notify();
          }
        }
      });
      return;
    }
    if (page.kind !== "list" || page.range || page.loading || page.refreshing || page.error || !this.session.checkout) {
      return;
    }
    const working = visit.space.status === "working";
    const finished = page.working && !working;
    page.working = working;
    const reports = reported(visit.space, panes(), terminals(), this.session.checkout.repo);
    if (finished || JSON.stringify([...reports]) !== page.reports || Date.now() >= (page.nextRefresh ?? 0)) {
      this.refresh(cx, true);
    }
  }

  refresh(cx: Context, automatic = false, note?: string) {
    const visit = activeVisit(this.visit);
    if (
      !presented() ||
      !visit ||
      !sameVisit(this.visit, visit) ||
      !this.page ||
      this.page.refreshing ||
      this.page.loading
    ) {
      return;
    }
    const previous = this.page;
    const page: PageOf<"list"> = preparePage({
      kind: "list",
      title: "Pull requests",
      note,
      warning:
        (previous.kind === "ready" && !!note) ||
        (previous.kind === "batch" && !!previous.stopped && previous.stopped.status !== "Merged"),
      at: 0,
      working: visit.space.status === "working",
    });
    if (previous.kind === "list" && this.session.checkout) {
      page.selection = previous.selection;
      page.control = previous.control;
      page.regions = previous.regions;
      page.cardSizes = previous.cardSizes;
      page.at = previous.at;
      page.refreshing = true;
    }
    this.schedule(page, cx, (task) =>
      this.session.refresh(visit, {
        readBack: !!note,
        onRepositoryChange: () => {
          page.selection.resetList();
          page.control = undefined;
          page.resume = undefined;
          page.at = 0;
        },
        restore: ({ selected, top }) => {
          const rows = listRows(this);
          const index = rows.findIndex((item) => rowId(item) === selected);
          page.at = page.selection.reconcile(rows, Math.max(0, index));
          if (top) {
            page.resume = { key: top, offset: 0 };
          }
        },
        automatic,
        opening: previous.kind === "ready",
        active: () => {
          if (this.page !== page || !(page.loading || page.refreshing)) {
            return;
          }
          const live = activeVisit(visit);
          return sameVisit(visit, live) ? live : undefined;
        },
        exec,
        storage: localStorage,
        notify: (warning) => {
          // Anchor against the last paint, including any movement while
          // this poll was in flight. Prepending cards shifts indices.
          const top = page.refreshing && listPosition(page, this.cards)?.top;
          if (top) {
            const row = listRows(this)[page.selection.indexOf(top)];
            if (!row || rowId(row) !== top) {
              page.resume = { key: top, offset: 0 };
            }
          }
          updateList(page, this.session.pulls.length > 0, warning);
          task.notify();
        },
        reportsFor: (space, repo) => reported(space, panes(), terminals(), repo),
      }),
    );
  }

  linkForm(cx: Context) {
    if (this.page?.kind !== "list") {
      return;
    }
    this.linkInput.set_value("");
    this.show({ kind: "link", title: "Link pull request", parent: this.page }, cx);
    this.linkInput.focus();
  }

  link(page: PageOf<"link">, cx: Context, value = this.linkInput.value()) {
    if (!this.current(page) || page.loading) {
      return;
    }
    let number: number;
    try {
      number = linkNumber(value, this.session.review.repo);
    } catch (error) {
      page.error = String(error);
      cx.notify();
      return;
    }
    if (this.typing) {
      this.leaveInput(cx);
    }
    page.error = null;
    this.load(page, cx, async (api, task) => {
      const pr = await api.pull(number);
      if (!this.current(page)) {
        return;
      }
      this.session.review.setLinked(number, true);
      this.session.cache.remember(pr);
      this.session.remember(pr);
      const list = page.parent;
      this.session.folded.delete("session");
      list.selection.resetList();
      list.at = listRows(this).findIndex((r) => r.id === `pr:${number}`);
      this.show(list, task);
    });
  }

  open(number: number, cx: Context, refresh = false) {
    if (refresh) {
      this.session.invalidateReads();
    }
    const current = this.page?.kind === "detail" && this.page.pr?.number === number ? this.page : undefined;
    const parent = current ? current.parent : this.page;
    const page: NewPage = { kind: "detail", title: `#${number}`, parent, at: 1 };
    if (refresh && current) {
      rememberTop(current, this.scroll);
      Object.assign(page, {
        selection: current.selection,
        control: current.control,
        column: current.column,
        at: current.at,
        resume: current.resume,
        regions: current.regions,
      });
    }
    this.loadReview(page, cx, async (api) => {
      const loaded = await readPull(number, api, this.session, () => this.current(page));
      if (refresh && current && loaded && this.current(page) && this.page?.kind === "detail") {
        this.changes.restoreAfterRefresh(current, this.page, loaded.pr);
      }
      return loaded;
    });
  }

  older(page: PageOf<"detail">, cx: Context) {
    loadOlder(this, page, cx);
  }

  edit(pr: Detail, cx: Context, anchor?: Anchor | null, existing?: Draft) {
    const draft = existing ? { ...existing } : newDraft("", anchor);
    const parent = this.page;
    if (!parent) {
      return;
    }
    const range = parent.kind === "diff" ? visualLines(parent.visual ?? parent.at, parent.at) : undefined;
    const page: NewPage = { kind: "edit", title: `#${pr.number} · Local draft`, parent, pr, draft, range };
    this.show(page, cx);
    this.input.focus();
  }

  focusCommit(field: keyof MergeMessage) {
    // A native focus transfer blurs the previous editor synchronously.
    // Keep ownership across both fields so TYPE cannot be republished
    // between Escape and the following navigation command.
    this.commitField = field;
    (field === "title" ? this.commitTitle : this.commitBody).focus();
  }

  editor() {
    if (this.page?.kind === "confirm-action") {
      return this.commitField === "title" ? this.commitTitle : this.commitBody;
    }
    return this.page?.kind === "diff" ? this.fileInput : this.page?.kind === "link" ? this.linkInput : this.input;
  }

  leaveInput(cx: Context) {
    const editor = this.editor();
    this.typing = false;
    this.nav.normal();
    // The form reuses both fields. Release native focus even if the
    // terminal is unavailable so reopening honors the initial selection.
    if (this.page?.kind === "confirm-action") {
      editor.blur();
    }
    this.nav.restoreFocus(editor);
    cx.notify();
  }

  dismissMerge(page: Page, cx: Context) {
    const list = mergeParent(page);
    if (!list || !this.current(page) || page.posting) {
      return;
    }
    if ((page.kind === "batch" || page.kind === "confirm-action") && page.result) {
      return this.back(cx);
    }
    if (this.typing) {
      this.leaveInput(cx);
    }
    this.show(list, cx);
  }

  back(cx: Context) {
    const page = this.page;
    if (page && !this.current(page)) {
      return;
    }
    if (page?.posting || (page?.kind === "edit" && page.error)) {
      return;
    }
    if (this.typing) {
      this.leaveInput(cx);
    }
    if (page?.kind === "confirm-action" && page.result) {
      return this.refresh(cx, false, page.result.note);
    }
    if (page?.kind === "batch" && page.result) {
      const pr = page.plan?.pulls[page.done];
      return this.refresh(cx, false, pr && page.stopped ? `#${pr.number} · ${page.stopped.message}` : page.result);
    }
    const parent = page && previousPage(page);
    if (parent) {
      this.show(parent, cx);
    } else {
      this.nav.back();
    }
  }

  // Reserve every affected draft or PR before spawning. A replacement page
  // can target the same record before the original write has settled.
  submit(
    page: PageOf<"confirm" | "deliver" | "batch" | "confirm-action">,
    cx: Context,
    publish: (review: Review, task: AsyncContext) => Promise<void>,
  ) {
    if (!presented() || !this.current(page) || page.posting || page.error) {
      return;
    }
    if (this.returning) {
      page.note = "Checking checkout. Confirm again.";
      page.warning = true;
      return cx.notify();
    }
    const review = this.session.review;
    const keys = publicationKeys(page, review.repo);
    if (!keys.length || keys.some((key) => this.sending.has(key))) {
      return;
    }
    for (const key of keys) {
      this.sending.add(key);
    }
    const toAgent = page.kind === "deliver" && page.target;
    if (mergeParent(page)) {
      page.actionTitle = page.title?.replace(/\?$/, "");
      page.note = undefined;
      if (page.kind === "confirm-action" && page.operation.kind === "merge") {
        page.actionTitle = progressTitle(page.operation.layers);
        page.note = page.operation.layers.at(-1)?.stack ? "Checking stack…" : "Checking pull request…";
      }
      page.control = undefined;
      page.at = 0;
      page.selection.resetList();
      this.reveal = true;
    }
    page.posting = true;
    cx.notify();
    cx.spawn(async (task) => {
      try {
        if (this.current(page)) {
          await publish(review, task);
        }
      } catch (error) {
        if (this.current(page)) {
          if (page.kind === "confirm-action" && mergeParent(page)) {
            page.title =
              page.operation.kind === "restack"
                ? "Rebase failed"
                : page.operation.kind === "merge" && page.operation.method === "queue"
                  ? "Queue failed"
                  : "Merge failed";
          }
          page.error = mergeParent(page)
            ? failureReason(error)
            : `${error} Check ${toAgent ? "the agent" : "GitHub"} before retrying.`;
        }
      } finally {
        if (!toAgent) {
          this.session.invalidateReads();
        }
        for (const key of keys) {
          this.sending.delete(key);
        }
        page.posting = false;
        if (this.current(page) && (page.kind === "confirm-action" || page.kind === "batch") && mergeParent(page)) {
          page.control = undefined;
          page.at = affectedPulls(page).length < 2 ? 0 : 1;
          page.selection.resetList();
          this.reveal = true;
        }
        task.notify();
      }
    });
  }

  post(page: PageOf<"confirm">, cx: Context) {
    const { pr, draft } = page;
    this.submit(page, cx, async (review, task) => {
      const recheck = () => review.checkDraft(pr.number, draft);
      await this.client(page).post(pr, draft, recheck, () => {
        recheck();
        return this.checkPublication(page);
      });
      review.remove(pr.number, draft);
      if (this.current(page)) {
        const parent = page.parent.parent;
        parent.note = `Posted on #${pr.number}`;
        this.show(parent, task);
      }
    });
  }

  reviewPage(page: Page, cx: Context) {
    const pr = reviewable(page);
    if (!pr || !this.current(page)) {
      return;
    }
    if (this.typing) {
      this.leaveInput(cx);
    }
    this.nav.select();
    const parent = page.kind === "edit" ? page.parent : page;
    // Reopening Review from a draft or a line reached via "Show in diff"
    // should return to that same tray and never grow the history in a cycle.
    for (let p: Page | null | undefined = parent; p && p.kind !== "detail"; p = previousPage(p)) {
      if (p.kind === "review") {
        return this.show(p, cx);
      }
    }
    this.show({ kind: "review", title: `#${pr.number} · Review`, pr, parent }, cx);
  }

  deliver(page: PageOf<"deliver">, cx: Context) {
    const { pr, drafts, target } = page;
    this.submit(page, cx, async (review, cx) => {
      const recheck = () => review.checkNotes(pr.number, drafts);
      recheck();
      if (target) {
        await sendNotes(target, handoff(pr, drafts), this.execFor(page), deliveryHost);
      } else {
        await this.client(page).postReview(pr, drafts, recheck, () => this.checkPublication(page));
        review.removePublished(pr.number, drafts);
      }
      if (this.current(page)) {
        page.parent.note = target
          ? `Sent to ${target.name}. Local comments kept.`
          : `Published review on #${pr.number}.`;
        page.parent.at = 0;
        page.parent.selection.resetList();
        this.show(page.parent, cx);
      }
    });
  }

  visual(page: PageOf<"diff">, key: string, cx: Context) {
    if (key === "visual" || key === "cancel" || key === "back") {
      page.note = undefined;
      if (page.visual !== undefined) {
        page.visual = undefined;
      } else if (!page.control && page.rows[page.at]?.anchor) {
        page.visual = page.at;
      } else {
        page.note = "Choose a code line first.";
      }
    } else if (["comment", "pick", "type"].includes(key)) {
      if (page.control || !page.rows[page.at]?.anchor) {
        return;
      }
      const { from, to } = visualLines(page.visual ?? page.at, page.at);
      try {
        const anchor = rangeAnchor(page.rows, from, to);
        this.edit(page.pr, cx, anchor);
      } catch (error) {
        page.note = error instanceof Error ? error.message : String(error);
      }
    } else if (["first", "last", "up", "down", "page-up", "page-down"].includes(key)) {
      const by = ["first", "up", "page-up"].includes(key) ? -1 : 1;
      const jump = Math.max(1, Math.floor((this.lines.viewport_size().height || 400) / patchHeight()));
      let remaining = key === "first" || key === "last" ? page.rows.length : key.startsWith("page-") ? jump : 1;
      for (let i = page.at + by; i >= 0 && i < page.rows.length; i += by) {
        const row = page.rows[i];
        if (row.threads) {
          continue;
        }
        if (!row.anchor) {
          break;
        }
        page.at = i;
        if (--remaining === 0) {
          break;
        }
      }
      page.note = undefined;
      this.reveal = true;
    }
    cx.notify();
  }

  agents(pr: Detail, drafts: Array<Draft>, cx: Context) {
    const page: NewPage = {
      kind: "agents",
      agents: [],
      title: `#${pr.number} · New agent`,
      parent: this.page,
      pr,
      drafts,
    };
    this.schedule(page, cx, async () => ({ agents: (await knownAgents()).filter((a) => a.installed) }));
  }

  start(page: PageOf<"agents">, agent: Pick<Agent, "run">, cx: Context) {
    if (!this.current(page)) {
      return;
    }
    try {
      this.session.review.checkNotes(page.pr.number, page.drafts);
      if (staleNotes(page.pr, page.drafts)) {
        throw new Error("Review outdated comments before sending.");
      }
      run("tab.new", {
        space: this.visit.space.id,
        folder: this.visit.cwd,
        argv: agent.run,
        task: handoff(page.pr, page.drafts),
        name: `Review #${page.pr.number}`,
      });
      this.back(cx);
    } catch (error) {
      page.error = String(error);
      cx.notify();
    }
  }

  // Recheck on paint and on delivery: a late report can change the list
  // before the next frame, even when automatic refresh is paused.
  submitBatch(page: PageOf<"batch">, cx: Context) {
    const { plan, method } = page;
    if (!plan || !method || page.result) {
      return;
    }
    this.submit(page, cx, async (_review, cx) => {
      const count = plan.pulls.length;
      const verb = method === "close" ? "Closed" : method === "queue" ? "Queued" : "Merged";
      const progress = method === "close" ? "Closing" : method === "queue" ? "Queueing" : "Merging";
      try {
        const outcome = await publishBatch(
          this.client(page),
          plan,
          method,
          (index) => {
            page.done = index;
            page.note = `${progress} #${plan.pulls[index].number} · ${index + 1} / ${count}`;
            cx.notify();
          },
          (ms) => cx.sleep(ms),
          () => this.checkPublication(page),
        );
        if (outcome) {
          const pr = plan.pulls[page.done];
          page.stopped =
            outcome === "pending"
              ? { status: "Pending", message: "Pending · Check GitHub for the result." }
              : { status: "Merged", message: "Merged" };
          page.result = `${page.stopped.status} #${pr.number}`;
        } else {
          page.done = count;
          page.result = `${verb} ${count === 1 ? "#" + plan.pulls[0].number : count + " PRs"}`;
        }
      } catch (error) {
        page.stopped = { status: "Failed", message: failureReason(error) };
        page.result = `${verb} ${page.done} of ${count} PRs`;
      }
      if (this.current(page)) {
        page.title = page.result;
        page.note = undefined;
        if (method === "close") {
          page.at = page.stopped ? page.done : 0;
          page.selection.resetList();
          this.reveal = true;
        }
      }
    });
  }

  confirmAction(operation: PullAction, cx: Context) {
    const popup = this.page && mergeParent(this.page);
    const message = suggestedMessage(operation);
    if (message) {
      this.commitTitle.set_value(message.title);
      this.commitBody.set_value(message.body);
    }
    const page = preparePage({
      kind: "confirm-action",
      control: popup && operation.kind !== "merge" ? "close" : undefined,
      title:
        operation.kind === "restack"
          ? `Rebase stack #${operation.layers[0].stack?.number} → ${operation.layers[0].stack?.base.ref}?`
          : popup && operation.kind === "merge"
            ? mergeTitle(operation)
            : operation.kind === "create"
              ? "Create GitHub stack?"
              : operation.kind === "append"
                ? `Add to stack #${operation.stack}?`
                : `${mergeMethods[operation.method]}?`,
      parent: this.page,
      operation,
    });
    if (popup && operation.kind === "merge") {
      // The optional commit editor can precede the button. Resolve the
      // actual primary action now, even before the next paint.
      const rows = this.rows(page);
      page.at = page.selection.reconcile(
        rows,
        rows.findIndex((item) => item.primary && item.action),
      );
    }
    this.show(page, cx);
  }

  publish(page: PageOf<"confirm-action">, cx: Context) {
    if (!this.current(page) || page.posting || page.result || page.error) {
      return;
    }
    let operation = page.operation;
    const message = suggestedMessage(operation);
    if (operation.kind === "merge" && message) {
      const title = this.commitTitle.value();
      const body = this.commitBody.value();
      if (!title.trim()) {
        page.note = "Enter a commit message before merging.";
        page.warning = true;
        this.focusCommit("title");
        return cx.notify();
      }
      // Freeze the edits at confirmation, before any asynchronous reads.
      // An untouched form keeps GitHub's automatic message.
      if (title !== message.title || body !== message.body) {
        operation = { ...operation, editedMessage: { title, body } };
      }
    }
    this.submit(page, cx, async (_review, cx) => {
      const client = this.client(page);
      if (operation.kind === "restack") {
        page.title = `Rebasing stack #${operation.layers[0].stack?.number}`;
      }
      const result =
        operation.kind === "restack"
          ? {
              status: "rebased" as const,
              ...(await rebaseStack(
                client,
                operation.layers,
                operation.policy ?? (await client.policy()),
                this.execFor(page),
                exec,
                (label) => {
                  page.note = label;
                  cx.notify();
                },
                () => this.checkPublication(page),
              )),
            }
          : await publishAction(
              client,
              operation,
              (ms) => cx.sleep(ms),
              async () => {
                await this.checkPublication(page);
                if (operation.kind === "merge" && mergeParent(page)) {
                  const stack = !!operation.layers.at(-1)?.stack;
                  page.note =
                    operation.method === "queue"
                      ? stack
                        ? "Queueing stack…"
                        : "Queueing…"
                      : stack
                        ? "Merging stack…"
                        : "Merging…";
                  cx.notify();
                }
              },
            );
      if (!this.current(page)) {
        return;
      }
      if ("stack" in result || !mergeParent(page)) {
        return this.refresh(cx, false, result.note);
      }
      // Retire the write control before the next paint, even if a click is queued.
      page.result = result;
      page.title = resultTitle(operation.layers, result);
      page.note = undefined;
    });
  }

  refreshMerge(page: PageOf<"confirm-action">, cx: Context) {
    const { operation, result } = page;
    if (
      !this.current(page) ||
      !presented() ||
      page.refreshing ||
      page.posting ||
      operation.kind !== "merge" ||
      (result?.status !== "pending" && result?.status !== "enqueued")
    ) {
      return;
    }
    page.refreshing = true;
    cx.notify();
    cx.spawn(async (task) => {
      try {
        const next = await refreshOutcome(
          this.client(page),
          operation.layers,
          operation.options.viewer,
          result,
          operation.method,
        );
        if (this.current(page)) {
          page.result = next;
          page.title = resultTitle(operation.layers, next);
        }
      } catch (error) {
        if (this.current(page)) {
          page.title = operation.method === "queue" ? "Queue failed" : "Merge failed";
          page.result = undefined;
          page.error = failureReason(error);
        }
      } finally {
        page.refreshing = false;
        task.notify();
      }
    });
  }

  switchTab(page: Page, tab: number, cx: Context) {
    if (!this.current(page)) {
      return;
    }
    page.control = undefined;
    if (tab === 1 && page.kind === "detail" && page.pr) {
      this.changes.reopen(page, page.pr, cx);
    }
    if (tab === 0 && page.kind === "files") {
      this.back(cx);
    }
  }

  owners() {
    return otherLinks(this.session.review, spaces());
  }

  resume(id: string) {
    run("space.select", { id });
  }

  rows(page: Page): Array<PullRow> {
    return pageRows(
      this,
      page,
      () => shared("whistle")?.welcome?.type,
      () => recipient(deliveryHost),
    );
  }

  pick(page: Page, target: string | number, cx: Context) {
    if (!presented() || !this.current(page) || page.posting || page.loading) {
      return;
    }
    if (page.kind === "list" && page.range) {
      return;
    }
    const choice =
      page.kind === "diff"
        ? typeof target === "number" && { item: page.rows[target], at: target }
        : page.selection.pick(this.rows(page), target);
    if (!choice || !choice.item) {
      return;
    }
    const { item } = choice;
    if (item.id === "older") {
      return item.action?.(cx);
    }
    if (page.kind === "diff" && page.visual !== undefined) {
      if (item.anchor) {
        page.at = choice.at;
        this.visual(page, "comment", cx);
      }
      return;
    }
    if (this.typing) {
      this.leaveInput(cx);
    }
    if (page.kind === "diff") {
      page.browsing = undefined;
    }
    this.nav.select();
    page.column = undefined;
    page.control = undefined;
    if (choice.at === 0 && page.selection.idAt(1) === "tabs") {
      page.control = "summary";
    } else {
      page.at = choice.at;
    }
    this.reveal = !item.post;
    if (item.threads && page.pr) {
      this.show(
        {
          kind: "conversation",
          title: "Review thread",
          parent: page,
          pr: page.pr,
          groups: item.threads,
          anchor: item.line,
          code: item.code,
        },
        cx,
      );
    } else if (item.anchor && page.pr) {
      this.edit(page.pr, cx, item.anchor);
    } else {
      item.action?.(cx);
    }
    cx.notify();
  }

  // Click and Enter use the same validated toolbar action. Never let a
  // hidden or replaced control fall through to the underlying list cursor.
  activateControl(page: Page, id: PageControl, cx: Context) {
    if (
      !presented() ||
      !this.current(page) ||
      page.posting ||
      !pageTargets(page).some((target) => target.control === id)
    ) {
      return;
    }
    switch (id) {
      case "view-stack": {
        const selected = selectedStack(page);
        const pr = page.selection.pick(this.rows(page), page.at)?.item.pr;
        if (pr?.stack && pr.number === selected?.member && selected.stack.number === pr.stack.number) {
          const map = stackMap(pr, this.session);
          if (map) {
            this.nav.select();
            stackBanner(this, map, pr.number).action?.(cx);
          }
        }
        return;
      }
      case "back":
        return this.back(cx);
      case "close":
        return mergeParent(page) ? this.dismissMerge(page, cx) : this.nav.close();
      case "review":
        return this.reviewPage(page, cx);
      case "refresh": {
        // Explicit refresh can adopt another checkout in this session.
        // Never carry a PR number or an outstanding action across it.
        const selected = activeVisit();
        if (selected && this.visit.key !== selected.key) {
          this.reset(selected);
          return this.refresh(cx);
        }
        if (page.kind === "detail" && page.pr) {
          return this.open(page.pr.number, cx, true);
        }
        return this.refresh(cx);
      }
      case "stack-action": {
        const action = stackAction(page);
        if (action) {
          this.pick(page, action, cx);
        }
        return;
      }
      case "summary":
        return this.pick(page, 0, cx);
      case "conversation":
      case "files":
        this.nav.select();
        this.switchTab(page, id === "files" ? 1 : 0, cx);
        cx.notify();
    }
  }

  navigate(key: string, cx: Context) {
    const page = this.page;
    if (!presented() || this.typing || page?.posting || (page && !this.current(page))) {
      return;
    }
    if (key === "close-popup") {
      return page && this.dismissMerge(page, cx);
    }
    if (page?.control && key === "pick") {
      return this.activateControl(page, page.control, cx);
    }
    if (key === "close-list") {
      if (page?.kind !== "list") {
        return;
      }
      if (!page.range) {
        return this.nav.close();
      }
      key = "close-selection";
    }
    if (page?.kind === "list" && (key === "visual" || key === "merge-options" || page.range)) {
      const rows = this.rows(page);
      if (key === "merge-options" && !page.range && !page.control && !page.loading && !page.error) {
        const item = page.selection.pick(rows, page.at)?.item;
        if (item?.banner?.number && !item.banner.proposed) {
          return item.action?.(cx);
        }
      }
      const source = page.range ? "visual" : "card";
      const pulls = selectPulls(page, rows, key);
      if (pulls) {
        return prepareBatch(this, page, pulls, key === "merge-options", cx, source);
      }
      if (page.range) {
        this.reveal = true;
      }
      return cx.notify();
    }
    if (key === "refresh" && page && canRefresh(page)) {
      return this.activateControl(page, "refresh", cx);
    }
    if (key === "skip" || key === "close-selection") {
      return;
    }
    if (key === "merge-options") {
      if (page?.kind === "detail" && !page.loading) {
        // A shortcut can open the menu from a comment far above the
        // merge box. Leave focus on that comment when Cancel returns.
        page.selection.pick(this.rows(page), key)?.item.action?.(cx);
      }
      return;
    }
    if (page && key === "browse-files" && !page.error) {
      if (page.kind === "detail") {
        // A fast R f can arrive before the first loading frame. Keep
        // only the requested tab on this page, never a delayed keypress.
        if (page.loading) {
          page.filesRequested = true;
          return;
        }
        return this.switchTab(page, 1, cx);
      }
      if (page.kind === "files" && !page.loading && page.files.length) {
        return this.changes.browseList(page, cx);
      }
    }
    if (page?.kind === "diff") {
      if (key === "previous-file" || key === "next-file") {
        return this.changes.stepFile(page, key === "next-file" ? 1 : -1, cx);
      }
      if (key === "previous-hunk" || key === "next-hunk") {
        return this.changes.stepHunk(page, key === "next-hunk" ? 1 : -1, cx);
      }
      if (key === "browse-files" || page.browsing) {
        return this.changes.browse(page, key, cx);
      }
      if (!page.control && rowMotion(key)) {
        const max = patchMetrics(page, this.patchWidth).max;
        const start = Math.min(max, page.pan);
        return this.pan(
          page,
          key === "row-start" ? 0 : key === "row-end" ? max : start + (key === "left" ? -48 : 48),
          cx,
        );
      }
      if (key === "visual" || key === "comment" || (page.visual !== undefined && key !== "review")) {
        return this.visual(page, key, cx);
      }
    }
    if (key === "cancel" || key === "back") {
      return this.back(cx);
    }
    if (!page) {
      return;
    }
    if (key === "review") {
      return this.reviewPage(page, cx);
    }
    if (key === "pick" || key === "type") {
      if (page.loading || page.control) {
        return;
      }
      if (key === "pick" || page.kind === "diff") {
        return this.pick(page, page.at, cx);
      }
      if (page.kind === "link" || page.kind === "edit") {
        this.editor().focus();
      } else if (page.kind === "confirm-action") {
        const field = page.selection.chosen(this.rows(page), page.at)?.commitField;
        if (field) {
          this.focusCommit(field);
        }
      } else if (page.pr && ["detail", "conversation", "files"].includes(page.kind)) {
        this.edit(page.pr, cx, page.anchor);
      }
      return;
    }
    if (scrollPost(page, key, this.scroll)) {
      this.reveal = false;
      return cx.notify();
    }
    if (
      moveCursor(page, key, () => {
        const handle = page.kind === "diff" ? this.lines : page.cardSizes ? this.cardScroll(page) : this.scroll;
        const file =
          page.kind === "files" && page.measuredFrom !== undefined
            ? this.scroll.list_position(Math.max(0, page.at - page.measuredFrom))
            : null;
        return {
          height: handle?.viewport_size().height || 400,
          line: page.kind === "diff" ? patchHeight() : file?.height || 54,
        };
      })
    ) {
      this.reveal = !page.control;
      cx.notify();
    }
  }

  pan(page: PageOf<"diff">, x: number, cx: Context) {
    if (!this.current(page)) {
      return;
    }
    page.pan = Math.max(0, Math.min(x, patchMetrics(page, this.patchWidth).max));
    cx.notify();
  }

  // Keep the last known tint while the panel is closed. Share no PR data or paths.
  sessionColor() {
    if (!this.visit) {
      return;
    }
    const id = this.visit.space.id;
    const colors = shared("prs.session-colors") ?? {};
    const page = this.page;
    if (!this.session.checkout || !page || page.loading || (page.kind !== "list" && page.kind !== "detail")) {
      return colors[id];
    }
    const linked = this.session.checkout.read();
    const priority = ["ansi2", "muted", "ansi1", "ansi5"] as const;
    const seen = new Set<string>();
    for (const pr of this.session.pulls) {
      if (!trackedBy(linked[pr.number])) {
        continue;
      }
      if (pr.state === "OPEN") {
        seen.add(pr.isDraft ? "muted" : "ansi2");
      } else if (pr.state === "CLOSED") {
        seen.add("ansi1");
      } else if (pr.state === "MERGED") {
        seen.add("ansi5");
      }
    }
    const color = priority.find((value) => seen.has(value));
    if (color !== colors[id]) {
      const next = { ...colors };
      const live = new Set(spaces().map((space) => space.id));
      for (const key of Object.keys(next)) {
        if (!live.has(key)) {
          delete next[key];
        }
      }
      if (color) {
        next[id] = color;
      } else {
        delete next[id];
      }
      setShared("prs.session-colors", next);
    }
    return color;
  }

  syncVisit() {
    const visit = activeVisit(this.visit);
    if (this.visit && !presented() && (!this.returning || this.returning.checking)) {
      this.returning = { checking: false };
    }
    if (!sameVisit(visit, this.visit)) {
      const changed = this.visit?.space.id !== visit?.space.id ? "Session" : "Checkout";
      this.reset(visit, this.returning ? `${changed} changed. Review again.` : undefined);
    }
    return visit;
  }
  // Only publish navigation context, never the path, diff, PR or local draft.
  render() {
    const visit = this.syncVisit();
    const t = theme(),
      page = this.page;
    if (page?.kind === "list" && !this.nav.inside) {
      page.range = undefined;
    }
    if (page?.kind === "diff" && !this.nav.inside) {
      page.visual = undefined;
      page.browsing = undefined;
    }
    const rows = page ? this.rows(page) : [];
    const sessionColor = this.sessionColor();
    if (page?.kind === "list" && page.range) {
      rangeCards(page, rows);
    }
    const whistle = shared("whistle");
    const keys = whistle?.field === "prs" ? whistle.navigation : undefined;
    // Publish hints for the same row we draw, including after a refresh or reorder.
    const previous = page?.at;
    if (page) {
      reconcileCursor(page, rows);
    }
    const view = page && viewContext(page, rows);
    if (this.nav.enabled) {
      const active = this.nav.inside ? view : null;
      const previous = shared("nix-whistle.pr-view");
      if (
        active?.page !== previous?.page ||
        active?.lines !== previous?.lines ||
        active?.pulls !== previous?.pulls ||
        active?.popup !== previous?.popup ||
        active?.action !== previous?.action ||
        active?.row !== previous?.row ||
        active?.hunks !== previous?.hunks
      ) {
        setShared("nix-whistle.pr-view", active);
      }
    }
    return renderPanel(this, { visit, page, rows, view, keys, desktop: whistle?.desktop, previous, sessionColor }, t);
  }
}
