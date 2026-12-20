import type { Context, AsyncContext } from "gpui-kit";
import type { Theme, LayoutNode } from "../../frontend.js";
import type { Pull, Detail, FileChange, Comment, Anchor, Draft } from "../../types/pulls.js";
import { View, div, svg } from "gpui-kit";
import {
  h_flex,
  v_flex,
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
  shared,
  spaces,
  terminals,
  theme,
  window,
} from "herdr";
import { listIndex, ListSelection } from "./dialog-keys.js";
import { Utility } from "./utility.js";
import { discover, github, matches, patchRows } from "./github.js";
import { Review, handoff, location, neighbors, reported, trackedBy } from "./review.js";

type Visit = NonNullable<ReturnType<typeof context>>;
type Agent = Awaited<ReturnType<typeof knownAgents>>[number];
type Action = (cx: Context) => void;
interface Row {
  id?: string;
  title?: string;
  action?: Action | null;
  heading?: string;
  subtitle?: string | null;
  tag?: string | null;
  text?: string;
  anchor?: Anchor;
}
interface PageState {
  title?: string;
  parent?: Page | null;
  at?: number;
  selection?: ListSelection<Row>;
  pr?: Detail;
  error?: string | null;
  note?: string;
  loading?: boolean;
  posting?: boolean;
  reports?: string;
}
type NewPage = PageState &
  (
    | { kind: "ready" | "list" }
    | { kind: "detail" }
    | { kind: "conversation"; pr: Detail; comments?: Comment[] }
    | { kind: "files"; pr: Detail; n: number; files?: FileChange[] }
    | { kind: "diff"; pr: Detail; rows: ReturnType<typeof patchRows>; width: number; pan: number }
    | { kind: "edit"; pr: Detail; draft: Draft }
    | { kind: "confirm"; pr: Detail; draft: Draft; parent: PageOf<"edit"> }
    | { kind: "agents"; pr: Detail; drafts: Draft[]; agents?: Agent[] }
  );
type Page = NewPage & {
  at: number;
  selection: ListSelection<Row>;
};
type PageOf<K extends NewPage["kind"]> = Page & { kind: K };
type Request = (api: ReturnType<typeof github> | null) => Promise<void | Partial<NewPage>>;

function visible(node: LayoutNode | undefined): boolean {
  if (!node || node.hidden) return false;
  if (node.type === "block") return node.id === "prs" && node.content?.mod === "prs";
  const children = node.children ?? [];
  if (node.type === "stack")
    return visible(children.find((c) => !c.hidden && c.id === node.active) ?? children.find((c) => !c.hidden));
  return children.some(visible);
}

function context() {
  if (checking() || !window()?.visible || !visible(layout())) return;
  const space = spaces().find((s) => s.active);
  const f = focused();
  const pane = panes().find((p) => p.pane === f?.pane);
  const cwd = pane?.cwd || f?.cwd || space?.folder;
  if (!space || space.machine || !cwd || !pane?.terminal || f!.shown || f!.space !== space.id || pane.tab !== f!.tab)
    return;
  return {
    space,
    cwd,
    key: JSON.stringify([shared("layout"), space.id, pane.tab, pane.pane, pane.terminal, cwd, pane.branch]),
  };
}

const row = (
  title: string,
  action: ((cx: Context) => void) | null,
  subtitle?: string | null,
  tag?: string | null,
  id = `action:${title}`,
) => ({ title, action, subtitle, tag, id });
const rowId = (item: Row) => item.id ?? (item.heading ? `heading:${item.heading}` : `text:${item.text}`);
const prose = (text: string) => ({ text });
const stats = (item: { additions: number; deletions: number }) => `+${item.additions}  −${item.deletions}`;
const summary = (pr: Pull) => `${pr.headRefName} → ${pr.baseRefName}  ·  @${pr.author?.login ?? "unknown"}`;
const label = (pr: Pull) => `#${pr.number}  ${pr.title}`;

export default class PullRequests extends View {
  declare nav: Utility;
  declare sending: Set<string>;
  declare page: Page | null;
  declare typing: boolean;
  declare scroll: ScrollHandle;
  declare lines: VirtualListScrollHandle;
  declare horizontal: ScrollHandle;
  declare input: TextareaState;
  declare review: Review | null;
  declare visit: Visit | null | undefined;
  declare pulls: Pull[];
  declare reveal: boolean;

  init(_props: unknown, cx: AsyncContext) {
    this.nav = new Utility("prs", cx, (key, cx) => this.navigate(key, cx));
    this.sending = new Set();
    // Hidden copies can stay mounted without another render. Retire the
    // owner during a request so reopening can't resume a follow-up command.
    if (!checking())
      cx.timer.every(200, (cx) => {
        const page = this.page;
        if ((page?.loading || page?.posting || this.typing) && !this.current(page)) {
          this.reset(null);
          cx.notify();
        }
      });
    this.scroll = ScrollHandle.new();
    this.lines = VirtualListScrollHandle.new();
    this.horizontal = ScrollHandle.new();
    this.input = TextareaState.new({ placeholder: "Write a review note…", rows: 4 });
    this.input.on("focus", (_e, cx) => {
      this.typing = true;
      this.nav.input(true);
      cx.notify();
    });
    this.input.on("blur", (_e, cx) => {
      this.typing = false;
      this.nav.input(false);
      cx.notify();
    });
    this.input.on("change", (_e, cx) => {
      const page = this.page;
      if (page?.kind !== "edit" || !this.current(page)) return;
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
  current(page: NewPage | null): this is this & { visit: Visit } {
    return !!this.visit && this.page === page && this.visit.key === context()?.key;
  }

  // exec itself is bounded by the host. A hidden/replaced page cannot start
  // the next command in a chain, especially a POST after verifying the SHA.
  execFor(page: NewPage) {
    return (...args: Parameters<typeof exec>) => {
      if (!this.current(page)) throw new Error("Review is no longer visible.");
      return exec(...args);
    };
  }

  client(page: NewPage) {
    return github(this.execFor(page), this.review!.repo);
  }

  reset(visit: Visit | null | undefined) {
    this.visit = visit;
    this.review = null;
    this.pulls = [];
    this.page = visit ? { kind: "ready", at: 0, selection: new ListSelection() } : null;
    this.reveal = true;
    if (this.typing) {
      this.typing = false;
      this.nav.input(false);
    }
  }

  show(page: NewPage, cx: Context) {
    this.page = page as Page;
    page.at ??= 0;
    page.selection ??= new ListSelection();
    this.reveal = true;
    if (page.kind === "edit") this.input.set_value(page.draft.body);
    cx.notify();
  }

  load(page: NewPage, cx: Context, request: Request) {
    page.loading = true;
    this.show(page, cx);
    cx.spawn(async (cx) => {
      try {
        const result = await request(this.review ? this.client(page) : null);
        if (this.current(page)) Object.assign(page, result);
      } catch (error) {
        if (this.current(page))
          page.error = `${error}${page.kind === "list" ? " Check gh installation and gh auth status." : ""}`;
      } finally {
        // Hidden views can remain mounted without rendering the transition.
        // Never reuse a page whose result was dropped while it was hidden.
        if (this.page === page && !this.current(page)) this.reset(null);
        page.loading = false;
        cx.notify();
      }
    });
  }

  refresh(cx: Context) {
    if (!this.current(this.page)) return;
    const visit = this.visit;
    this.review = null;
    const page: NewPage = { kind: "list", title: "Pull requests", at: 1 };
    this.load(page, cx, async () => {
      const { repo, branch } = await discover(this.execFor(page), visit.cwd);
      if (!this.current(page)) return;
      this.review = new Review(localStorage, visit.space.id, repo);
      const pulls = await this.client(page).list();
      if (!this.current(page)) return;
      this.pulls = pulls;
      this.review.associate(pulls, branch, []);
    });
  }

  open(number: number, cx: Context) {
    const parent = this.page!.kind === "list" ? this.page : this.page!.parent;
    this.load({ kind: "detail", title: `#${number}`, parent, at: 1 }, cx, async (api) => {
      const pr = await api!.pull(number);
      return { pr, title: `#${number} · ${pr.isDraft ? "DRAFT" : pr.state}` };
    });
  }

  files(pr: Detail, n: number, cx: Context) {
    const parent = this.page!.kind === "files" ? this.page!.parent : this.page;
    this.load({ kind: "files", title: `#${pr.number} · Files`, parent, pr, n }, cx, async (api) => ({
      files: await api!.files(pr, n),
    }));
  }

  diff(pr: Detail, file: FileChange, cx: Context) {
    const rows = patchRows(pr, file);
    const width = Math.max(
      300,
      rows.reduce((w, r) => Math.max(w, r.text.replaceAll("\t", "    ").length), 0) * settings().font_size + 80,
    );
    this.horizontal.scroll_to_item(0);
    this.show(
      {
        kind: "diff",
        parent: this.page,
        title: file.filename,
        pr,
        rows,
        width,
        pan: 0,
        at: Math.max(
          0,
          rows.findIndex((r) => r.anchor),
        ),
      },
      cx,
    );
  }

  edit(pr: Detail, cx: Context, anchor?: Anchor | null, existing?: Draft) {
    const draft = existing ? { ...existing } : { body: "", anchor, id: `${Date.now()}-${Math.random()}` };
    const page: NewPage = { kind: "edit", title: `#${pr.number} · Local draft`, parent: this.page, pr, draft };
    this.show(page, cx);
    this.input.focus();
  }

  leaveInput(cx: Context) {
    this.typing = false;
    this.nav.normal();
    this.nav.restoreFocus(this.input);
    cx.notify();
  }

  back(cx: Context) {
    const page = this.page;
    if (page && !this.current(page)) return;
    if (page?.posting || (page?.kind === "edit" && page.error)) return;
    if (this.typing) this.leaveInput(cx);
    if (page?.parent) this.show(page.parent, cx);
    else this.nav.back();
  }

  post(page: PageOf<"confirm">, cx: Context) {
    if (page.posting || !this.current(page)) return;
    const { pr, draft } = page;
    // A session switch can replace this page while the request is in flight.
    if (this.sending.has(draft.id)) return;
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
        if (this.current(page)) page.error = `${error} Check GitHub before retrying.`;
      } finally {
        this.sending.delete(draft.id);
        page.posting = false;
        cx.notify();
      }
    });
  }

  agents(pr: Detail, drafts: Draft[], cx: Context) {
    const page: NewPage = { kind: "agents", title: `#${pr.number} · New agent`, parent: this.page, pr, drafts };
    this.load(page, cx, async () => ({ agents: (await knownAgents()).filter((a) => a.installed) }));
  }

  start(page: PageOf<"agents">, agent: Agent, cx: Context) {
    if (!this.current(page)) return;
    try {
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

  listRows() {
    const rows = [];
    let group: string | undefined;
    for (const { number, pr, reason, count } of this.review!.rows(this.pulls)) {
      const section = reason ? "This session" : "Open in repository";
      if (section !== group) rows.push({ heading: section });
      group = section;
      rows.push(
        row(
          pr ? label(pr) : `#${number} · Tracked PR`,
          (cx) => this.open(number, cx),
          pr ? summary(pr) : "Not in the open list · Enter to view",
          [reason, pr?.isDraft && "Draft PR", count && `${count} local`].filter(Boolean).join(" · "),
          `pr:${number}`,
        ),
      );
    }
    if (!rows.length) rows.push(prose("No open pull requests."));
    if (this.pulls.length === 100) rows.push(prose("Showing the first 100 open PRs and tracked PRs."));
    return [...rows, row("Refresh", (cx) => this.refresh(cx))];
  }

  detailRows(page: PageOf<"detail">) {
    const pr = page.pr!;
    const item = this.review!.read()[pr.number];
    const pinned = item?.reason && item.reason !== "Hidden";
    const drafts = item?.drafts ?? [];
    const notes = drafts.filter((d) => d.body.trim());
    return [
      prose(pr.title),
      row(
        `${pr.changedFiles} ${pr.changedFiles === 1 ? "file" : "files"} changed`,
        (cx) => this.files(pr, 1, cx),
        summary(pr),
        stats(pr),
      ),
      row("Conversation", (cx) =>
        this.load({ kind: "conversation", title: `#${pr.number} · Comments`, parent: page, pr }, cx, async (api) => ({
          comments: await api!.conversation(pr),
        })),
      ),
      row("Write a comment", (cx) => this.edit(pr, cx), "Local until you choose Post"),
      ...(drafts.length ? [{ heading: `Local drafts · ${drafts.length}` }] : []),
      ...drafts.map((draft) =>
        row(draft.body, (cx) => this.edit(pr, cx, null, draft), location(draft.anchor), "Edit", `draft:${draft.id}`),
      ),
      ...(notes.length ? [row(`Send ${notes.length} to a new agent…`, (cx) => this.agents(pr, notes, cx))] : []),
      row(
        pinned ? "Untrack in this session" : "Track in this session",
        (cx) => {
          this.review!.update(pr.number, (entry) => {
            entry.reason = pinned ? "Hidden" : "Pinned";
          });
          cx.notify();
        },
        null,
        trackedBy(item),
      ),
      ...neighbors(pr, this.pulls, this.review!.repo).map(({ label: direction, pr: other }) =>
        row(`${direction} · ${label(other)}`, (cx) => this.open(other.number, cx), summary(other)),
      ),
      { heading: "Description" },
      prose(pr.body || "No description."),
      row("Refresh PR", (cx) => this.open(pr.number, cx)),
    ];
  }

  rows(page: Page): Row[] {
    if (page.loading || page.posting) return [];
    if (page.error && page.kind !== "edit")
      return [row(page.parent ? "Go back" : "Retry", (cx) => (page.parent ? this.back(cx) : this.refresh(cx)))];
    switch (page.kind) {
      case "ready":
        return [
          row("Load pull requests", (cx) => this.refresh(cx), this.visit!.cwd),
          prose("Uses gh for this checkout’s GitHub origin."),
        ];
      case "list":
        return this.listRows();
      case "detail":
        return this.detailRows(page);
      case "conversation": {
        const { pr } = page;
        return [
          ...page.comments!.flatMap((c) => [
            {
              heading: `@${c.user?.login ?? "unknown"} · ${c.path ? `${c.path}:${c.line ?? "outdated"}` : c.created_at.slice(0, 10)}`,
            },
            prose(c.body),
          ]),
          prose(page.comments!.length ? "Up to 100 conversation and 100 inline comments." : "No comments yet."),
          row("Write a comment", (cx) => this.edit(pr, cx)),
        ];
      }
      case "files": {
        const { pr, n } = page;
        return [
          ...(n > 1 ? [row("Previous files", (cx) => this.files(pr, n - 1, cx))] : []),
          ...page.files!.map((file) =>
            row(
              file.filename,
              file.patch ? (cx) => this.diff(pr, file, cx) : null,
              file.patch ? (file.previous_filename ?? file.status) : "No patch provided · binary or too large",
              stats(file),
              `file:${file.filename}`,
            ),
          ),
          ...(n * 100 < Math.min(pr.changedFiles, 3000) ? [row("More files", (cx) => this.files(pr, n + 1, cx))] : []),
          ...(pr.changedFiles > 3000 ? [prose("GitHub returns up to 3,000 files.")] : []),
          ...(!page.files!.length ? [prose("No changed files.")] : []),
        ];
      }
      case "diff":
        return page.rows;
      case "edit": {
        const { draft, pr } = page;
        const stale = draft.anchor && !matches(draft.anchor, pr);
        return [
          row("Done", (cx) => this.back(cx), page.error ? "Not saved" : "Auto-saved locally · i to edit"),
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
      case "confirm": {
        const { draft, pr } = page;
        return [
          row("Cancel", (cx) => this.back(cx)),
          row(`Post to #${pr.number}`, (cx) => this.post(page, cx), location(draft.anchor)),
          prose(draft.body),
        ];
      }
      case "agents":
        return [
          row("Cancel", (cx) => this.back(cx)),
          prose(
            `Start in ${this.visit!.cwd} with ${page.drafts.length} local note(s). Drafts stay here. No checkout or GitHub post.`,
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
    if (!this.current(page) || page.posting || page.loading) return;
    if (page.kind !== "diff" && !page.selection.listIds) return;
    const rows = this.rows(page);
    // A report can move a PR between groups; a draft can disappear. Resolve
    // against the row we drew, never whatever happens to occupy its index.
    const item =
      page.kind === "diff"
        ? rows[index]
        : clickedId !== undefined
          ? rows.find((r) => rowId(r) === clickedId)
          : page.selection.chosen(rows, index);
    if (!item) return;
    if (this.typing) this.leaveInput(cx);
    this.nav.select();
    page.at = page.kind === "diff" ? index : (page.selection.listIds?.indexOf(rowId(item)) ?? index);
    if (item.anchor) this.edit(page.pr!, cx, item.anchor);
    else item.action?.(cx);
    cx.notify();
  }

  navigate(key: string, cx: Context) {
    const page = this.page;
    if (this.typing || page?.posting) return;
    if (key === "cancel") return this.back(cx);
    if (!page || !this.current(page) || page.loading) return;
    const diff = page.kind === "diff";
    if (key === "type") {
      if (page.kind === "edit") this.input.focus();
      else if (diff) this.pick(page, page.at, cx);
      else if (page.pr && ["detail", "conversation", "files"].includes(page.kind)) this.edit(page.pr, cx);
      return;
    }
    if (key === "pick") return this.pick(page, page.at, cx);
    if (diff && (key === "left" || key === "right")) {
      const x = this.horizontal.offset().x;
      page.pan = key === "left" ? Math.max(0, x - 48) : x + this.horizontal.viewport_size().width + 47;
      this.horizontal.scroll_to_item(1);
    } else {
      const step = key === "page-up" ? -10 : key === "page-down" ? 10 : 0;
      const count = diff ? page.rows.length : page.selection.listIds?.length;
      if (!count) return;
      page.at = listIndex(page.at + step, key, count);
      this.reveal = true;
    }
    cx.notify();
  }

  button(id: string, title: string, action: (cx: Context) => void, t: Theme) {
    return div()
      .id(id)
      .px(6)
      .py(4)
      .rounded(5)
      .flex_none()
      .cursor_pointer()
      .text_color(t.muted)
      .hover((el) => el.bg(t.hover).text_color(t.foreground))
      .on_click((_e, cx) => action(cx))
      .child(title);
  }

  list(page: Page, rows: Row[], t: Theme) {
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
          .children(
            rows.map((item, index) => {
              const selected = this.nav.inside && !this.typing && page.at === index;
              const line = v_flex()
                .id(`pr-${index}`)
                .flex_none()
                .rounded(6)
                .px(9)
                .py(7)
                .gap(4)
                .when(selected, (el) => el.bg(t.selected))
                .when(!!item.action, (el) =>
                  el
                    .cursor_pointer()
                    .hover((s) => s.bg(t.hover))
                    .on_click((_e, cx) => this.pick(page, index, cx, rowId(item))),
                );
              if (item.heading) line.text_size(11).text_color(t.accent).truncate().child(item.heading);
              else if (item.text !== undefined) line.whitespace_normal().text_color(t.muted).child(item.text);
              else {
                line.tooltip(item.title!).child(
                  h_flex()
                    .gap(6)
                    .items_center()
                    .child(div().min_w(0).flex_1().truncate().font_medium().child(item.title!))
                    .when(!!item.tag, (el) =>
                      el.child(div().flex_none().text_size(11).text_color(t.accent).child(item.tag!)),
                    ),
                );
                if (item.subtitle) line.child(div().truncate().text_size(11).text_color(t.muted).child(item.subtitle));
              }
              return this.nav.mark(line, selected);
            }),
          ),
      )
      .child(Scrollbar.vertical("pr-list").absolute().inset_0());
  }

  patch(page: PageOf<"diff">, t: Theme) {
    const size = settings().font_size;
    const mono = settings().font_family ?? "JetBrains Mono";
    const selected = this.nav.inside ? page.at : -1;
    const height = Math.ceil(size * 1.8);
    const list = v_virtual_list(
      "pr-lines",
      page.rows.length,
      height,
      (i) => String(i),
      (range) =>
        page.rows.slice(range.start, range.end).map(({ text, anchor }, i) => {
          const color = text[0] === "+" ? t.ansi2 : text[0] === "-" ? t.ansi1 : null;
          return h_flex()
            .h(height)
            .px(6)
            .gap(10)
            .items_center()
            .font_family(mono)
            .text_size(size)
            .when(!!color, (el) => el.bg(`${color!}18`))
            .when(range.start + i === selected, (el) => el.bg(t.selected).border_l(3).border_color(t.accent))
            .child(
              div()
                .w(45)
                .text_right()
                .text_color(color ?? t.dim)
                .child(String(anchor?.line ?? "")),
            )
            .child(
              div()
                .flex_1()
                .truncate()
                .text_color(anchor ? t.foreground : t.muted)
                .child(text.replaceAll("\t", "    ")),
            );
        }),
    )
      .size_full()
      .track_scroll(this.lines)
      .on_item_click((id, cx) => this.pick(page, Number(id), cx));
    return this.nav.mark(
      div()
        .flex_1()
        .min_h(0)
        .m(6)
        .relative()
        .child(
          div()
            .id("pr-x")
            .size_full()
            .overflow_x_scrollbar()
            .track_scroll(this.horizontal)
            .child(div().w_full().min_w(page.width).h_full().child(list))
            .child(
              div()
                .absolute()
                .top(0)
                .left(Math.min(page.pan, page.width - 1))
                .size(1),
            ),
        )
        .child(Scrollbar.vertical("pr-lines").absolute().inset_0()),
      true,
    );
  }

  render() {
    const visit = context();
    if (visit?.key !== this.visit?.key) this.reset(visit);
    const t = theme(),
      page = this.page;
    // Core's label event can arrive after GitHub has answered. Read the live
    // snapshot in render so the open list also imports late reports, without
    // polling GitHub or starting a request for a label-provided URL.
    if (visit && page?.kind === "list" && this.review && !page.loading && !page.error) {
      const numbers = reported(visit.space, panes(), terminals(), this.review.repo);
      const reports = JSON.stringify([...numbers]);
      if (numbers.size && reports !== page.reports) {
        try {
          this.review.associate([], null, numbers);
        } catch (error) {
          page.error = `Cannot save session PRs: ${error}`;
        }
      }
      page.reports = reports;
    }
    const normal = (_e: unknown, cx: Context) => this.leaveInput(cx);
    const root = v_flex()
      .id("prs")
      .size_full()
      .overflow_hidden()
      .text_size(13)
      .text_color(t.foreground)
      .when(this.nav.enabled, (el) => this.nav.bindEditor(el, normal))
      .on_key_down((e, cx) => {
        if (e.key === "escape" && this.typing) {
          normal(e, cx);
          cx.stop_propagation();
        }
      })
      .child(
        h_flex()
          .h(34)
          .flex_none()
          .px(7)
          .gap(6)
          .items_center()
          .border_b(1)
          .border_color(t.border)
          .when(!!page?.parent, (el) =>
            el.child(this.button("pr-back", "←", (cx) => this.current(page) && this.back(cx), t)),
          )
          .child(svg("mods/workspace-chrome/prs.svg").size(14).text_color(t.muted))
          .child(
            div()
              .flex_1()
              .min_w(0)
              .truncate()
              .font_semibold()
              .child(page?.title ?? "Pull requests"),
          )
          .when(page?.kind === "list" && !page.loading, (el) =>
            el.child(this.button("pr-refresh", "Refresh", (cx) => this.current(page) && this.refresh(cx), t)),
          )
          .child(
            this.button(
              "pr-close",
              "×",
              () => {
                if (page === this.page && visit?.key === context()?.key) this.nav.close();
              },
              t,
            ),
          ),
      );
    if (!page)
      return this.nav.frame(
        root.child(div().p(14).text_color(t.muted).child("Select a local terminal in a GitHub checkout.")),
      );
    if (this.review)
      root.child(
        div()
          .px(12)
          .py(5)
          .flex_none()
          .truncate()
          .text_color(t.dim)
          .text_size(11)
          .child(`${this.review.repo}${page.pr ? ` #${page.pr.number}` : ""} · ${this.visit!.space.name}`),
      );
    if (page.loading || page.posting)
      root.child(
        div()
          .p(14)
          .text_color(t.muted)
          .child(page.posting ? "Posting…" : "Loading…"),
      );
    if (page.error || page.note)
      root.child(
        div()
          .px(12)
          .py(6)
          .text_color(page.error ? t.ansi1 : t.ansi2)
          .child((page.error || page.note)!),
      );
    if (page.kind === "edit") {
      root.child(div().px(12).py(4).truncate().text_color(t.muted).child(location(page.draft.anchor))).child(
        div()
          .mx(10)
          .p(7)
          .rounded(7)
          .h(105)
          .min_h(42)
          .border_1()
          .border_color(this.typing ? t.accent : t.border)
          .bg(t.input)
          .child(Textarea.new(this.input).size_full().text_size(13).text_color(t.foreground)),
      );
    }
    const rows = this.rows(page);
    if (rows.length) {
      const diff = page.kind === "diff";
      const previous = page.at;
      if (!diff) page.at = page.selection.reconcile(rows, page.at, rowId);
      if (page.at >= 0 && (this.reveal || previous !== page.at))
        (diff ? this.lines : this.scroll).scroll_to_item(page.at);
      this.reveal = false;
      root.child(diff ? this.patch(page, t) : this.list(page, rows, t));
      if (diff)
        root.child(div().px(12).py(6).text_size(11).text_color(t.muted).child("Click a line or press i to comment"));
    }
    return this.nav.frame(root);
  }
}
