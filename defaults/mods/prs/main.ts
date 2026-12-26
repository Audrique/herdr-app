import { discoverCheckout, urlFor } from "./checkout.js";
import type { Context, AsyncContext, Color } from "gpui-kit";
import type { Theme, LayoutNode, Shared } from "../../frontend.js";
import type { Detail, FileChange, Comment, Anchor, Draft, Stack, Activity, PullRow } from "../../types/pulls.js";
import type { BatchMethod, BatchPlan, MergeOptions, PullAction } from "./actions.js";
import type { VisualSelection } from "./visual-lines.js";

type Visit = NonNullable<ReturnType<typeof context>>;
type Agent = Awaited<ReturnType<typeof knownAgents>>[number];
type Action = (cx: Context) => void;
type Navigation = Shared["whistle"]["navigation"];
const FILE_HEIGHT = 24;
interface PageState {
  title?: string;
  parent?: Page | null;
  at?: number;
  selection?: ListSelection<PullRow>;
  pr?: Detail;
  error?: string | null;
  note?: string;
  warning?: boolean;
  loading?: boolean;
  refreshing?: boolean;
  recent?: boolean;
  posting?: boolean;
  reports?: string;
  nextRefresh?: number;
  working?: boolean;
  onBack?: boolean;
  tab?: number;
  groups?: Array<Array<Comment>> | null;
  anchor?: Anchor;
  positions?: Map<string, ReadingPosition>;
  visual?: number;
  cardSizes?: Array<number>;
}
type NewPage = PageState &
  (
    | { kind: "ready" }
    | { kind: "list"; range?: VisualSelection<"pull"> & { cards: Array<Detail> } }
    | { kind: "batch"; plan?: BatchPlan; method?: BatchMethod; done?: number; result?: string }
    | { kind: "link" }
    | { kind: "detail"; activity?: Activity | null }
    | { kind: "stack"; member: number; key: string; current?: number }
    | { kind: "merge"; layers: Array<Detail>; options?: MergeOptions; queueOnly?: boolean; reason?: string }
    | { kind: "confirm-action"; operation: PullAction }
    | { kind: "conversation"; pr: Detail; anchor?: Anchor; code?: string }
    | { kind: "files"; pr: Detail; n: number; files?: Array<FileChange> }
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
    | { kind: "edit"; pr: Detail; draft: Draft; range?: ReturnType<typeof visualLines> }
    | { kind: "confirm"; pr: Detail; draft: Draft; parent: PageOf<"edit"> }
    | { kind: "agents"; pr: Detail; drafts: Array<Draft>; agents?: Array<Agent> }
    | { kind: "review"; pr: Detail }
    | { kind: "deliver"; pr: Detail; drafts: Array<Draft>; target: Recipient | null; parent: PageOf<"review"> }
  );
type ReadingPosition = { at: number; top: number; pan: number };
type Page = NewPage & { at: number; selection: ListSelection<PullRow> };
type PageOf<K extends NewPage["kind"]> = Page & { kind: K };
type Request = (
  api: ReturnType<typeof github> | null,
  task: AsyncContext,
) => Promise<void> | Promise<Partial<NewPage> | undefined>;

import { View, div, list as measuredList, svg } from "gpui-kit";
import {
  h_flex,
  v_flex,
  Input,
  InputState,
  ScrollHandle,
  Scrollbar,
  Textarea,
  TextareaState,
  VirtualListScrollHandle,
  v_virtual_list,
} from "gpui-base";
import {
  checking,
  exec,
  focused,
  knownAgents,
  layout,
  panes,
  run,
  settings,
  setShared,
  shared,
  spaces,
  terminals,
  theme,
  window,
} from "herdr";
import { dialogShortcut, listIndex, ListSelection } from "./dialog-keys.js";
import {
  mergeLayers,
  mergeMethods,
  mergeOptions,
  methodsFor,
  planBatch,
  publishAction,
  publishBatch,
} from "./actions.js";
import { ListCache, POLL_INTERVAL, ReviewCache } from "./cache.js";
import { paintRow } from "./cards.js";
import { cardSizes, cardStep } from "./card-list.js";
import { emphasize, readingCenter } from "./diff.js";
import type { PatchLine } from "./diff.js";
import { commonDirectory, FileBrowser, fileBatches } from "./file-browser.js";
import { Utility } from "./utility.js";
import { fieldOutline } from "./field-outline.js";
import {
  checkStatus,
  github,
  lineThreads,
  linkNumber,
  matches,
  mergeStatus,
  patchRows,
} from "./github.js";
import {
  Review,
  checkoutPulls,
  handoff,
  location,
  neighbors,
  rangeAnchor,
  reported,
  sessionStacks,
  trackedBy,
} from "./review.js";
import { recipient, sendNotes } from "./delivery.js";
import type { Recipient } from "./delivery.js";
import { selectedRows, visualLines, VISUAL_ACCENT, VISUAL_BACKGROUND, VISUAL_SECONDARY } from "./visual-lines.js";

function visible(node: LayoutNode | undefined): boolean {
  if (!node || node.hidden) {
    return false;
  }
  if (node.type === "block") {
    return node.id === "prs" && node.content?.mod === "prs";
  }
  const children = node.children ?? [];
  if (node.type === "stack") {
    return visible(children.find((c) => !c.hidden && c.id === node.active) ?? children.find((c) => !c.hidden));
  }
  return children.some(visible);
}

function context() {
  if (checking() || !window()?.visible || !visible(layout())) {
    return;
  }
  const space = spaces().find((s) => s.active);
  const f = focused();
  const pane = panes().find((p) => p.pane === f?.pane);
  const cwd = pane?.cwd || f?.cwd || space?.folder;
  if (
    !space ||
    space.machine ||
    !cwd ||
    !pane?.terminal ||
    !f ||
    f.shown ||
    f.space !== space.id ||
    pane.tab !== f.tab
  ) {
    return;
  }
  return {
    space,
    cwd,
    key: JSON.stringify([shared("layout"), space.id, pane.tab, pane.pane, pane.terminal, cwd, pane.branch]),
  };
}

const row = (
  title: string,
  action: Action | null,
  subtitle?: string | null,
  tag?: string | null,
  id = `action:${title}`,
) => ({ title, action, subtitle, tag, id });
const rowId = (item: PullRow) => item.id ?? (item.heading ? `heading:${item.heading}` : `text:${item.text}`);
const prose = (text: string) => ({ text });
const patchHeight = () => Math.ceil(Math.max(12, settings().font_size - 1) * 1.8);

const previousPage = (page: Page) => (page.kind === "diff" && page.fromReview) || page.parent;
const staleNotes = (pr: Detail, drafts: Array<Draft>) =>
  drafts.some((draft) => draft.anchor && !matches(draft.anchor, pr));

function backLabel(parent: Page) {
  switch (parent.kind) {
    case "list":
      return "PRs";
    case "detail":
      return parent.title ?? "Overview";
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
// Short blocks keep long descriptions and reviews reachable with row motions.
function paragraphs(body: string, id: string) {
  return body
    .trim()
    .split(/\n\s*\n/)
    .flatMap((p) => p.match(/[\s\S]{1,280}(?:\s|$)|[\s\S]{1,280}/gu) ?? [])
    .map((text, i) => ({ text: text.trim(), id: `${id}:${i}` }));
}
function commentRows(id: string, author: string | undefined, tag: string, body: string | undefined, reply = false) {
  const [first, ...rest] = paragraphs(body || "", id);
  return [{ id, author: author || "unknown", tag, text: first?.text, reply }, ...rest];
}

const summary = (pr: Detail) => `${pr.headRefName} → ${pr.baseRefName}  ·  @${pr.author?.login ?? "unknown"}`;
const label = (pr: Detail) => `#${pr.number}  ${pr.title}`;
function editHint(text: string) {
  const key = shared("whistle")?.welcome?.type ?? "i";
  return key ? `${text} · ${key} to edit` : text;
}
const shortcut = (key: string | undefined, action: string) => (key ? `${key}  ${action}` : "");
const tooltip = (action: string, key?: string) => (key ? `${action} · ${key}` : action);
const hints = (...actions: Array<string>) => actions.filter(Boolean).join("  ·  ");
function stackCount({ layers, size }: Stack, noun: string) {
  return layers.length < size ? `${layers.length} of ${size} loaded` : `${size} ${noun}${size === 1 ? "" : "s"}`;
}

export default class PullRequests extends View {
  cache = new ReviewCache();
  lists = new ListCache();
  declare nav: Utility;
  declare sending: Set<string>;
  declare page: Page | null;
  declare typing?: boolean;
  declare scroll: ScrollHandle;
  declare cards: VirtualListScrollHandle;
  declare lines: VirtualListScrollHandle;
  declare fileScroll: VirtualListScrollHandle;
  declare patchWidth?: number;
  declare input: TextareaState;
  declare linkInput: InputState;
  declare fileInput: InputState;
  declare review: Review | null;
  declare visit?: Visit | null;
  declare pulls: Array<Detail>;
  folded = new Set<"session" | "repository">();
  declare reveal: boolean;
  declare short?: boolean;
  declare narrow?: boolean;
  declare columnWidth?: number;

  init(_props: unknown, cx: AsyncContext) {
    this.nav = new Utility("prs", cx, (key, cx) => this.navigate(key, cx));
    this.sending = new Set();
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
        this.review!.save(page.pr.number, page.draft);
        page.error = null;
      } catch (error) {
        page.error = `Not saved: ${error}`;
      }
      cx.notify();
    });
  }

  // A visit owns its requests, even if we leave and return to the same cwd.
  current(page: NewPage | null): this is this & { visit: Visit; page: Page } {
    return !!this.visit && this.page === page && this.visit.key === context()?.key;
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
        const linked = new Set(this.review!.rows(this.pulls).map((row) => row.number));
        if (page.operation.layers.some((pr) => !linked.has(pr.number))) {
          throw new Error("Session links changed. Review the stack again.");
        }
      }
      return exec(...args);
    };
  }

  client(page: NewPage) {
    return github(this.execFor(page), this.review!.repo);
  }

  reset(visit: Visit | null | undefined) {
    this.cache = new ReviewCache();
    if (this.typing) {
      this.editor().blur();
    }
    this.visit = visit;
    this.review = null;
    this.pulls = [];
    this.folded.clear();
    this.page = visit ? { kind: "ready", at: 0, selection: new ListSelection() } : null;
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
    this.page = page as Page;
    page.at ??= 0;
    page.selection ??= new ListSelection();
    if (!page.refreshing) {
      this.reveal = true;
    }
    if (page.kind === "edit") {
      this.input.set_value(page.draft.body);
    }
    cx.notify();
  }

  load(page: NewPage, cx: Context, request: Request) {
    page.loading = !page.refreshing;
    this.show(page, cx);
    cx.spawn(async (cx) => {
      try {
        const api = this.review ? this.client(page) : null;
        const read =
          api && (page.kind === "detail" || page.kind === "files")
            ? this.cache.forPage(api, () => this.current(page))
            : api;
        const result = await request(read, cx);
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
    const visit = context();
    if (!visit || this.visit?.key !== visit.key) {
      this.reset(null);
      cx.notify();
      return;
    }
    if (page.kind === "ready") {
      return this.refresh(cx);
    }
    if (page.kind !== "list" || page.range || page.loading || page.refreshing || page.error || !this.review) {
      return;
    }
    const working = visit.space.status === "working";
    const finished = page.working && !working;
    page.working = working;
    const reports = reported(visit.space, panes(), terminals(), this.review.repo);
    if (finished || JSON.stringify([...reports]) !== page.reports || Date.now() >= page.nextRefresh!) {
      this.refresh(cx, true);
    }
  }

  refresh(cx: Context, automatic = false, note?: string) {
    const visit = context();
    if (!visit || this.visit?.key !== visit.key || !this.page || this.page.refreshing || this.page.loading) {
      return;
    }
    const previous = this.page;
    const page: NewPage = {
      kind: "list",
      title: "Pull requests",
      note,
      at: 0,
      working: visit.space.status === "working",
    };
    if (previous.kind === "list" && this.review) {
      page.selection = previous.selection;
      page.at = previous.at;
      page.refreshing = true;
    }
    this.load(page, cx, async (_api, task) => {
      // Guard every command, including branch discovery and pagination, even
      // if the user visits a child and returns to this same list mid-request.
      const active = () => (page.loading || page.refreshing) && this.current(page);
      const run = (...args: Parameters<typeof exec>) => {
        if (!active()) {
          throw new Error("List refresh cancelled.");
        }
        return exec(...args);
      };
      const { repo, branch } = await discoverCheckout(run, visit.cwd);
      if (!active()) {
        return;
      }
      if (!automatic || this.review?.repo !== repo) {
        this.cache = new ReviewCache();
      } else {
        this.cache.reset();
      }
      if (this.review?.repo !== repo) {
        this.pulls = [];
        this.folded.clear();
        page.selection!.resetList();
        page.at = 0;
      }
      const review = new Review(localStorage, visit.space.id, repo);
      this.review = review;
      const reports = reported(context()!.space, panes(), terminals(), repo);
      review.associate(reports);
      page.reports = JSON.stringify([...reports]);
      const signature = () =>
        JSON.stringify([
          visit.key,
          repo,
          branch,
          visit.space.status,
          page.reports,
          review.rows([]).map(({ number }) => number),
        ]);
      const recent = previous.kind === "ready" && this.lists.resume(signature());
      if (recent) {
        this.pulls = recent.pulls;
        if (Date.now() < recent.expires) {
          page.nextRefresh = recent.expires;
          page.recent = true;
          return;
        }
      }
      this.lists.clear();
      page.loading = false;
      page.refreshing = true;
      task.notify();

      const api = github(run, repo);
      const cached = new Map(this.pulls.map((pr) => [pr.number, pr]));
      let updated = false;
      try {
        const open = await api.openPulls();
        if (!active()) {
          return;
        }
        review.associate(checkoutPulls(branch, open, repo), "Checkout");
        this.pulls = open;
        updated = true;
      } catch (error) {
        if (!active()) {
          return;
        }
        page.warning = true;
        page.note = `${this.pulls.length ? "Showing previous results. " : ""}Cannot update open PRs. Check gh auth status. ${error}`;
      }
      const linked = review.rows(this.pulls);
      const pending: Array<number> = [];
      for (const { number, pr } of linked) {
        // Open cards include current membership in the same list request.
        // They are not full Overviews. Keep the REST readback after a write.
        if (updated && !note && pr?.stack !== undefined) {
          continue;
        }
        const old = cached.get(number);
        // Keep native stack metadata and avoid fetching every historical
        // PR on each poll. An open PR disappearing needs its final state.
        if ((automatic || recent) && updated && old && this.lists.reusable(old, pr)) {
          this.remember(old, false);
        } else {
          if (!pr && old) {
            this.remember(old, false);
          }
          pending.push(number);
        }
      }
      task.notify();
      for (const number of pending.reverse()) {
        try {
          const pr = await api.pull(number);
          if (!active()) {
            return;
          }
          this.cache.remember(pr);
          this.remember(pr);
        } catch {
          if (!active()) {
            return;
          }
          updated = false;
          page.warning = true;
          page.note ??= "Some session details unavailable. Open a PR to retry.";
        }
        task.notify();
      }
      const completed = Date.now();
      page.nextRefresh = completed + POLL_INTERVAL;
      if (updated && active()) {
        this.lists.save(signature(), this.pulls, completed);
      }
    });
  }

  linkForm(cx: Context) {
    this.linkInput.set_value("");
    this.show({ kind: "link", title: "Link pull request", parent: this.page }, cx);
    this.linkInput.focus();
  }

  link(page: Page, cx: Context, value = this.linkInput.value()) {
    if (!this.current(page) || page.loading) {
      return;
    }
    let number: number;
    try {
      number = linkNumber(value, this.review!.repo);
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
      const pr = await api!.pull(number);
      if (!this.current(page)) {
        return;
      }
      this.review!.update(number, (item) => {
        item.reason = "Pinned";
      });
      this.cache.remember(pr);
      this.remember(pr);
      const list = page.parent!;
      this.folded.delete("session");
      list.selection.resetList();
      list.at = this.listRows().findIndex((r) => r.id === `pr:${number}`);
      this.show(list, task);
    });
  }

  remember(pr: Detail, verified = true) {
    if (verified) {
      this.lists.mark(pr);
    }
    this.pulls = [...this.pulls.filter((p) => p.number !== pr.number), pr];
  }

  invalidateReads() {
    this.cache = new ReviewCache();
    this.lists = new ListCache();
  }

  open(number: number, cx: Context, refresh = false) {
    if (refresh) {
      this.invalidateReads();
    }
    const parent = this.page?.kind === "detail" && this.page.pr?.number === number ? this.page.parent : this.page;
    const page: NewPage = { kind: "detail", title: `#${number}`, parent, at: 1 };
    this.load(page, cx, async (api) => {
      const pr = await api!.pull(number);
      if (!this.current(page)) {
        return;
      }
      this.remember(pr);
      const [activity, groups] = await Promise.all([
        api!.activity(pr).catch(() => null),
        api!.conversation(pr).catch(() => null),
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
        this.remember(checked);
        this.cache.remember(checked);
        return { pr: checked, activity, groups };
      }
      return { pr, activity, groups };
    });
  }

  files(pr: Detail, n: number, cx: Context) {
    const parent = this.page!.kind === "files" ? this.page!.parent : this.page;
    const positions = (parent!.positions ??= new Map());
    this.load(
      { kind: "files", title: `#${pr.number} · Changes`, parent, pr, n, at: 2, positions },
      cx,
      async (api) => ({
        files: await api!.files(pr, n),
      }),
    );
  }

  diff(pr: Detail, file: FileChange, cx: Context, parent = this.page as PageOf<"files">) {
    const groups = parent.parent!.groups ?? [];
    const saved = parent.positions?.get(file.filename);
    const rows = emphasize(patchRows(pr, file)).flatMap<PatchLine>((r) => {
      if (!r.anchor) {
        return [r];
      }
      const threads = lineThreads(groups, r.anchor);
      if (!threads.length) {
        return [r];
      }
      const first = threads[0][0];
      const count = threads.reduce((n, group) => n + group.length, 0);
      return [
        r,
        {
          text: `${count} ${count === 1 ? "comment" : "comments"}  ·  @${first.user?.login ?? "unknown"}`,
          code: r.text,
          threads,
          line: r.anchor,
        },
      ];
    });
    // Measure both sides once. Deletion-only hunks can have much larger
    // line numbers on the old side than any line in the new file.
    let maxLine = 0,
      columns = 0;
    for (const r of rows) {
      maxLine = Math.max(maxLine, r.oldLine ?? 0, r.newLine ?? 0);
      if (r.anchor) {
        columns = Math.max(columns, r.text.replaceAll("\t", "    ").replaceAll(/[\u0100-\uFFFF]/g, "  ").length);
      }
    }
    if (!file.patch) {
      rows[0] = { text: "No patch · binary or too large" };
    }
    this.show(
      {
        kind: "diff",
        parent,
        file,
        title: file.filename,
        revealFile: true,
        pr,
        rows,
        hunks: rows.flatMap((r, i) => (r.text.startsWith("@@ ") && !r.threads && rows[i + 1]?.anchor ? [i] : [])),
        digits: String(maxLine).length,
        columns,
        pan: saved?.pan ?? 0,
        top: saved?.top ?? 0,
        at:
          saved?.at ??
          Math.max(
            0,
            rows.findIndex((r) => r.anchor),
          ),
      },
      cx,
    );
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
      page.browsing = new FileBrowser(page.parent.n, page.parent.files!, page.file);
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
          return Promise.resolve(page.parent.files!);
        }
        const api = this.cache.forPage(this.client(page), active);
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
    const next = (browser?.matches ?? page.parent.files!).find((file) => file.filename === filename);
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
    this.diff(list.pr, file, cx, list);
  }

  // Keep the file list as the single Back destination. Even across a
  // GitHub page boundary, reveal the file currently being read on return.
  stepFile(page: PageOf<"diff">, by: -1 | 1, cx: Context) {
    if (!this.current(page)) {
      return;
    }
    const { pr, parent, file } = page;
    const files = parent.files!;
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
    const loading: NewPage = {
      kind: "files",
      title: `#${pr.number} · Changes`,
      parent: page,
      pr,
      n,
      positions: parent.positions,
    };
    this.load(loading, cx, async (api) => {
      const batch = await api!.files(pr, n);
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
      this.goToFile(loading as PageOf<"files">, next, cx);
    });
  }

  edit(pr: Detail, cx: Context, anchor?: Anchor | null, existing?: Draft) {
    const draft = existing ? { ...existing } : { body: "", anchor, id: `${Date.now()}-${Math.random()}` };
    const parent = this.page;
    const range = parent?.kind === "diff" ? visualLines(parent.visual ?? parent.at, parent.at) : undefined;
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
    if (page?.parent) {
      this.show(previousPage(page)!, cx);
    } else {
      this.nav.back();
    }
  }

  post(page: PageOf<"confirm">, cx: Context) {
    if (page.posting || !this.current(page)) {
      return;
    }
    const { pr, draft } = page;
    // A session switch can replace this page while the request is in flight.
    if (this.sending.has(draft.id)) {
      return;
    }
    this.sending.add(draft.id);
    const review = this.review!;
    const api = this.client(page);
    page.posting = true;
    cx.notify();
    cx.spawn(async (cx) => {
      try {
        await api.post(pr, draft);
        review.remove(pr.number, draft);
        if (this.current(page)) {
          const parent = page.parent.parent!;
          parent.note = `Posted on #${pr.number}`;
          this.show(parent, cx);
        }
      } catch (error) {
        if (this.current(page)) {
          page.error = `${error} Check GitHub before retrying.`;
        }
      } finally {
        this.invalidateReads();
        this.sending.delete(draft.id);
        page.posting = false;
        cx.notify();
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
    for (let p = parent; p && p.kind !== "detail"; p = previousPage(p)) {
      if (p.kind === "review") {
        return this.show(p, cx);
      }
    }
    this.show({ kind: "review", title: `#${page.pr.number} · Review`, pr: page.pr, parent }, cx);
  }

  reviewRows(page: PageOf<"review">): Array<PullRow> {
    const { pr } = page;
    const all = this.review!.drafts(pr.number);
    const notes = all.filter((d) => d.body.trim());
    const target = recipient();
    const stale = (d: Draft) => !!d.anchor && !matches(d.anchor, pr);
    const confirm = (cx: Context, target: Recipient | null) =>
      this.show(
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
      row("Write a comment", (cx) => this.edit(pr, cx), "Saved locally"),
      ...(!notes.length
        ? [prose("No comments ready. Open a file and select a line to draft a comment.")]
        : notes.some(stale)
          ? [prose("Older diff. Recheck or discard outdated notes to send this review.")]
          : [
              { heading: "Send all", tag: `${notes.length} local` },
              row("New agent…", (cx) => this.agents(pr, notes, cx), "Address every comment in a new tab"),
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
      ...all.flatMap((d) => [
        row(
          location(d.anchor),
          (cx) => this.edit(pr, cx, null, d),
          null,
          stale(d) ? "Outdated" : "Edit",
          `edit:${d.id}`,
        ),
        ...paragraphs(d.body, `draft:${d.id}`),
        ...(d.anchor && !stale(d)
          ? [row("Show in diff", (cx) => this.jump(page, d.anchor!, cx), null, null, `jump:${d.id}`)]
          : []),
      ]),
    ];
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
    const list: NewPage = {
      kind: "files",
      parent: page,
      pr,
      n: 1,
      title: `#${pr.number} · Changes`,
      positions: (overview.positions ??= new Map()),
    };
    this.load(list, cx, async (api) => {
      for (let n = 1; n <= 30; n++) {
        const files = await api!.files(pr, n);
        if (!this.current(list)) {
          return;
        }
        const file = files.find((f) => f.filename === anchor.path);
        if (file?.patch) {
          list.n = n;
          list.files = files;
          list.loading = false;
          list.parent = overview;
          list.at = this.rows(list as Page).findIndex((r) => r.file === file);
          this.diff(pr, file, cx);
          const diff = this.page as PageOf<"diff">;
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
    if (page.posting || !this.current(page) || drafts.some((d) => this.sending.has(d.id))) {
      return;
    }
    const review = this.review!;
    const recheck = () => review.checkNotes(pr.number, drafts);
    for (const draft of drafts) {
      this.sending.add(draft.id);
    }
    page.posting = true;
    cx.notify();
    cx.spawn(async (cx) => {
      try {
        recheck();
        if (target) {
          await sendNotes(target, handoff(pr, drafts), this.execFor(page));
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
      } catch (error) {
        if (this.current(page)) {
          page.error = `${error} Check ${target ? "the agent" : "GitHub"} before retrying.`;
        }
      } finally {
        if (!target) {
          this.invalidateReads();
        }
        for (const draft of drafts) {
          this.sending.delete(draft.id);
        }
        page.posting = false;
        cx.notify();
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
        page.note = (error as Error).message;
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
    const page: NewPage = { kind: "agents", title: `#${pr.number} · New agent`, parent: this.page, pr, drafts };
    this.load(page, cx, async () => ({ agents: (await knownAgents()).filter((a) => a.installed) }));
  }

  start(page: PageOf<"agents">, agent: Agent, cx: Context) {
    if (!this.current(page)) {
      return;
    }
    try {
      this.review!.checkNotes(page.pr.number, page.drafts);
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
    if (page.loading || page.error || !page.selection.listIds) {
      return;
    }
    const rows = this.listRows();
    const cards = this.rangeCards(page, rows);
    if (!cards) {
      return cx.notify();
    }
    const ids = cards.map((pr) => `pr:${pr.number}`);
    const range = page.range;
    if (!range) {
      if (key !== "visual" || !cards.length || rows.some((row, i) => rowId(row) !== page.selection.listIds![i])) {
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
          title: merge ? "Merge selected PRs" : "Close PRs on GitHub?",
          parent: page,
          method: merge ? undefined : "close",
        },
        cx,
        async (api) => ({ plan: await planBatch(api!, pulls, merge) }),
      );
    } else {
      range.cursor = listIndex(range.cursor, key, ids.length);
    }
    if (page.range) {
      page.at = page.selection.listIds.indexOf(ids[page.range.cursor]);
      this.reveal = true;
    }
    cx.notify();
  }

  batchRows(page: PageOf<"batch">): Array<PullRow> {
    const { plan, method, result } = page;
    if (!plan) {
      return [];
    }
    const close = method === "close";
    const count = plan.pulls.length;
    const label = `${close ? "Close" : "Merge"} ${count} PR${count === 1 ? "" : "s"}`;
    const items = plan.pulls.map((pr, i) =>
      prose(
        `${result ? (i < page.done! ? "✓ " : i === page.done ? "Check GitHub · " : "Not attempted · ") : ""}#${pr.number} ${pr.title}\n${pr.headRefName} (${pr.headRefOid.slice(0, 7)}) → ${pr.baseRefName} (${pr.baseRefOid.slice(0, 7)})`,
      ),
    );
    if (result) {
      return [row("Refresh pull requests", (cx) => this.back(cx)), ...items];
    }
    return [
      row("Cancel", (cx) => this.back(cx)),
      ...(close ? [prose("Close on GitHub without merging. Local drafts stay here.")] : []),
      prose("In list order. Stops at the first problem; completed actions cannot be undone here."),
      ...items,
      ...(method
        ? [row(label, (cx) => this.submitBatch(page, cx), close ? "On GitHub" : mergeMethods[method])]
        : plan.methods
            .filter((choice) => choice !== "close")
            .map((choice) =>
              row(`${mergeMethods[choice]}…`, (cx) =>
                this.show({ kind: "batch", parent: page, plan, method: choice, title: `${label}?` }, cx),
              ),
            )),
    ];
  }

  submitBatch(page: PageOf<"batch">, cx: Context) {
    if (!this.current(page) || !page.plan || !page.method || page.posting || page.result) {
      return;
    }
    const { plan, method } = page;
    const keys = plan.pulls.map((pr) => `pull:${this.review!.repo.toLowerCase()}:${pr.number}`);
    if (plan.options) {
      keys.push(`settings:${plan.options.policy.id}`);
    }
    if (keys.some((key) => this.sending.has(key))) {
      return;
    }
    for (const key of keys) {
      this.sending.add(key);
    }
    page.posting = true;
    page.done = 0;
    cx.notify();
    cx.spawn(async (cx) => {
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
        page.result = `${verb} ${page.done} of ${count}. Stopped at #${plan.pulls[page.done!].number}. ${error} Check GitHub before retrying.`;
      } finally {
        this.invalidateReads();
        for (const key of keys) {
          this.sending.delete(key);
        }
        page.title = "Batch result";
        page.note = page.result;
        page.posting = false;
        page.at = 0;
        page.selection.resetList();
        this.reveal = true;
        cx.notify();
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
    if (!this.current(page) || page.posting || page.error) {
      return;
    }
    const { operation } = page;
    const keys = operation.layers.map((pr) => `pull:${this.review!.repo.toLowerCase()}:${pr.number}`);
    if (operation.kind === "merge") {
      keys.push(`settings:${operation.options.policy.id}`);
    }
    if (keys.some((key) => this.sending.has(key))) {
      return;
    }
    for (const key of keys) {
      this.sending.add(key);
    }
    page.posting = true;
    cx.notify();
    cx.spawn(async (cx) => {
      try {
        const note = await publishAction(this.client(page), operation, (ms) => cx.sleep(ms));
        // Retire stale previews and Overviews, including those in history.
        if (this.current(page)) {
          this.refresh(cx, false, note);
        }
      } catch (error) {
        if (this.current(page)) {
          page.error = `${error} Check GitHub before retrying.`;
        }
      } finally {
        this.invalidateReads();
        for (const key of keys) {
          this.sending.delete(key);
        }
        page.posting = false;
        cx.notify();
      }
    });
  }

  mergeControl(pr: Detail, stack?: Stack, activity?: Activity | null) {
    const layers = mergeLayers(pr, stack);
    if (!layers.length) {
      return prose("Link this PR and each lower stack layer to this session to merge.");
    }
    if (layers.some((layer) => layer.state !== "MERGED" && (layer.state !== "OPEN" || layer.isDraft))) {
      return prose("Lower stack layers must be open and ready for review or merged.");
    }
    const statuses = layers
      .filter((layer) => layer.state === "OPEN")
      .map((layer) => ({
        number: layer.number,
        ...mergeStatus(layer, layer.number === pr.number ? activity : null),
      }));
    const unavailable = statuses.find((s) => s.methods === "none");
    if (unavailable) {
      const current = unavailable.number === pr.number;
      return row(
        current ? "Refresh merge status" : `Review #${unavailable.number}`,
        (cx) => this.open(unavailable.number, cx, true),
        unavailable.reason,
      );
    }
    const queue = statuses.find((s) => s.methods === "queue");
    const warning = queue ?? statuses.find((s) => s.color !== "ansi2");
    const reason = warning && `#${warning.number} · ${warning.reason}`;
    const whole = this.page?.kind === "stack";
    return row(
      whole ? "Merge entire stack…" : "Merge pull request…",
      (cx) =>
        this.load(
          {
            kind: "merge",
            title: whole ? `Merge stack #${stack!.number}` : `Merge #${pr.number}`,
            parent: this.page,
            layers,
            queueOnly: !!queue,
            reason,
          },
          cx,
          async (api) => ({ options: await mergeOptions(api!, pr) }),
        ),
      reason ?? `Choose a method · ${pr.stack?.base.ref ?? pr.baseRefName}`,
      queue ? "Queue only" : null,
      "merge-options",
    );
  }

  mergeRows(page: PageOf<"merge">): Array<PullRow> {
    const options = page.options!;
    const { policy, queue } = options;
    const methods = methodsFor(options, page.queueOnly);
    const target = page.layers.at(-1)!;
    const base = target.stack?.base.ref ?? target.baseRefName;
    const open = page.layers.filter((layer) => layer.state === "OPEN");
    const multiple = open.length > 1;
    const descriptions = {
      merge: multiple
        ? "Keep all commits and create a merge commit per PR."
        : "Keep all commits and add a merge commit.",
      squash: multiple
        ? `One commit per PR · ${open.length} commits in total.`
        : "Combine all commits into one commit.",
      rebase: "Replay individual commits without a merge commit.",
      queue: "Let GitHub merge after the required checks pass.",
    };
    const notice = policy.archived
      ? "Archived repositories are read-only."
      : policy.permissions?.push === false
        ? "You need write access to merge in this repository."
        : queue === null
          ? "Merge queue status unavailable. Reopen Merge to retry."
          : !methods.length
            ? "No merge method is available. Review the branch rules on GitHub."
            : queue
              ? "GitHub uses a merge queue for this branch."
              : null;
    return [
      row("Cancel", (cx) => this.back(cx)),
      { heading: `Into ${base}`, tag: multiple ? `${open.length} PRs` : `#${target.number}` },
      ...(multiple ? [prose(open.map((layer) => `#${layer.number}`).join(" → "))] : []),
      ...(page.reason ? [prose(page.reason)] : []),
      ...(notice ? [prose(notice)] : []),
      ...methods.map((method) =>
        row(
          `${mergeMethods[method]}…`,
          (cx) => this.confirmAction({ kind: "merge", layers: page.layers, method, options }, cx),
          descriptions[method],
          null,
          `method:${method}`,
        ),
      ),
      prose("GitHub enforces repository rules, permissions and required checks."),
    ];
  }

  actionRows(page: PageOf<"confirm-action">): Array<PullRow> {
    const { operation } = page;
    if (operation.kind === "append") {
      const [tip, ...additions] = operation.layers;
      return [
        row("Cancel", (cx) => this.back(cx)),
        prose(
          `Add PRs above #${tip.number} (${tip.headRefName}) in GitHub stack #${operation.stack}. Existing layers and branches stay unchanged.`,
        ),
        { heading: "New layers · bottom to top" },
        ...additions.map((pr) =>
          prose(`#${pr.number}  ${pr.headRefName} (${pr.headRefOid.slice(0, 7)}) → ${pr.baseRefName}`),
        ),
        row(`Add to stack #${operation.stack}`, (cx) => this.publish(page, cx)),
      ];
    }
    const target = operation.layers.at(-1)!;
    const active = operation.layers.filter((pr) => pr.state === "OPEN");
    const create = operation.kind === "create";
    const destination = target.stack?.base.ref ?? target.baseRefName;
    const verb = !create && operation.method === "queue" ? "Queue" : "Merge";
    const title = create
      ? "Create stack on GitHub"
      : active.length > 1
        ? `${verb} ${active.length} PRs`
        : `${verb} #${target.number}`;
    return [
      row("Cancel", (cx) => this.back(cx)),
      prose(
        create
          ? "Group these PRs on GitHub from bottom to top. Branches and commits stay unchanged."
          : `${verb} into ${destination} on GitHub.${active.length > 1 ? " This includes every open lower layer." : ""}`,
      ),
      ...active.map((pr) =>
        prose(`#${pr.number}  ${pr.headRefName} (${pr.headRefOid.slice(0, 7)}) → ${pr.baseRefName}`),
      ),
      ...(!create && operation.method === "squash" && active.length > 1
        ? [prose(`GitHub creates ${active.length} commits, one per pull request.`)]
        : []),
      row(title, (cx) => this.publish(page, cx), create ? null : mergeMethods[operation.method]),
    ];
  }

  stackBanner(stack: Stack, current?: number) {
    const title = stack.number && !stack.proposed ? "View stack" : "Preview stack";
    const index = stack.layers.findIndex(({ pr }) => pr.number === current);
    const position = stack.layers[index]?.position;
    const action = (cx: Context) =>
      this.show(
        {
          kind: "stack",
          title: stack.number ? `${stack.proposed ? "Preview · " : ""}Stack #${stack.number}` : title,
          parent: this.page,
          key: stack.key,
          member: current ?? stack.layers[0].pr.number,
          current,
          at: 1 + Math.max(0, index),
        },
        cx,
      );
    return {
      ...row(
        title,
        action,
        stack.base,
        stack.proposed ? `+${stack.proposed} new` : position ? `${position} of ${stack.size}` : stackCount(stack, "PR"),
        `stack:${stack.key}`,
      ),
      banner: stack,
    };
  }

  listRows(): Array<PullRow> {
    const linked = this.review!.rows(this.pulls);
    // Don't select a temporary repository heading that would scroll the
    // session group offscreen when branch matches arrive.
    if (!linked.length && !this.pulls.length && this.page?.refreshing && !this.page.note) {
      return [];
    }
    const stacks = sessionStacks(
      linked.flatMap(({ pr }) => (pr ? [pr] : [])),
      this.review!.repo,
    );
    const cards = new Map(
      linked.map(({ number, pr, reason, count }) => [
        number,
        {
          ...row(pr?.title ?? `#${number}`, (cx) => this.open(number, cx), null, reason, `pr:${number}`),
          pr,
          count,
          number,
        },
      ]),
    );
    const rows: Array<PullRow> = [];
    const section = (id: "session" | "repository", heading: string, count: number) => {
      rows.push({
        id,
        heading,
        tag: String(count),
        collapsed: this.folded.has(id),
        action: (cx) => {
          const page = this.page;
          if (page?.kind !== "list") {
            return;
          }
          if (!this.folded.delete(id)) {
            this.folded.add(id);
          }
          // Another key can arrive before paint. Only an explicit fold changes
          // this snapshot early. Background updates still resolve by painted ID.
          page.at = page.selection.reconcile(this.listRows(), page.at, rowId);
          cx.notify();
        },
      });
    };
    if (linked.length) {
      section("session", "This session", linked.length);
    }
    if (!this.folded.has("session")) {
      const shown = new Set<Stack>();
      for (const [number, card] of cards) {
        const stack = stacks.get(number);
        if (!stack) {
          rows.push(card);
        } else if (!shown.has(stack)) {
          shown.add(stack);
          rows.push(this.stackBanner(stack));
          for (const layer of stack.layers) {
            rows.push({
              ...cards.get(layer.pr.number),
              ...layer,
              proposed: !!stack.proposed && !layer.pr.stack,
            });
          }
        }
      }
    }
    const others = this.pulls.filter((pr) => pr.state === "OPEN" && !cards.has(pr.number));
    section("repository", linked.length ? "Other open PRs" : "Open PRs", others.length);
    if (!this.folded.has("repository")) {
      const saved = this.review!.read();
      for (const pr of others) {
        rows.push({
          ...row(pr.title, (cx) => this.open(pr.number, cx), null, null, `pr:${pr.number}`),
          number: pr.number,
          pr,
          count: saved[pr.number]?.drafts?.length,
        });
      }
      if (!others.length && !this.page?.refreshing && !this.page?.note) {
        rows.push(prose(linked.length ? "No other open pull requests." : "No open pull requests."));
      }
    }
    return [...rows, row("Link a pull request", (cx) => this.linkForm(cx)), this.refreshControl()];
  }

  // Keep G then Enter as the keyboard route to the header icon.
  refreshControl(pr?: Detail) {
    return row("", (cx) => (pr ? this.open(pr.number, cx, true) : this.refresh(cx)), null, null, "refresh");
  }

  stackRows(page: PageOf<"stack">): Array<PullRow> {
    // Re-check membership on activation too. A refresh or unlink can remove
    // a layer while its preview is in the history.
    const linked = this.review!.rows(this.pulls).flatMap(({ pr }) => (pr ? [pr] : []));
    const stack = sessionStacks(linked, this.review!.repo).get(page.member);
    if (!stack || stack.key !== page.key) {
      return [
        prose("This stack changed. Return to the session list to review it again."),
        row("Go back", (cx) => this.back(cx)),
      ];
    }
    const visible = stack.layers.length;
    const tip = stack.layers[0].pr;
    const operation: PullAction | null = !stack.number
      ? { kind: "create", layers: stack.layers.map(({ pr }) => pr).reverse() }
      : stack.proposed
        ? {
            kind: "append",
            stack: stack.number,
            layers: stack.layers
              .slice(0, stack.proposed + 1)
              .map(({ pr }) => pr)
              .reverse(),
          }
        : null;
    return [
      {
        id: "stack-info",
        heading: stack.proposed
          ? `Add ${stack.proposed} to stack #${stack.number}`
          : stack.number
            ? "GitHub stack"
            : "Suggested stack",
        tag: stackCount(stack, "pull request"),
      },
      ...stack.layers.map(({ pr, position, above, below }) => ({
        ...row(
          pr.title,
          (cx) => (page.current === pr.number ? this.back(cx) : this.open(pr.number, cx)),
          null,
          null,
          `layer:${pr.number}`,
        ),
        pr,
        position,
        above,
        below: below || position === 1,
        proposed: !!stack.proposed && !pr.stack,
        tag: stack.proposed && pr.stack ? `In #${stack.number}` : undefined,
        current: page.current === pr.number,
      })),
      { id: "trunk", trunk: stack.base, above: stack.layers[visible - 1].position === 1 },
      ...(visible < stack.size ? [prose("Only pull requests loaded in this session are shown.")] : []),
      // Restacking is a separate GitHub merge-box action, not rebase-and-merge.
      // Do not run a local rebase or force-push the session checkout.
      ...(!operation && tip.state === "OPEN"
        ? [
            row(
              "Rebase stack on GitHub ↗",
              (cx) => cx.open_url(urlFor(this.review!.repo, tip.number)),
              `Open #${tip.number} · choose Rebase stack if shown`,
              null,
              `rebase-stack:${tip.number}`,
            ),
          ]
        : []),
      ...(!operation && visible === stack.size && tip.state === "OPEN" && !tip.isDraft
        ? [this.mergeControl(tip, stack)]
        : []),
      ...(operation
        ? [
            row(
              stack.number ? `Add to stack #${stack.number}…` : "Create stack on GitHub…",
              (cx) => this.confirmAction(operation, cx),
              stack.number
                ? `Review ${stack.proposed} proposed layer${stack.proposed === 1 ? "" : "s"}`
                : "Review the order before confirming",
              null,
              stack.number ? "extend-stack" : "create-stack",
            ),
          ]
        : []),
    ];
  }

  tabs(page: Page) {
    return {
      id: "tabs",
      tabs: true,
      action: (cx: Context) => this.switchTab(page, page.tab ?? (page.kind === "files" ? 0 : 1), cx),
    };
  }

  switchTab(page: Page, tab: number, cx: Context) {
    if (!this.current(page)) {
      return;
    }
    if (tab === 1 && page.kind === "detail") {
      this.files(page.pr!, 1, cx);
    }
    if (tab === 0 && page.kind === "files") {
      this.back(cx);
    }
  }

  detailRows(page: PageOf<"detail">): Array<PullRow> {
    const { pr, activity, groups } = page as PageOf<"detail"> & { pr: Detail };
    const drafts = this.review!.drafts(pr.number);
    const notes = drafts.filter((d) => d.body.trim());
    const checks = activity?.statusCheckRollup ?? [];
    const reviews = activity?.reviews ?? [];
    const passed = checks.filter((c) => checkStatus(c) === "Passed").length;
    const total = groups?.reduce((sum, group) => sum + group.length, 0);
    const linked = this.review!.rows(this.pulls).flatMap((r) => (r.pr ? [r.pr] : []));
    const tracked = linked.some((other) => other.number === pr.number);
    const stack = sessionStacks(linked, this.review!.repo).get(pr.number);
    return [
      { id: "summary", pr, activity },
      this.tabs(page),
      ...(stack ? [this.stackBanner(stack, pr.number)] : []),
      ...(pr.state === "OPEN" && !pr.isDraft ? [this.mergeControl(pr, stack, activity)] : []),
      { heading: "Description" },
      ...paragraphs(pr.body || "No description.", "body"),
      {
        heading: "Checks",
        tag:
          activity?.checkCount && activity.checkCount > checks.length
            ? `${checks.length} of ${activity.checkCount} shown`
            : checks.length
              ? `${passed} of ${checks.length} passed`
              : null,
      },
      ...checks.map<PullRow>((check, i) => ({
        id: `check:${i}`,
        title: check.name || check.context,
        status: checkStatus(check),
      })),
      ...(!checks.length ? [prose(activity ? "No checks reported." : "Check and review details unavailable.")] : []),
      { heading: "Review activity", tag: activity?.reviewDecision?.replaceAll("_", " ").toLowerCase() },
      ...(activity?.reviewCount && activity.reviewCount > reviews.length
        ? [prose(`Showing the latest ${reviews.length} of ${activity.reviewCount} reviews.`)]
        : []),
      ...reviews.flatMap((review, i) =>
        commentRows(`review:${i}`, review.author?.login, review.state.replaceAll("_", " ").toLowerCase(), review.body),
      ),
      row(
        "Comments",
        (cx) => this.show({ kind: "conversation", title: `#${pr.number} · Comments`, parent: page, pr, groups }, cx),
        groups ? null : "Unavailable · refresh PR to retry",
        String(total ?? "–"),
        "comments",
      ),
      row("Write a comment", (cx) => this.edit(pr, cx), "Saved locally until you post"),
      ...(drafts.length ? [{ heading: "Local drafts", tag: String(drafts.length) }] : []),
      ...drafts.map((draft) =>
        row(draft.body, (cx) => this.edit(pr, cx, null, draft), location(draft.anchor), "Edit", `draft:${draft.id}`),
      ),
      ...(notes.length && !staleNotes(pr, notes)
        ? [row(`Send ${notes.length} to a new agent…`, (cx) => this.agents(pr, notes, cx))]
        : []),
      ...neighbors(pr, linked, this.review!.repo).map(({ label: direction, pr: other }) =>
        row(
          `${direction} · ${label(other)}`,
          (cx) => this.open(other.number, cx),
          summary(other),
          null,
          `stack:${other.number}`,
        ),
      ),
      row(
        tracked ? "Unlink from session" : "Link to session",
        (cx) => {
          this.review!.update(pr.number, (entry) => {
            entry.reason = tracked ? "Hidden" : "Pinned";
            if (!tracked) {
              this.folded.delete("session");
            }
          });
          // Removing a layer invalidates all previews in the history.
          // Returning to a cached Overview could expose the removed PR.
          let list: Page = page;
          while (list.parent) {
            list = list.parent;
          }
          this.show(list, cx);
        },
        tracked && drafts.length ? "Relink to restore your local drafts" : null,
      ),
      this.refreshControl(pr),
    ];
  }

  rows(page: Page): Array<PullRow> {
    if (page.loading || page.posting) {
      return [];
    }
    const { pr, draft, n } = page as Page & { pr: Detail; draft: Draft; n: number };
    if (page.error && !["edit", "link"].includes(page.kind)) {
      return [row(page.parent ? "Go back" : "Retry", (cx) => (page.parent ? this.back(cx) : this.refresh(cx)))];
    }
    switch (page.kind) {
      case "ready":
        return [];
      case "list":
        return this.listRows();
      case "batch":
        return this.batchRows(page);
      case "detail":
        return this.detailRows(page);
      case "stack":
        return this.stackRows(page);
      case "merge":
        return this.mergeRows(page);
      case "confirm-action":
        return this.actionRows(page);
      case "link": {
        const saved = Object.entries(this.review!.read()).filter(([, item]) => !trackedBy(item) && item.drafts?.length);
        return [
          row("Link to this session", (cx) => this.link(page, cx), editHint("Enter a number or URL")),
          ...(saved.length ? [{ heading: "Unlinked drafts" }] : []),
          ...saved.map(([number, item]) =>
            row(`Relink #${number}`, (cx) => this.link(page, cx, number), null, `${item.drafts!.length} local`),
          ),
        ];
      }
      case "conversation":
        return [
          ...(page.groups ?? []).flatMap((group, i) => [
            ...(group[0].path
              ? [{ heading: `${group[0].path}:${group[0].line ?? "outdated"}`, id: `thread:${i}` }]
              : []),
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
          row(page.anchor ? "New comment on this line" : "Write a comment", (cx) => this.edit(pr, cx, page.anchor)),
        ];
      case "files":
        return [
          { id: "summary", pr, compact: this.short },
          this.tabs(page),
          ...(n > 1 ? [row("Previous files", (cx) => this.files(pr, n - 1, cx))] : []),
          ...page.files!.map((file) => ({
            file,
            ...row(
              file.filename,
              (cx) => this.diff(pr, file, cx),
              file.patch ? (file.previous_filename ?? file.status) : "No patch provided · binary or too large",
              null,
              `file:${file.filename}`,
            ),
          })),
          ...(n * 100 < Math.min(pr.changedFiles, 3000) ? [row("More files", (cx) => this.files(pr, n + 1, cx))] : []),
          ...(pr.changedFiles > 3000 ? [prose("GitHub returns up to 3,000 files.")] : []),
          ...(!page.files!.length ? [prose("No changed files.")] : []),
        ];
      case "diff":
        return page.rows;
      case "edit": {
        const stale = draft.anchor && !matches(draft.anchor, pr);
        return [
          row("Done", (cx) => this.back(cx), page.error ? "Not saved" : editHint("Auto-saved locally")),
          ...(stale
            ? [prose("Older diff · review this line again before posting.")]
            : draft.body.trim() && !page.error
              ? [
                  row("Post to GitHub…", (cx) =>
                    this.show(
                      { kind: "confirm", title: "Publish comment?", parent: page, pr, draft: { ...draft } },
                      cx,
                    ),
                  ),
                ]
              : []),
          ...(draft.body
            ? [
                row("Discard draft", (cx) => {
                  this.review!.save(pr.number, { ...draft, body: "" });
                  page.error = null;
                  this.back(cx);
                }),
              ]
            : []),
        ];
      }
      case "confirm":
        return [
          row("Cancel", (cx) => this.back(cx)),
          row(`Post to #${pr.number}`, (cx) => this.post(page, cx), location(draft.anchor)),
          prose(draft.body),
        ];
      case "review":
        return this.reviewRows(page);
      case "deliver":
        return [
          row("Cancel", (cx) => this.back(cx)),
          row(
            page.target ? `Send to ${page.target.name}` : `Post review on #${pr.number}`,
            (cx) => this.deliver(page, cx),
            `${page.drafts.length} local comment${page.drafts.length === 1 ? "" : "s"}`,
          ),
          ...(page.target
            ? [
                prose(`${page.target.name} · ${page.target.address} · ${page.target.cwd ?? "Current tab"}`),
                prose("Ask this agent to address all comments. Drafts stay local."),
              ]
            : [
                prose(
                  `Publish one review on ${pr.url} at ${pr.headRefOid.slice(0, 7)}. Published drafts will be removed.`,
                ),
              ]),
          ...page.drafts.flatMap((d) => [
            { heading: location(d.anchor), id: `where:${d.id}` },
            ...paragraphs(d.body, d.id),
          ]),
        ];
      case "agents":
        return [
          row("Cancel", (cx) => this.back(cx)),
          prose(
            `Start in ${this.visit!.cwd} with ${page.drafts.length} local note${page.drafts.length === 1 ? "" : "s"}. Drafts stay here. No checkout or GitHub post.`,
          ),
          ...page.agents!.map((agent) =>
            row(
              `Start ${agent.name}`,
              (cx) => this.start(page, agent, cx),
              null,
              null,
              `agent:${JSON.stringify([agent.key, agent.run])}`,
            ),
          ),
          ...(!page.agents!.length ? [prose("No installed agents found.")] : []),
          ...page.drafts.flatMap((d) => [{ heading: location(d.anchor) }, prose(d.body)]),
        ];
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
    if (item.threads) {
      this.show(
        {
          kind: "conversation",
          title: "Review thread",
          parent: page,
          pr: page.pr!,
          groups: item.threads,
          anchor: item.line,
          code: item.code,
        },
        cx,
      );
    } else if (item.anchor) {
      this.edit(page.pr!, cx, item.anchor);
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

  button(id: string, title: string, action: Action, t: Theme) {
    return div()
      .id(id)
      .px(this.narrow ? 4 : 6)
      .py(4)
      .rounded(5)
      .flex_none()
      .cursor_pointer()
      .text_color(t.muted)
      .hover((el) => el.bg(t.hover).text_color(t.foreground))
      .on_click((_e, cx) => action(cx))
      .child(title);
  }

  lazyList(page: Page, rows: Array<PullRow>, t: Theme, active: number, pinned: number) {
    const { cardSizes: sizes } = page;
    const range = page.kind === "list" && page.range;
    const marked = range && new Set(selectedRows(range));
    const mark = fieldOutline("prs", true, range ? VISUAL_ACCENT : undefined);
    const paint = (index: number) => {
      const item = rows[index];
      const selected = index === active;
      const included = !!marked && marked.has(rowId(item));
      const line = v_flex()
        .rounded(7)
        .px(10)
        .py(7)
        .gap(4)
        .when(selected && !range, (el) => el.bg(t.selected))
        .when(included, (el) => el.bg(VISUAL_BACKGROUND))
        .when(!!item.action && !range, (el) => el.cursor_pointer().hover((s) => s.bg(t.hover)));
      if (sizes) {
        line.h(sizes[index] - 3).justify_center();
      }
      const card = mark(paintRow(line, item, t, !!sizes), selected, 6, included ? VISUAL_SECONDARY : undefined);
      return sizes ? card : div().pb(3).child(card);
    };
    const id = sizes ? "pr-cards" : "pr-activity";
    const count = rows.length - pinned;
    const key = (i: number) => rowId(rows[pinned + i]);
    const list = sizes
      ? v_virtual_list(id, count, sizes.slice(pinned), key, (range) =>
          Array.from({ length: range.end - range.start }, (_, i) => paint(pinned + range.start + i)),
        ).track_scroll(this.cards)
      : measuredList(id, count, key, (i) => paint(pinned + i)).track_scroll(this.scroll);
    list.size_full().on_item_click((id, cx) => {
      const index = rows.findIndex((item) => rowId(item) === id);
      if (rows[index]?.action) {
        this.pick(page, index, cx, id);
      }
    });
    return div().relative().flex_1().min_h(0).m(7).child(list).child(Scrollbar.vertical(id).absolute().inset_0());
  }

  listRow(page: Page, item: PullRow, index: number, t: Theme, selected: boolean, pinned = false) {
    if (item.tabs) {
      const active = page.kind === "files" ? 1 : 0;
      return h_flex()
        .flex_none()
        .gap(4)
        .border_b(1)
        .border_color(t.border)
        .children(
          ["Overview", `Changes  ${page.pr!.changedFiles}`].map((name, tab) =>
            this.nav.mark(
              div()
                .id(`pr-tab-${tab}`)
                .flex_1()
                .min_w(0)
                .py(8)
                .text_center()
                .truncate()
                .cursor_pointer()
                .font_medium()
                .text_color(tab === active ? t.accent : t.muted)
                .when(tab === active, (el) => el.bg(`${t.accent}0d`).font_semibold())
                .border_b(2)
                .border_color(tab === active ? t.accent : t.border)
                .hover((el) => el.bg(t.hover))
                .on_click((_e, cx) => {
                  if (!this.current(page)) {
                    return;
                  }
                  this.nav.select();
                  page.onBack = false;
                  page.at = index;
                  page.tab = tab;
                  this.switchTab(page, tab, cx);
                  cx.notify();
                })
                .child(name),
              selected && (page.tab ?? 1 - active) === tab,
              5,
            ),
          ),
        );
    }
    // Short lists use natural-height rows, not the virtual card renderer.
    const range = page.kind === "list" && page.range;
    const included = !!range && selectedRows(range).includes(rowId(item));
    const line = paintRow(
      v_flex()
        .id(`pr-${item.id ?? index}`)
        .flex_none()
        .rounded(7)
        .px(10)
        .py(7)
        .gap(4)
        .when(selected && !range, (el) => el.bg(t.selected))
        .when(included, (el) => el.bg(VISUAL_BACKGROUND))
        .when(!!item.action && !range, (el) =>
          el
            .cursor_pointer()
            .hover((s) => s.bg(t.hover))
            .on_click((_e, cx) => this.pick(page, index, cx, rowId(item))),
        ),
      item,
      t,
      pinned,
    );
    if (range && (selected || included)) {
      return fieldOutline("prs", true, VISUAL_ACCENT)(line, selected, 6, VISUAL_SECONDARY);
    }
    return this.nav.mark(line, selected);
  }

  list(page: Page, rows: Array<PullRow>, t: Theme, reveal: boolean) {
    const active = this.nav.inside && !this.typing && !page.onBack ? page.at : -1;
    const paint = (item: PullRow, i: number) => this.listRow(page, item, i, t, active === i);
    const files = page.kind === "files" && rows[1]?.tabs;
    page.cardSizes = page.kind === "list" || page.kind === "stack" || files ? cardSizes(rows) : undefined;
    // Checks, comments and reviews wrap to different heights. Let GPUI
    // measure only the visible rows and the small band beside them.
    const activity = rows.length >= 24 && ["detail", "conversation", "review", "deliver", "batch"].includes(page.kind);
    if (page.cardSizes || activity) {
      // A lazy row can only receive one click action. Keep the two tab
      // targets and title above the scrolling rows.
      const pinned = rows[1]?.tabs ? 2 : 0;
      if (reveal) {
        (page.cardSizes ? this.cards : this.scroll).scroll_to_item(Math.max(page.at - pinned, 0));
      }
      const list = this.lazyList(page, rows, t, active, pinned);
      if (!pinned) {
        return list;
      }
      return v_flex()
        .flex_1()
        .min_h(0)
        .child(
          v_flex()
            .flex_none()
            .pt(7)
            .px(7)
            .gap(3)
            .child(this.listRow(page, { ...rows[0], compact: !!files || this.short }, 0, t, active === 0, true))
            .child(paint(rows[1], 1)),
        )
        .child(list);
    }
    if (reveal) {
      this.scroll.scroll_to_item(page.at);
    }
    return div()
      .flex_1()
      .min_h(0)
      .relative()
      .child(
        v_flex()
          .id("pr-list")
          .absolute()
          .inset_0()
          .overflow_y_scroll()
          .track_scroll(this.scroll)
          .p(7)
          .gap(3)
          .children(rows.map(paint)),
      )
      .child(Scrollbar.vertical("pr-list").absolute().inset_0());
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
    return this.columnWidth && (page.browsing || page.parent.files!.length > 1) ? this.columnWidth : 0;
  }

  fileCount(page: PageOf<"diff">) {
    const count = (page.browsing?.matches ?? page.parent.files!).length;
    if (this.fileColumn(page)) {
      const height = this.fileScroll.viewport_size().height;
      return Math.min(count, Math.max(1, Math.floor(height / FILE_HEIGHT)));
    }
    if (page.browsing !== undefined) {
      return Math.min(count, this.short ? 3 : 8);
    }
    return count < 2 || this.short ? 0 : Math.min(count, 3);
  }

  fileFilter(page: PageOf<"diff">, t: Theme, keys: Navigation) {
    const browser = page.browsing!;
    const total = fileBatches(page.pr.changedFiles);
    const step = (by: -1 | 1, title: string) =>
      browser.pending || browser.n + by < 1 || browser.n + by > total
        ? div().px(6).text_color(t.dim).child(title)
        : this.button(`pr-batch-${by}`, title, (cx) => this.turnFiles(page, by, cx), t);
    return v_flex()
      .flex_none()
      .px(8)
      .py(4)
      .text_size(11)
      .text_color(t.muted)
      .child(
        h_flex()
          .h(30)
          .items_center()
          .gap(6)
          .px(7)
          .rounded(5)
          .border_1()
          .border_color(this.typing ? t.accent : t.border)
          .bg(t.input)
          .child(
            div().min_w(0).flex_1().child(Input.new(this.fileInput).w_full().text_size(12).text_color(t.foreground)),
          )
          .child(
            div()
              .flex_none()
              .text_color(browser.matches.length ? t.muted : t.ansi3)
              .child(browser.matches.length ? `${browser.matches.length} of ${browser.files.length}` : "No matches"),
          ),
      )
      .when(total > 1, (el) =>
        el.child(
          h_flex()
            .items_center()
            .justify_between()
            .child(step(-1, shortcut(keys?.left, "Prev") || "Prev"))
            .child(
              div()
                .truncate()
                .child(browser.pending ? `Loading batch ${browser.pending}…` : `Batch ${browser.n} of ${total}`),
            )
            .child(step(1, keys?.right ? `Next  ${keys.right}` : "Next")),
        ),
      )
      .when(!!browser.error, (el) =>
        el.child(div().truncate().tooltip(browser.error!).text_color(t.ansi3).child(browser.error!)),
      );
  }

  fileList(page: PageOf<"diff">, t: Theme, directory: string) {
    const files = page.browsing?.matches ?? page.parent.files!;
    const height = FILE_HEIGHT;
    const cursor = page.browsing?.at;
    const active = files.indexOf(page.file);
    const mark = fieldOutline("prs", true);
    if (page.revealFile) {
      this.fileScroll.scroll_to_item(cursor ?? active, "center");
      page.revealFile = false;
    }
    const list = v_virtual_list(
      "pr-file-list",
      files.length,
      height,
      (i) => files[i].filename,
      (range) =>
        files.slice(range.start, range.end).map((file, i) => {
          const at = range.start + i;
          const open = active === at;
          const status = file.status === "removed" ? "D" : file.status[0]?.toUpperCase();
          const color = status === "D" ? t.ansi1 : status === "A" ? t.ansi2 : t.muted;
          return h_flex()
            .h(height)
            .px(9)
            .pr(14)
            .gap(7)
            .items_center()
            .cursor_pointer()
            .text_size(12)
            .bg(open ? `${t.accent}18` : t.canvas)
            .hover((el) => el.bg(t.hover))
            .border_l(3)
            .border_color(open ? t.accent : t.canvas)
            .tooltip(file.previous_filename ? `${file.previous_filename} → ${file.filename}` : file.filename)
            .when(at === cursor && !this.typing, (el) => mark(el, true, 4))
            .child(div().w(14).text_size(10).font_bold().text_color(color).child(status))
            .child(
              div()
                .flex_1()
                .min_w(0)
                .truncate()
                .text_ellipsis_middle()
                .text_color(open ? t.accent : t.foreground)
                .when(open, (el) => el.font_semibold())
                .child(file.filename.slice(directory.length)),
            )
            .when(!file.patch, (el) => el.child(div().text_size(10).text_color(t.muted).child("No patch")))
            .child(div().text_size(11).text_color(t.ansi2).child(`+${file.additions}`))
            .child(div().text_size(11).text_color(t.ansi1).child(`−${file.deletions}`));
        }),
    )
      .size_full()
      .track_scroll(this.fileScroll)
      .on_item_click((filename, cx) => this.chooseFile(page, filename, cx));
    const container = div().relative().overflow_hidden();
    if (this.fileColumn(page)) {
      container.flex_1().min_h(0);
    } else {
      container.flex_none().h(this.fileCount(page) * height);
    }
    return container.child(list).child(Scrollbar.vertical("pr-file-list").absolute().inset_0());
  }

  // Keep the entire height available to both virtual lists when there is
  // room for a column. Resizing reuses the same file cursor and patch.
  diffBody(page: PageOf<"diff">, t: Theme, keys: Navigation) {
    const column = this.fileColumn(page);
    const body = (column ? h_flex().items_stretch() : v_flex()).flex_1().min_h(0).min_w(0);
    const files = column ? v_flex().flex_none().w(column).min_h(0).border_r(1).border_color(t.border) : body;
    const directory = column ? commonDirectory(page.browsing?.files ?? page.parent.files!) : "";
    if (page.browsing) {
      files.child(this.fileFilter(page, t, keys));
    }
    if (directory) {
      files.child(
        div()
          .flex_none()
          .px(10)
          .py(5)
          .text_size(11)
          .text_color(t.muted)
          .truncate()
          .text_ellipsis_middle()
          .tooltip(directory)
          .child(directory),
      );
    }
    if (this.fileCount(page)) {
      files.child(this.fileList(page, t, directory));
    }
    if (column) {
      body.child(files);
    }
    return body.child(this.patch(page, t));
  }

  fileStrip(page: PageOf<"diff">, t: Theme, keys: Navigation) {
    const { parent, file, pr } = page;
    const position = (parent.n - 1) * 100 + parent.files!.indexOf(file) + 1;
    const total = Math.min(3000, pr.changedFiles);
    const step = (by: -1 | 1, title: string, enabled: boolean) =>
      enabled
        ? this.button(`pr-file-${by}`, title, (cx) => this.stepFile(page, by, cx), t).tooltip(
            by < 0 ? tooltip("Previous file", keys?.previous) : tooltip("Next file", keys?.next),
          )
        : div().px(6).text_color(t.dim).child(title);
    const previous = this.narrow ? "←" : "Prev";
    const next = this.narrow ? "→" : "Next";
    const files = `Files  ${position}/${total}`;
    return h_flex()
      .px(5)
      .py(2)
      .items_center()
      .flex_none()
      .gap(2)
      .text_size(11)
      .border_b(1)
      .border_color(t.border)
      .child(
        this.button(
          "pr-browse-files",
          shortcut(keys?.files, files) || files,
          (cx) => this.browse(page, "browse-files", cx),
          t,
        )
          .font_semibold()
          .text_color(page.browsing !== undefined ? t.accent : t.foreground)
          .tooltip(tooltip("Browse changed files", keys?.files)),
      )
      .child(step(-1, shortcut(keys?.previous, previous) || previous, position > 1))
      .child(step(1, keys?.next ? `${next}  ${keys.next}` : next, position < total))
      .child(div().flex_1().min_w(0).truncate().text_right().text_color(t.muted).child(`#${pr.number}`))
      .when(page.hunks.length > 1, (el) =>
        el
          .child(
            this.button(
              "pr-prev-hunk",
              shortcut(keys?.before, "↑") || "↑",
              (cx) => this.stepHunk(page, -1, cx),
              t,
            ).tooltip(tooltip("Previous hunk", keys?.before)),
          )
          .child(
            this.button(
              "pr-next-hunk",
              keys?.after ? `↓ ${keys.after}` : "↓",
              (cx) => this.stepHunk(page, 1, cx),
              t,
            ).tooltip(tooltip("Next hunk", keys?.after)),
          ),
      );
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

  // Keep the patch mounted behind the draft, with the original lines marked.
  // Reuse edit actions so saving, confirmation and keyboard routing stay identical.
  commentPopup(page: PageOf<"edit">, diff: PageOf<"diff">, rows: Array<PullRow>, t: Theme) {
    const anchor = location(page.draft.anchor);
    const above = (diff.at - (diff.top ?? 0)) * patchHeight() > this.lines.viewport_size().height / 2;
    const actions = h_flex().flex_none().flex_wrap().gap(6).items_center();
    for (const [index, item] of rows.entries()) {
      if (!item.action) {
        continue;
      }
      const title = item.title!;
      const label = this.narrow ? title.replace(" to GitHub", "").replace(" draft", "") : title;
      const button = this.button(`pr-comment-${index}`, label, (cx) => this.pick(page, index, cx, rowId(item)), t)
        .tooltip(item.subtitle ?? title)
        .text_size(12)
        .font_medium()
        .bg(index === 0 ? t.ansi2 : t.selected)
        .text_color(index === 0 ? t.canvas : title === "Discard draft" ? t.ansi1 : t.foreground);
      actions.child(this.nav.mark(button, !this.typing && !page.onBack && page.at === index));
    }
    const popup = v_flex()
      .id("pr-comment-popup")
      .w_full()
      .max_w(530)
      .max_h_full()
      .rounded(9)
      .shadow_lg()
      .border_1()
      .border_color(t.border)
      .bg(t.raised)
      .p(10)
      .gap(8)
      .child(div().flex_none().font_semibold().truncate().child("Add a comment"))
      .child(
        div()
          .flex_none()
          .text_size(11)
          .text_color(t.muted)
          .truncate()
          .text_ellipsis_middle()
          .tooltip(anchor)
          .child(anchor),
      )
      .child(this.draftEditor(t))
      .child(actions);
    return v_flex()
      .relative()
      .flex_1()
      .min_h(0)
      .child(this.patch(diff, t, page.range))
      .child(
        v_flex()
          .absolute()
          .inset_0()
          .p(10)
          .items_center()
          .when(!above, (el) => el.justify_end())
          .child(popup),
      );
  }

  draftEditor(t: Theme) {
    return div()
      .p(7)
      .rounded(7)
      .h(this.short ? 68 : 105)
      .min_h(42)
      .border_1()
      .border_color(this.typing ? t.accent : t.border)
      .bg(t.input)
      .child(Textarea.new(this.input).size_full().text_size(13).text_color(t.foreground));
  }

  patch(page: PageOf<"diff">, t: Theme, preview?: ReturnType<typeof visualLines>) {
    const size = Math.max(12, settings().font_size - 1);
    const mono = settings().font_family ?? "JetBrains Mono";
    const selected = !preview && this.nav.inside && !page.onBack && page.browsing === undefined ? page.at : -1;
    const selection = preview ?? (page.visual === undefined ? null : visualLines(page.visual, page.at));
    const cursorColor = selection ? VISUAL_ACCENT : t.accent;
    const mark = fieldOutline("prs", true, selection ? VISUAL_ACCENT : undefined);
    const notes = new Set(
      this.review!.drafts(page.pr.number).flatMap(({ anchor }) =>
        anchor && anchor.path === page.file.filename && matches(anchor, page.pr)
          ? [`${anchor.side}:${anchor.line}`]
          : [],
      ),
    );
    const height = patchHeight();
    const gutterWidth = Math.max(25, Math.ceil(page.digits * (size - 1) * 0.7));
    const max = this.panLimit(page);
    const offset = Math.min(page.pan, max);
    const gutter = (value: number | string | null | undefined, color: Color | null) =>
      div()
        .w(gutterWidth)
        .flex_none()
        .text_size(size - 1)
        .text_right()
        .text_color(color ?? t.muted)
        .child(String(value ?? ""));
    const list = v_virtual_list(
      "pr-lines",
      page.rows.length,
      height,
      (i) => String(i),
      (range) =>
        page.rows.slice(range.start, range.end).map((r, i) => {
          const index = range.start + i;
          const current = index === selected;
          const { text, anchor, threads, oldLine, newLine, emphasis } = r;
          const sign = anchor ? text[0] : "";
          const color = sign === "+" ? t.ansi2 : sign === "-" ? t.ansi1 : null;
          const highlighted = anchor && selection?.includes(index);
          const line = h_flex()
            .h(height)
            .px(5)
            .gap(5)
            .items_center()
            .font_family(mono)
            .text_size(size)
            .bg(color ? `${color}${current ? "45" : "20"}` : threads ? t.raised : anchor ? t.canvas : `${t.accent}14`)
            .border_l(3)
            .border_color(current ? t.accent : (color ?? t.canvas))
            .when(current && !color, (el) => el.bg(`${t.accent}26`));
          if (highlighted) {
            line.bg(VISUAL_BACKGROUND).border_color(current ? VISUAL_ACCENT : VISUAL_SECONDARY);
          }
          if (!anchor) {
            const hunk = /^@@ (.*?) @@\s*(.*)/.exec(text);
            return line
              .text_color(t.accent)
              .text_size(size - 1)
              .child(
                div()
                  .flex_none()
                  .child(threads ? "↳" : hunk ? "⋯" : ""),
              )
              .child(
                div()
                  .flex_1()
                  .truncate()
                  .child(hunk?.[2] || (hunk ? `@@ ${hunk[1]} @@` : text)),
              )
              .when(!!hunk?.[2], (el) => el.child(div().text_color(t.muted).child(hunk![1])));
          }
          // Pan only the text. Line numbers, +/- and the cursor stay visible.
          const code = h_flex().flex_none().whitespace_nowrap().ml(-offset).text_color(t.foreground);
          for (const [part, value] of (emphasis ?? [text.slice(1)]).entries()) {
            if (!value) {
              continue;
            }
            code.child(
              div()
                .flex_none()
                .when(part === 1 && !highlighted, (el) => el.bg(`${color!}55`))
                .child(value.replaceAll("\t", "    ")),
            );
          }
          line
            .child(gutter(oldLine, current ? cursorColor : color))
            .child(gutter(newLine, current ? cursorColor : color))
            .child(
              div()
                .flex_none()
                .w(10)
                .text_color(color ?? t.muted)
                .child(sign),
            )
            .child(h_flex().flex_1().min_w(0).overflow_hidden().child(code))
            .when(notes.has(`LEFT:${oldLine}`) || notes.has(`RIGHT:${newLine}`), (el) =>
              el.child(div().flex_none().text_size(10).text_color(VISUAL_ACCENT).child("Draft")),
            );
          return highlighted && !preview ? mark(line, current, 0, VISUAL_SECONDARY) : line;
        }),
    )
      .size_full()
      .track_scroll(this.lines)
      .on_item_click((id, cx) => this.pick(page, Number(id), cx));
    return mark(
      v_flex()
        .id("pr-patch")
        .flex_1()
        .min_h(0)
        .min_w(0)
        .m(6)
        .on_size_change(({ width }, cx) => {
          const logical = width / settings().zoom;
          if (!this.current(page) || this.patchWidth === logical) {
            return;
          }
          this.patchWidth = logical;
          this.pan(page, page.pan, cx);
        })
        .on_scroll_wheel((e, cx) => {
          const delta = e.delta.x || (e.modifiers.shift ? e.delta.y : 0);
          if (delta) {
            this.pan(page, offset - delta / settings().zoom, cx);
          }
        })
        .child(
          div().flex_1().min_h(0).relative().child(list).child(Scrollbar.vertical("pr-lines").absolute().inset_0()),
        )
        .when(max > 0, (el) => {
          const width = Math.max(25, this.patchWidth ?? 300);
          const track = width - Math.max(24, (width * width) / (width + max));
          const seek = (x: number, cx: Context) =>
            this.pan(page, ((x / settings().zoom - (width - track) / 2) / track) * max, cx);
          return el.child(
            div()
              .id("pr-pan")
              .h(8)
              .flex_none()
              .relative()
              .cursor_pointer()
              .on_mouse_down("left", (e, cx) => e.local_position && seek(e.local_position.x, cx))
              .on_mouse_move((e, cx) => {
                if (e.pressed_button === "left") {
                  seek(e.local_position.x, cx);
                }
              })
              .child(
                div()
                  .absolute()
                  .left((track * offset) / max)
                  .w(width - track)
                  .h(5)
                  .rounded(3)
                  .bg(t.dim),
              ),
          );
        }),
      selected >= 0,
      6,
    );
  }

  // Keep the last known tint while the panel is closed. Share no PR data or paths.
  sessionColor() {
    if (!this.visit) {
      return;
    }
    const id = this.visit.space.id;
    const colors = shared("prs.session-colors") ?? {};
    const page = this.page;
    if (!this.review || !page || page.loading || (page.kind !== "list" && page.kind !== "detail")) {
      return colors[id];
    }
    const linked = this.review.read();
    const priority = ["ansi2", "muted", "ansi1", "ansi5"] as const;
    const seen = new Set<string>();
    for (const pr of this.pulls) {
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

  // Only publish navigation context, never the path, diff, PR or local draft.
  viewContext(page: Page, rows: Array<PullRow> = []): Shared["nix-whistle.pr-view"] {
    if ((page.kind === "detail" || page.kind === "stack") && rows.some((row) => row.id === "merge-options")) {
      return { page: page.kind, lines: 0, action: "merge" };
    }
    if (page.kind === "stack") {
      const action = rows.at(-1)?.id;
      if (action === "extend-stack" || action === "create-stack") {
        return { page: "stack", lines: 0, action: action === "extend-stack" ? "extend" : "create" };
      }
    }
    if (page.kind === "list" && page.range) {
      return { page: "list", lines: 0, pulls: selectedRows(page.range).length };
    }
    if (page.kind === "batch" && page.plan) {
      return {
        page: "batch",
        lines: 0,
        action: page.result ? "result" : page.posting ? "progress" : page.method ? "confirm" : "methods",
      };
    }
    if (page.kind === "files") {
      const selected = rows[page.at];
      const row = page.onBack ? "back" : selected?.tabs ? "tabs" : selected?.file ? "file" : "heading";
      return { page: "files", lines: 0, row };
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
    const row = page.onBack ? "back" : selected?.threads ? "thread" : !selected?.anchor ? "heading" : undefined;
    // The host serializes explicit undefined values as null. Omit absent
    // fields so the next render can compare the saved state directly.
    return { page: "diff", lines, hunks: page.hunks.length > 1, ...(row ? { row } : {}) };
  }

  render() {
    const visit = context();
    if (visit?.key !== this.visit?.key) {
      this.reset(visit);
    }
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
      const view = page && this.nav.inside ? this.viewContext(page, rows) : null;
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
    const reviewable =
      page?.pr &&
      !page.error &&
      !page.loading &&
      ["detail", "conversation", "diff", "files", "edit"].includes(page.kind);
    const reviewCount = reviewable ? this.review!.drafts(page.pr!.number).filter((d) => d.body.trim()).length : 0;
    const title = page?.title ?? "Pull requests";
    const caption = this.narrow && page?.kind === "diff" ? title.split("/").at(-1)! : title;
    const refresh = (page?.kind === "list" || page?.kind === "detail") && rows.at(-1)?.id === "refresh";
    const stackAction = page?.kind === "stack" && rows.at(-1)?.id;
    const mergeAt =
      page?.kind === "detail" || page?.kind === "stack" ? rows.findIndex((item) => item.id === "merge-options") : -1;
    const onRefresh = refresh && !page?.onBack && page?.at === rows.length - 1;
    const normal = (_e: unknown, cx: Context) => this.leaveInput(cx);
    const root = v_flex()
      .id("prs")
      .on_size_change(({ width, height }, cx) => {
        // A utility can move below the terminal while a row is selected.
        // Width and height change independently on a stacked layout.
        const zoom = settings().zoom;
        const logical = width / zoom;
        this.short = height / zoom < 410;
        this.narrow = logical < 330;
        this.columnWidth = logical >= 700 ? Math.min(300, Math.floor(logical * 0.36)) : 0;
        if (this.page?.kind === "diff") {
          this.page.revealFile = true;
        }
        this.reveal = this.nav.inside;
        cx.notify();
      })
      .size_full()
      .overflow_hidden()
      .text_size(13)
      .text_color(t.foreground)
      .when(this.nav.enabled, (el) => this.nav.bindEditor(el, normal))
      .on_key_down((e, cx) => {
        if (this.typing && dialogShortcut(e, "cancel", "escape")) {
          normal(e, cx);
          cx.stop_propagation();
        }
      })
      .child(
        h_flex()
          .h(34)
          .flex_none()
          .px(this.narrow ? 4 : 7)
          .gap(this.narrow ? 3 : 6)
          .items_center()
          .border_b(1)
          .border_color(t.border)
          .when(!!page?.parent, (el) =>
            el.child(
              this.nav.mark(
                this.button(
                  "pr-back",
                  this.narrow ? "←" : `← ${backLabel(previousPage(page!)!)}`,
                  (cx) => this.current(page) && this.back(cx),
                  t,
                ).tooltip(
                  tooltip(
                    `Back to ${backLabel(previousPage(page!)!)}`,
                    [keys?.cancel, keys?.back].filter(Boolean).join(" or "),
                  ),
                ),
                !!page!.onBack && !this.typing,
              ),
            ),
          )
          .when(!this.narrow, (el) =>
            el.child(
              svg("mods/workspace-chrome/prs.svg")
                .size(14)
                .text_color(t[sessionColor ?? "muted"]),
            ),
          )
          .child(
            div()
              .flex_1()
              .min_w(0)
              .truncate()
              .font_semibold()
              .tooltip(title)
              .when(page?.kind === "diff", (el) => el.text_ellipsis_middle())
              .child(caption),
          )
          .when(stackAction === "create-stack" || stackAction === "extend-stack", (el) =>
            el.child(
              this.button(
                "pr-stack-action",
                stackAction === "extend-stack" ? "Add to stack…" : "Create stack…",
                (cx) => this.pick(page!, rows.length - 1, cx, String(stackAction)),
                t,
              )
                .text_color(t.accent)
                .tooltip(tooltip("Review order", keys?.activateLast)),
            ),
          )
          .when(mergeAt >= 0, (el) =>
            el.child(
              this.button(
                "pr-merge",
                page?.kind === "stack" ? "Merge stack…" : "Merge…",
                (cx) => this.pick(page!, mergeAt, cx, "merge-options"),
                t,
              )
                .text_color(t.accent)
                .tooltip(tooltip("Review merge options", keys?.merge)),
            ),
          )
          .when(!!reviewable, (el) =>
            el.child(
              this.button(
                "pr-review",
                this.narrow && !reviewCount ? "Review" : `Review (${reviewCount})`,
                (cx) => this.reviewPage(page!, cx),
                t,
              )
                .text_color(t.accent)
                .tooltip(
                  tooltip("Review local comments", page?.kind === "diff" && page.browsing ? undefined : keys?.review),
                ),
            ),
          )
          .when(page?.kind === "list" && !page.loading && page.refreshing, (el) =>
            el.child(div().text_size(11).text_color(t.muted).child("Updating…")),
          )
          .when(!!page?.recent, (el) =>
            el.child(
              div()
                .text_size(11)
                .text_color(t.muted)
                .child("Recent")
                .tooltip(tooltip("Loaded within 30 seconds", shortcut(keys?.activateLast, "to refresh"))),
            ),
          )
          .when(refresh, (el) =>
            el.child(
              this.nav.mark(
                div()
                  .id("pr-refresh")
                  .p(5)
                  .flex_none()
                  .rounded(5)
                  .cursor_pointer()
                  .text_color(t.muted)
                  .hover((el) => el.bg(t.hover).text_color(t.foreground))
                  .tooltip(tooltip("Refresh", keys?.activateLast))
                  .on_click((_e, cx) => this.pick(page!, rows.length - 1, cx, "refresh"))
                  .child(svg("mods/workspace-chrome/refresh.svg").size(15)),
                onRefresh,
              ),
            ),
          )
          .child(
            this.button(
              "pr-close",
              "×",
              () => {
                if (page === this.page && visit?.key === context()?.key) {
                  this.nav.close();
                }
              },
              t,
            ),
          ),
      );
    if (!page) {
      return this.nav.frame(
        root.child(
          div().p(14).text_color(t.muted).child("Select a local session and terminal to review pull requests."),
        ),
      );
    }
    const composing = page.kind === "edit" && page.parent?.kind === "diff";
    if (page.kind === "diff") {
      root.child(this.fileStrip(page, t, keys));
    } else if (this.review && !composing) {
      root.child(
        div()
          .px(12)
          .py(5)
          .flex_none()
          .truncate()
          .text_color(t.muted)
          .text_size(11)
          .child(`${this.visit!.space.name}  /  ${this.review.repo}`),
      );
    }
    if (page.kind === "ready" || page.loading || page.posting || (page.refreshing && !rows.length)) {
      root.child(
        div()
          .p(14)
          .text_color(t.muted)
          .child(
            !page.posting
              ? "Loading…"
              : page.kind === "batch" || page.kind === "confirm-action"
                ? "Updating GitHub…"
                : page.kind === "deliver" && page.target
                  ? "Sending…"
                  : "Posting…",
          ),
      );
    }
    if (page.error || page.note) {
      root.child(
        div()
          .px(12)
          .py(6)
          .text_color(page.error ? t.ansi1 : page.warning || page.kind === "diff" ? t.ansi3 : t.ansi2)
          .child((page.error || page.note)!),
      );
    }
    if (page.kind === "link" && !page.loading) {
      root.child(
        div()
          .mx(10)
          .my(6)
          .px(8)
          .h(36)
          .rounded(7)
          .border_1()
          .border_color(this.typing ? t.accent : t.border)
          .bg(t.input)
          .child(Input.new(this.linkInput).size_full().text_size(13).text_color(t.foreground)),
      );
    }
    if (page.kind === "edit") {
      if (page.parent?.kind === "diff") {
        return this.nav.frame(root.child(this.commentPopup(page, page.parent, rows, t)));
      }
      root
        .child(div().px(12).py(4).truncate().text_color(t.muted).child(location(page.draft.anchor)))
        .child(this.draftEditor(t).mx(10));
    }
    if (rows.length) {
      const diff = page.kind === "diff";
      const reveal = !onRefresh && page.at >= 0 && (this.reveal || previous !== page.at);
      if (reveal && diff) {
        // The native default scrolls just far enough to reveal its target.
        // Request the cursor directly for motion, including G and paging.
        if (page.top === undefined) {
          this.lines.scroll_to_item(page.at);
        } else {
          const center = readingCenter(
            page.at,
            page.top,
            page.rows.length,
            this.lines.viewport_size().height,
            patchHeight(),
          );
          this.lines.scroll_to_item(center, "center");
        }
        page.top = undefined;
      }
      this.reveal = false;
      root.child(diff ? this.diffBody(page, t, keys) : this.list(page, refresh ? rows.slice(0, -1) : rows, t, reveal));
      if (diff) {
        const visual = page.visual !== undefined;
        const selected = page.rows[page.at];
        const code = !!selected?.anchor && !page.onBack;
        const pick = page.onBack ? "Back" : selected?.threads ? "Thread" : "";
        const cancel = shortcut(keys?.cancel, "Cancel");
        root.child(
          h_flex()
            .flex_none()
            .px(10)
            .h(28)
            .items_center()
            .text_size(11)
            .gap(6)
            .text_color(visual ? VISUAL_ACCENT : t.muted)
            .when(visual, (el) =>
              el.child(
                div()
                  .flex_none()
                  .px(5)
                  .py(2)
                  .rounded(4)
                  .font_semibold()
                  .bg(VISUAL_ACCENT)
                  .text_color(t.canvas)
                  .child("VISUAL LINE"),
              ),
            )
            .child(
              div()
                .min_w(0)
                .flex_1()
                .truncate()
                .child(
                  page.browsing !== undefined
                    ? this.typing
                      ? hints(
                          shortcut(whistle?.desktop?.submit ?? "Enter", "Open"),
                          shortcut(whistle?.desktop?.cancel ?? "Esc", "Navigate"),
                        )
                      : this.narrow
                        ? hints(
                            shortcut(keys?.type, "Filter"),
                            shortcut(keys?.pick, "Open"),
                            shortcut(keys?.cancel, "Back"),
                          )
                        : hints(
                            shortcut(keys?.move, "Move"),
                            shortcut(keys?.type, "Filter"),
                            shortcut(keys?.pick, "Open"),
                            cancel,
                          )
                    : visual
                      ? this.narrow
                        ? shortcut(keys?.move, "Extend")
                        : hints(shortcut(keys?.move, "Extend"), cancel)
                      : hints(
                          code ? shortcut(keys?.visual, "Select") : pick ? shortcut(keys?.pick, pick) : "",
                          shortcut(keys?.pan, "Pan"),
                        ),
                ),
            )
            .when(page.browsing === undefined && code, (el) =>
              el.child(
                this.button(
                  "pr-comment",
                  shortcut(keys?.comment, "Comment") || "Comment",
                  (cx) => {
                    if (this.current(page)) {
                      this.visual(page, "comment", cx);
                    }
                  },
                  t,
                ).text_color(visual ? VISUAL_ACCENT : t.accent),
              ),
            ),
        );
      }
    }
    return this.nav.frame(root);
  }
}
