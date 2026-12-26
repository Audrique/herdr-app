import type { Anchor, Detail, Draft, FileChange, PullRow } from "../../types/pulls.js";
import type { PageReads } from "./cache.js";
import { activeVisit, deliveryHost } from "./checkout.js";
import { github, linkNumber } from "./github/client.js";
import type { PullAction } from "./github/mutations.js";
import { mergeMethods, planBatch, publishAction, publishBatch } from "./github/mutations.js";
import type { PageUpdate, Request } from "./pages/controls.js";
import { row } from "./pages/controls.js";
import { cardStep } from "./pages/measurements.js";
import { batchRows } from "./pages/merge/batch.js";
import { confirmationRows } from "./pages/merge/confirmation.js";
import { mergeRows } from "./pages/merge/options.js";
import type { Agent, NewPage, Page, PageOf } from "./pages/navigation.js";
import { preparePage, previousPage, publicationKeys, rowId, viewContext } from "./pages/navigation.js";
import { fileRows } from "./pages/pulls/files.js";
import { linkRows, listRows } from "./pages/pulls/list.js";
import { overviewRows } from "./pages/pulls/overview.js";
import { stackRows } from "./pages/pulls/stack.js";
import { conversationRows } from "./pages/review/conversation.js";
import { agentRows, deliveryRows } from "./pages/review/delivery.js";
import { confirmDraftRows, editorRows, reviewRows, staleNotes } from "./pages/review/drafts.js";
import { FILE_HEIGHT, patchHeight } from "./render/diff/geometry.js";
import { renderPanel } from "./render/panel.js";
import { sendNotes } from "./review/delivery.js";
import type { Review } from "./review/drafts.js";
import { handoff, rangeAnchor, reported, trackedBy } from "./review/drafts.js";
import { FileBrowser, fileBatches } from "./review/files.js";
import { patchView } from "./review/patch.js";
import { PullSession } from "./session.js";
import type { Visit } from "./session.js";
import { Utility } from "./shared/desktop/utility.js";
import { ListSelection, listIndex } from "./shared/input/selection.js";
import { selectedRows, visualLines } from "./shared/input/visual-lines.js";
import { InputState, ScrollHandle, TextareaState, VirtualListScrollHandle } from "gpui-base";
import type { AsyncContext, Context } from "gpui-kit";
import { View } from "gpui-kit";
import { checking, exec, knownAgents, panes, run, setShared, settings, shared, spaces, terminals, theme } from "herdr";

export default class PullRequests extends View {
  session = new PullSession();

  declare nav: Utility;

  readonly sending = new Set<string>();

  page: Page | null = null;

  declare typing?: boolean;

  declare scroll: ScrollHandle;

  declare cards: VirtualListScrollHandle;

  declare lines: VirtualListScrollHandle;

  declare fileScroll: VirtualListScrollHandle;

  declare patchWidth?: number;

  declare input: TextareaState;

  declare linkInput: InputState;

  declare fileInput: InputState;

  declare visit?: Visit | null;

  declare reveal: boolean;

  declare short?: boolean;

  declare narrow?: boolean;

  declare columnWidth?: number;

  init(_props: unknown, cx: AsyncContext) {
    this.nav = new Utility("prs", cx, (key, cx) => this.navigate(key, cx));
    if (!checking()) {
      cx.timer.every(200, (cx) => this.tick(cx));
    }
    this.scroll = ScrollHandle.new();
    this.cards = VirtualListScrollHandle.new();
    this.lines = VirtualListScrollHandle.new();
    this.fileScroll = VirtualListScrollHandle.new();
    this.input = TextareaState.new({ placeholder: "Write a review note…", rows: 4 });
    this.linkInput = InputState.new({ placeholder: "#42 or a GitHub PR URL" });
    this.fileInput = InputState.new({ placeholder: "Filter paths in this batch" });
    for (const [editor, kind] of [
      [this.input, "edit"],
      [this.linkInput, "link"],
      [this.fileInput, "diff"],
    ] as const) {
      editor.on("focus", (_e, cx) => {
        if (
          this.page?.kind !== kind ||
          !this.current(this.page) ||
          (this.page.kind === "diff" && !this.page.browsing)
        ) {
          return editor.blur();
        }
        this.typing = true;
        this.nav.input(true);
        cx.notify();
      });
      editor.on("blur", (_e, cx) => {
        if (this.page?.kind !== kind) {
          return;
        }
        this.typing = false;
        this.nav.input(false);
        cx.notify();
      });
    }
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
        this.browse(page, "pick", cx);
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

  // A visit owns its requests, even if we leave and return to the same cwd.
  current(page: NewPage | null): this is this & { visit: Visit; page: Page } {
    return !!this.visit && !!page && this.page === page && this.visit.key === activeVisit()?.key;
  }

  // exec itself is bounded by the host. A hidden/replaced page cannot start
  // the next command in a chain, especially a POST after verifying the SHA.
  execFor(page: NewPage) {
    return (...args: Parameters<typeof exec>) => {
      if (!this.current(page)) {
        throw new Error("Review is no longer visible.");
      }
      // Another copy of this utility may have unlinked a layer since
      // confirmation, even while the preflight reads were in progress.
      if (page.kind === "confirm-action" && page.operation.layers.length > 1) {
        const linked = new Set(this.session.review.rows(this.session.pulls).map((row) => row.number));
        if (page.operation.layers.some((pr) => !linked.has(pr.number))) {
          throw new Error("Session links changed. Review the stack again.");
        }
      }
      return exec(...args);
    };
  }

  client(page: NewPage) {
    return github(this.execFor(page), this.session.review.repo);
  }

  reset(visit: Visit | null | undefined) {
    this.session.reset();
    if (this.typing) {
      this.editor().blur();
    }
    this.visit = visit;
    this.page = visit ? preparePage({ kind: "ready" }) : null;
    this.reveal = true;
    if (this.typing) {
      this.typing = false;
      this.nav.input(false);
    }
  }

  show(page: NewPage, cx: Context) {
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

  loadReview(
    page: NewPage & { kind: "files" | "detail" },
    cx: Context,
    read: (api: PageReads, task: AsyncContext) => PageUpdate,
  ) {
    this.schedule(page, cx, (task) =>
      read(
        this.session.cache.forPage(this.client(page), () => this.current(page)),
        task,
      ),
    );
  }

  schedule(page: NewPage, cx: Context, request: (task: AsyncContext) => PageUpdate) {
    page.loading = !page.refreshing;
    this.show(page, cx);
    cx.spawn(async (cx) => {
      try {
        const result = await request(cx);
        if (this.current(page)) {
          Object.assign(page, result);
        }
      } catch (error) {
        if (this.current(page) && (page.kind !== "list" || page.loading || page.refreshing)) {
          page.error = `${error}${page.kind === "list" ? " Check gh installation and gh auth status." : ""}`;
        }
      } finally {
        // Hidden views can remain mounted without rendering the transition.
        // Never reuse a page whose result was dropped while it was hidden.
        if (this.page === page && !this.current(page)) {
          this.reset(null);
        }
        page.loading = false;
        page.refreshing = false;
        cx.notify();
      }
    });
  }

  // A hidden utility can stay mounted without another render. Retire even
  // idle visits so reopening always starts with checkout discovery.
  tick(cx: Context) {
    const page = this.page;
    if (!page) {
      return;
    }
    const visit = activeVisit();
    if (!visit || this.visit?.key !== visit.key) {
      this.reset(null);
      cx.notify();
      return;
    }
    if (page.kind === "ready") {
      return this.refresh(cx);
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
    const visit = activeVisit();
    if (!visit || this.visit?.key !== visit.key || !this.page || this.page.refreshing || this.page.loading) {
      return;
    }
    const previous = this.page;
    const page: PageOf<"list"> = preparePage({
      kind: "list",
      title: "Pull requests",
      note,
      at: 0,
      working: visit.space.status === "working",
    });
    if (previous.kind === "list" && this.session.checkout) {
      page.selection = previous.selection;
      page.at = previous.at;
      page.refreshing = true;
    }
    this.schedule(page, cx, (task) =>
      this.session.refresh(visit, page, {
        automatic,
        opening: previous.kind === "ready",
        active: () => {
          if (this.page !== page || !(page.loading || page.refreshing)) {
            return;
          }
          const live = activeVisit();
          return live?.key === visit.key ? live : undefined;
        },
        exec,
        storage: localStorage,
        notify: () => task.notify(),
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
      this.session.review.update(number, (item) => {
        item.reason = "Pinned";
      });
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
    const parent = this.page?.kind === "detail" && this.page.pr?.number === number ? this.page.parent : this.page;
    const page: NewPage = { kind: "detail", title: `#${number}`, parent, at: 1 };
    this.loadReview(page, cx, async (api) => {
      const pr = await api.pull(number);
      if (!this.current(page)) {
        return;
      }
      this.session.remember(pr);
      const [activity, groups] = await Promise.all([
        api.activity(pr).catch(() => null),
        api.conversation(pr).catch(() => null),
      ]);
      if (!this.current(page)) {
        return;
      }
      // GitHub may finish computing mergeability between the REST read and
      // this revision-checked activity response.
      if (
        activity?.mergeable &&
        activity.mergeable !== "UNKNOWN" &&
        (pr.mergeable !== activity.mergeable ||
          (activity.mergeStateStatus && pr.mergeStateStatus !== activity.mergeStateStatus))
      ) {
        const checked = {
          ...pr,
          mergeable: activity.mergeable,
          mergeStateStatus: activity.mergeStateStatus ?? pr.mergeStateStatus,
        };
        this.session.remember(checked);
        this.session.cache.remember(checked);
        return { pr: checked, activity, groups };
      }
      return { pr, activity, groups };
    });
  }

  files(pr: Detail, n: number, cx: Context) {
    const parent = this.page?.kind === "files" ? this.page.parent : this.page;
    if (!parent) {
      return;
    }
    const positions = (parent.positions ??= new Map());
    this.loadReview(
      { kind: "files", files: [], title: `#${pr.number} · Changes`, parent, pr, n, at: 2, positions },
      cx,
      async (api) => ({
        files: await api.files(pr, n),
      }),
    );
  }

  diff(parent: PageOf<"files">, file: FileChange, cx: Context) {
    const { pr } = parent;
    const saved = parent.positions?.get(file.filename);
    const patch = patchView(pr, file, parent.parent.groups ?? []);
    const page: PageOf<"diff"> = preparePage({
      kind: "diff",
      parent,
      file,
      title: file.filename,
      revealFile: true,
      pr,
      ...patch,
      pan: saved?.pan ?? 0,
      top: saved?.top ?? 0,
      at: saved?.at ?? patch.at,
    });
    this.show(page, cx);
    return page;
  }

  // The compact list has its own cursor. Looking around, then cancelling,
  // must leave the patch's cursor and horizontal scroll untouched.
  browse(page: PageOf<"diff">, key: string, cx: Context) {
    if (!this.current(page)) {
      return;
    }
    const browser = page.browsing;
    if (!browser) {
      if (key !== "browse-files") {
        return;
      }
      this.nav.select();
      this.fileInput.set_value("");
      page.browsing = new FileBrowser(page.parent.n, page.parent.files, page.file);
      page.onBack = false;
      page.visual = undefined;
      page.note = undefined;
    } else if (key === "pick") {
      const file = browser.matches[browser.at];
      if (file) {
        this.chooseFile(page, file.filename, cx);
      }
      return;
    } else if (key === "cancel" || key === "back" || key === "browse-files") {
      if (this.typing) {
        this.leaveInput(cx);
      }
      page.browsing = undefined;
    } else if (key === "type") {
      this.fileInput.focus();
    } else if (key === "left" || key === "right") {
      return this.turnFiles(page, key === "left" ? -1 : 1, cx);
    } else if (browser.matches.length) {
      const step = key === "page-down" ? 1 : key === "page-up" ? -1 : 0;
      browser.at = listIndex(browser.at + step * this.fileCount(page), key, browser.matches.length);
    }
    page.revealFile = true;
    cx.notify();
  }

  turnFiles(page: PageOf<"diff">, by: -1 | 1, cx: Context) {
    const browser = page.browsing;
    if (!browser || browser.pending || !this.current(page)) {
      return;
    }
    if (this.typing) {
      this.leaveInput(cx);
    }
    const active = () => this.current(page) && page.browsing === browser;
    cx.spawn(async (cx) => {
      if (!active()) {
        return;
      }
      await browser.turn(by, fileBatches(page.pr.changedFiles), (n) => {
        cx.notify();
        if (n === page.parent.n) {
          return Promise.resolve(page.parent.files);
        }
        const api = this.session.cache.forPage(this.client(page), active);
        return api.files(page.pr, n);
      });
      if (!active()) {
        return;
      }
      page.revealFile = true;
      cx.notify();
    });
  }

  chooseFile(page: PageOf<"diff">, filename: string, cx: Context) {
    if (!this.current(page)) {
      return;
    }
    const browser = page.browsing;
    const next = (browser?.matches ?? page.parent.files).find((file) => file.filename === filename);
    if (!next || browser?.pending) {
      return;
    }
    if (this.typing) {
      this.leaveInput(cx);
    }
    this.nav.select();
    if (next === page.file) {
      page.browsing = undefined;
      page.revealFile = true;
      cx.notify();
      return;
    }
    const list =
      browser && browser.n !== page.parent.n
        ? { ...page.parent, files: browser.files, n: browser.n, selection: new ListSelection<PullRow>() }
        : page.parent;
    this.goToFile(list, next, cx);
  }

  goToFile(list: PageOf<"files">, file: FileChange, cx: Context) {
    list.at = this.rows(list).findIndex((r) => r.file === file);
    list.selection.resetList();
    this.diff(list, file, cx);
  }

  // Keep the file list as the single Back destination. Even across a
  // GitHub page boundary, reveal the file currently being read on return.
  stepFile(page: PageOf<"diff">, by: -1 | 1, cx: Context) {
    if (!this.current(page)) {
      return;
    }
    const { pr, parent, file } = page;
    const files = parent.files;
    const index = files.indexOf(file);
    if (index < 0) {
      return;
    }
    const position = (parent.n - 1) * 100 + index + by;
    if (position < 0 || position >= Math.min(3000, pr.changedFiles)) {
      return;
    }
    this.nav.select();
    if (files[index + by]) {
      return this.goToFile(parent, files[index + by], cx);
    }
    const n = parent.n + by;
    const loading: PageOf<"files"> = preparePage({
      kind: "files",
      files: [],
      title: `#${pr.number} · Changes`,
      parent: page,
      pr,
      n,
      positions: parent.positions,
    });
    this.loadReview(loading, cx, async (api, task) => {
      const batch = await api.files(pr, n);
      if (!this.current(loading)) {
        return;
      }
      const next = by > 0 ? batch[0] : batch.at(-1);
      if (!next) {
        throw new Error("No more files available.");
      }
      loading.parent = parent.parent;
      loading.files = batch;
      loading.loading = false;
      this.goToFile(loading, next, task);
    });
  }

  edit(pr: Detail, cx: Context, anchor?: Anchor | null, existing?: Draft) {
    const draft = existing ? { ...existing } : { body: "", anchor, id: `${Date.now()}-${Math.random()}` };
    const parent = this.page;
    if (!parent) {
      return;
    }
    const range = parent.kind === "diff" ? visualLines(parent.visual ?? parent.at, parent.at) : undefined;
    const page: NewPage = { kind: "edit", title: `#${pr.number} · Local draft`, parent, pr, draft, range };
    this.show(page, cx);
    this.input.focus();
  }

  editor() {
    return this.page?.kind === "diff" ? this.fileInput : this.page?.kind === "link" ? this.linkInput : this.input;
  }

  leaveInput(cx: Context) {
    this.typing = false;
    this.nav.normal();
    this.nav.restoreFocus(this.editor());
    cx.notify();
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
    if (page?.kind === "batch" && page.result) {
      return this.refresh(cx, false, page.result);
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
    if (!this.current(page) || page.posting || page.error) {
      return;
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
    page.posting = true;
    cx.notify();
    cx.spawn(async (task) => {
      try {
        if (this.current(page)) {
          await publish(review, task);
        }
      } catch (error) {
        if (this.current(page)) {
          page.error = `${error} Check ${toAgent ? "the agent" : "GitHub"} before retrying.`;
        }
      } finally {
        if (!toAgent) {
          this.session.invalidateReads();
        }
        for (const key of keys) {
          this.sending.delete(key);
        }
        page.posting = false;
        task.notify();
      }
    });
  }

  post(page: PageOf<"confirm">, cx: Context) {
    const { pr, draft } = page;
    this.submit(page, cx, async (review, task) => {
      await this.client(page).post(pr, draft, () => review.checkDraft(pr.number, draft));
      review.remove(pr.number, draft);
      if (this.current(page)) {
        const parent = page.parent.parent;
        parent.note = `Posted on #${pr.number}`;
        this.show(parent, task);
      }
    });
  }

  reviewPage(page: Page, cx: Context) {
    if (!page.pr || !this.current(page) || page.posting || page.loading || page.error) {
      return;
    }
    if (!["detail", "files", "diff", "conversation", "edit"].includes(page.kind)) {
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
    this.show({ kind: "review", title: `#${page.pr.number} · Review`, pr: page.pr, parent }, cx);
  }

  // Load on demand, including drafts saved before this visit. A failed
  // lookup or Back during a request returns to the review without edits.
  jump(page: PageOf<"review">, anchor: Anchor, cx: Context) {
    const { pr } = page;
    let detail = page.parent;
    while (detail && detail.kind !== "detail") {
      detail = detail.parent;
    }
    if (!detail) {
      return;
    }
    const overview = detail;
    const list: PageOf<"files"> = preparePage({
      kind: "files",
      files: [],
      parent: page,
      pr,
      n: 1,
      title: `#${pr.number} · Changes`,
      positions: (overview.positions ??= new Map()),
    });
    this.loadReview(list, cx, async (api, task) => {
      for (let n = 1; n <= 30; n++) {
        const files = await api.files(pr, n);
        if (!this.current(list)) {
          return;
        }
        const file = files.find((f) => f.filename === anchor.path);
        if (file?.patch) {
          list.n = n;
          list.files = files;
          list.loading = false;
          list.parent = overview;
          list.at = this.rows(list).findIndex((r) => r.file === file);
          const diff = this.diff(list, file, task);
          diff.fromReview = page;
          const at = diff.rows.findIndex((r) => (anchor.side === "LEFT" ? r.oldLine : r.newLine) === anchor.line);
          if (at >= 0) {
            diff.at = at;
            diff.top = Math.max(0, at - 3);
          }
          return;
        }
        if (files.length < 100 || n * 100 >= pr.changedFiles || file) {
          break;
        }
      }
      throw new Error("No patch available for this comment.");
    });
  }

  deliver(page: PageOf<"deliver">, cx: Context) {
    const { pr, drafts, target } = page;
    this.submit(page, cx, async (review, cx) => {
      const recheck = () => review.checkNotes(pr.number, drafts);
      recheck();
      if (target) {
        await sendNotes(target, handoff(pr, drafts), this.execFor(page), deliveryHost);
      } else {
        await this.client(page).postReview(pr, drafts, recheck);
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
      } else if (!page.onBack && page.rows[page.at]?.anchor) {
        page.visual = page.at;
      } else {
        page.note = "Choose a code line first.";
      }
    } else if (["comment", "pick", "type"].includes(key)) {
      if (page.onBack || !page.rows[page.at]?.anchor) {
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
  rangeCards(page: PageOf<"list">, rows: Array<PullRow>) {
    const cards = rows.flatMap((row) => (row.pr?.state === "OPEN" ? [row.pr] : []));
    const pinned = page.range?.cards;
    if (pinned && (cards.length !== pinned.length || cards.some((pr, i) => pr !== pinned[i]))) {
      page.range = undefined;
      page.note = "PR list changed. Select again.";
      page.warning = true;
      return;
    }
    return cards;
  }

  selectPulls(page: PageOf<"list">, key: string, cx: Context) {
    const painted = page.selection.listIds;
    if (page.loading || page.error || !painted) {
      return;
    }
    const rows = listRows(this);
    const cards = this.rangeCards(page, rows);
    if (!cards) {
      return cx.notify();
    }
    const ids = cards.map((pr) => `pr:${pr.number}`);
    const range = page.range;
    if (!range) {
      if (
        key !== "visual" ||
        !cards.length ||
        rows.length !== painted.length ||
        rows.some((row, i) => rowId(row) !== painted[i])
      ) {
        return;
      }
      const at = page.selection.chosen(rows, page.at);
      if (!at) {
        return;
      }
      // Starting on a group heading makes v G useful from the top of the list.
      const start = at.heading ? rows.slice(page.at + 1).find((row) => row.pr?.state === "OPEN") : at;
      const anchor = start ? ids.indexOf(rowId(start)) : -1;
      if (anchor < 0) {
        return;
      }
      page.range = { kind: "pull", rows: ids, cards, anchor, cursor: anchor };
    } else if (["visual", "cancel", "back"].includes(key)) {
      page.range = undefined;
    } else if (key === "skip") {
      const skip = new Set(range.skipped);
      const id = ids[range.cursor];
      if (!skip.delete(id)) {
        skip.add(id);
      }
      range.skipped = [...skip];
    } else if (key === "merge-options" || key === "close-selection") {
      const selected = new Set(selectedRows(range));
      if (!selected.size) {
        return;
      }
      const pulls = cards.filter((_, i) => selected.has(ids[i]));
      page.range = undefined;
      const merge = key === "merge-options";
      return this.load(
        {
          kind: "batch",
          done: 0,
          title: merge ? "Merge selected PRs" : "Close PRs on GitHub?",
          parent: page,
          method: merge ? undefined : "close",
        },
        cx,
        async (api) => ({ plan: await planBatch(api, pulls, merge) }),
      );
    } else {
      range.cursor = listIndex(range.cursor, key, ids.length);
    }
    if (page.range) {
      page.at = painted.indexOf(ids[page.range.cursor]);
      this.reveal = true;
    }
    cx.notify();
  }

  submitBatch(page: PageOf<"batch">, cx: Context) {
    const { plan, method } = page;
    if (!plan || !method || page.result) {
      return;
    }
    this.submit(page, cx, async (_review, cx) => {
      const count = plan.pulls.length;
      const verb = method === "close" ? "Closed" : "Merged";
      try {
        await publishBatch(
          this.client(page),
          plan,
          method,
          (index) => {
            page.done = index;
            page.note = `${method === "close" ? "Closing" : "Merging"} #${plan.pulls[index].number} · ${index + 1} / ${count}`;
            cx.notify();
          },
          (ms) => cx.sleep(ms),
        );
        page.done = count;
        page.result = `${verb} ${count} of ${count} PRs.`;
      } catch (error) {
        page.warning = true;
        page.result = `${verb} ${page.done} of ${count}. Stopped at #${plan.pulls[page.done].number}. ${error} Check GitHub before retrying.`;
      }
      if (this.current(page)) {
        page.title = "Batch result";
        page.note = page.result;
        page.at = 0;
        page.selection.resetList();
        this.reveal = true;
      }
    });
  }

  confirmAction(operation: PullAction, cx: Context) {
    this.show(
      {
        kind: "confirm-action",
        title:
          operation.kind === "create"
            ? "Create GitHub stack?"
            : operation.kind === "append"
              ? `Add to stack #${operation.stack}?`
              : `${mergeMethods[operation.method]}?`,
        parent: this.page,
        operation,
      },
      cx,
    );
  }

  publish(page: PageOf<"confirm-action">, cx: Context) {
    this.submit(page, cx, async (_review, cx) => {
      const note = await publishAction(this.client(page), page.operation, (ms) => cx.sleep(ms));
      if (this.current(page)) {
        this.refresh(cx, false, note);
      }
    });
  }

  switchTab(page: Page, tab: number, cx: Context) {
    if (!this.current(page)) {
      return;
    }
    if (tab === 1 && page.kind === "detail" && page.pr) {
      this.files(page.pr, 1, cx);
    }
    if (tab === 0 && page.kind === "files") {
      this.back(cx);
    }
  }

  rows(page: Page): Array<PullRow> {
    if (page.loading || page.posting) {
      return [];
    }
    if (page.error && !["edit", "link"].includes(page.kind)) {
      return [row(page.parent ? "Go back" : "Retry", (cx) => (page.parent ? this.back(cx) : this.refresh(cx)))];
    }
    switch (page.kind) {
      case "ready":
        return [];
      case "list":
        return listRows(this);
      case "batch":
        return batchRows(this, page);
      case "detail":
        return overviewRows(this, page);
      case "stack":
        return stackRows(this, page);
      case "merge":
        return mergeRows(this, page);
      case "confirm-action":
        return confirmationRows(this, page);
      case "link":
        return linkRows(this, page);
      case "conversation":
        return conversationRows(this, page);
      case "files":
        return fileRows(this, page);
      case "diff":
        return page.rows;
      case "edit":
        return editorRows(this, page);
      case "confirm":
        return confirmDraftRows(this, page);
      case "review":
        return reviewRows(this, page);
      case "deliver":
        return deliveryRows(this, page);
      case "agents":
        return agentRows(this, page);
    }
  }

  pick(page: Page, index: number, cx: Context, clickedId?: string) {
    if (!this.current(page) || page.posting || page.loading) {
      return;
    }
    if (page.kind === "list" && page.range) {
      return;
    }
    if (page.kind !== "diff" && !page.selection.listIds) {
      return;
    }
    const rows = this.rows(page);
    // A report can insert a row and a draft can disappear. Resolve
    // against the row we drew, never whatever happens to occupy its index.
    const item =
      page.kind === "diff"
        ? rows[index]
        : clickedId !== undefined
          ? rows.find((r) => rowId(r) === clickedId)
          : page.selection.chosen(rows, index);
    if (!item) {
      return;
    }
    if (page.kind === "diff" && page.visual !== undefined) {
      if (item.anchor) {
        page.at = index;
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
    page.onBack = false;
    page.at = page.kind === "diff" ? index : (page.selection.listIds?.indexOf(rowId(item)) ?? index);
    this.reveal = true;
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

  navigate(key: string, cx: Context) {
    const page = this.page;
    if (this.typing || page?.posting) {
      return;
    }
    if (key === "close-list") {
      if (page?.kind !== "list" || !this.current(page)) {
        return;
      }
      if (!page.range) {
        return this.nav.close();
      }
      key = "close-selection";
    }
    if (page?.kind === "list" && this.current(page) && (key === "visual" || page.range)) {
      return this.selectPulls(page, key, cx);
    }
    if (key === "skip" || key === "close-selection") {
      return;
    }
    if (key === "merge-options") {
      if ((page?.kind !== "detail" && page?.kind !== "stack") || !this.current(page)) {
        return;
      }
      const index = page.selection.listIds?.indexOf(key) ?? -1;
      if (index >= 0) {
        this.pick(page, index, cx, key);
      }
      return;
    }
    if (page && key === "browse-files" && this.current(page) && !page.loading && !page.error) {
      if (page.kind === "detail" && page.pr) {
        return this.files(page.pr, 1, cx);
      }
      if (page.kind === "files" && page.files?.length) {
        this.goToFile(page, this.rows(page)[page.at]?.file ?? page.files[0], cx);
        if (this.page?.kind === "diff") {
          this.browse(this.page, key, cx);
        }
        return;
      }
    }
    if (page?.kind === "diff") {
      if (key === "previous-file" || key === "next-file") {
        return this.stepFile(page, key === "next-file" ? 1 : -1, cx);
      }
      if (key === "previous-hunk" || key === "next-hunk") {
        return this.stepHunk(page, key === "next-hunk" ? 1 : -1, cx);
      }
      if (key === "browse-files" || page.browsing !== undefined) {
        return this.browse(page, key, cx);
      }
    }
    if (
      page?.kind === "diff" &&
      this.current(page) &&
      (key === "visual" ||
        key === "comment" ||
        (page.visual !== undefined && !["left", "right", "review"].includes(key)))
    ) {
      return this.visual(page, key, cx);
    }
    if (page && key === "review") {
      return this.reviewPage(page, cx);
    }
    if (key === "cancel" || key === "back") {
      return this.back(cx);
    }
    if (!page || !this.current(page)) {
      return;
    }
    if (
      ["previous-file", "next-file", "previous-hunk", "next-hunk", "browse-files", "visual", "comment"].includes(key)
    ) {
      return;
    }
    // The header stays mounted while a child loads. Keep its selection
    // separate so a response or a reordered list cannot redirect Enter.
    if (page.parent && (key === "first" || (["up", "page-up"].includes(key) && (page.loading || page.at <= 0)))) {
      page.onBack = true;
      cx.notify();
      return;
    }
    if (page.onBack) {
      if (key === "pick") {
        return this.back(cx);
      }
      if (page.loading || !["down", "right", "page-down", "last"].includes(key)) {
        return;
      }
      page.onBack = false;
      page.at = 0;
      this.reveal = true;
      cx.notify();
      if (key === "down" || key === "right") {
        return;
      }
    }
    if (page.loading) {
      return;
    }
    const diff = page.kind === "diff";
    if (key === "type") {
      if (page.kind === "link") {
        this.linkInput.focus();
      } else if (page.kind === "edit") {
        this.input.focus();
      } else if (diff) {
        this.pick(page, page.at, cx);
      } else if (page.pr && ["detail", "conversation", "files"].includes(page.kind)) {
        this.edit(page.pr, cx, page.anchor);
      }
      return;
    }
    if (key === "pick") {
      return this.pick(page, page.at, cx);
    }
    if (!diff && (key === "left" || key === "right")) {
      if (page.selection.listIds?.includes("tabs")) {
        page.at = page.selection.listIds.indexOf("tabs");
        page.tab = key === "left" ? 0 : 1;
        this.reveal = true;
      } else if (key === "left" && page.parent) {
        page.onBack = true;
      } else {
        const count = page.selection.listIds?.length ?? 0;
        page.at = listIndex(page.at, key === "right" ? "down" : "up", count);
        this.reveal = true;
      }
    } else if (diff && (key === "left" || key === "right")) {
      this.pan(page, Math.min(this.panLimit(page), page.pan) + (key === "left" ? -48 : 48), cx);
      return;
    } else {
      const height = (diff ? this.lines : page.cardSizes ? this.cards : this.scroll)?.viewport_size().height || 400;
      const direction = key === "page-up" ? -1 : key === "page-down" ? 1 : 0;
      const step =
        direction && page.cardSizes
          ? cardStep(page.cardSizes, page.at, height, direction)
          : direction * Math.max(1, Math.floor(height / (diff ? patchHeight() : 54)));
      const count = diff ? page.rows.length : page.selection.listIds?.length;
      if (!count) {
        return;
      }
      page.at = listIndex(page.at + step, key, count);
      this.reveal = true;
    }
    cx.notify();
  }

  stepHunk(page: PageOf<"diff">, by: -1 | 1, cx: Context) {
    if (!this.current(page)) {
      return;
    }
    if (this.typing) {
      this.leaveInput(cx);
    }
    const here = page.hunks.filter((start) => start <= page.at).length - 1;
    const start = page.hunks[here + by];
    if (start === undefined) {
      return;
    }
    this.nav.select();
    page.onBack = false;
    page.visual = undefined;
    page.note = undefined;
    page.at = start + 1;
    page.browsing = undefined;
    page.top = start;
    this.reveal = true;
    cx.notify();
  }

  fileColumn(page: PageOf<"diff">) {
    return this.columnWidth && (page.browsing || page.parent.files.length > 1) ? this.columnWidth : 0;
  }

  fileCount(page: PageOf<"diff">) {
    const count = (page.browsing?.matches ?? page.parent.files).length;
    if (this.fileColumn(page)) {
      const height = this.fileScroll.viewport_size().height;
      return Math.min(count, Math.max(1, Math.floor(height / FILE_HEIGHT)));
    }
    if (page.browsing !== undefined) {
      return Math.min(count, this.short ? 3 : 8);
    }
    return count < 2 || this.short ? 0 : Math.min(count, 3);
  }

  pan(page: PageOf<"diff">, x: number, cx: Context) {
    if (!this.current(page)) {
      return;
    }
    page.pan = Math.max(0, Math.min(x, this.panLimit(page)));
    cx.notify();
  }

  panLimit(page: PageOf<"diff">) {
    const size = Math.max(12, settings().font_size - 1);
    const gutter = Math.max(25, Math.ceil(page.digits * (size - 1) * 0.7));
    return Math.max(0, Math.ceil(page.columns * size * 0.72) + 2 * gutter + 55 - (this.patchWidth ?? 300));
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
    const visit = activeVisit();
    if (visit?.key !== this.visit?.key) {
      this.reset(visit);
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
      this.rangeCards(page, rows);
    }
    const whistle = shared("whistle");
    const keys = whistle?.field === "prs" ? whistle.navigation : undefined;
    // Publish hints for the same row we draw, including after a refresh or reorder.
    const previous = page?.at;
    if (page && rows.length && page.kind !== "diff") {
      page.at = page.selection.reconcile(rows, page.at, rowId);
    }
    if (this.nav.enabled) {
      const view = page && this.nav.inside ? viewContext(page, rows) : null;
      const previous = shared("nix-whistle.pr-view");
      if (
        view?.page !== previous?.page ||
        view?.lines !== previous?.lines ||
        view?.pulls !== previous?.pulls ||
        view?.action !== previous?.action ||
        view?.row !== previous?.row ||
        view?.hunks !== previous?.hunks
      ) {
        setShared("nix-whistle.pr-view", view);
      }
    }
    return renderPanel(this, { visit, page, rows, keys, desktop: whistle?.desktop, previous, sessionColor }, t);
  }
}
