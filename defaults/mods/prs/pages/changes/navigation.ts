import type { Anchor, Detail, FileChange, PullRow } from "../../../../types/pulls.js";
import type { PageReads } from "../../session/cache.js";
import { availableFiles, FILES_PER_BATCH, fileBatches, fileOffset } from "../../github/files.js";
import { FILE_HEIGHT } from "../measurements.js";
import { patchView } from "../../review/patch.js";
import { listIndex } from "../../shared/input/selection.js";
import type { NewPage, Page, PageOf, PageUpdate } from "../navigation.js";
import { preparePage, PageSelection } from "../navigation.js";
import { FileBrowser } from "./browser.js";
import type { InputState, VirtualListScrollHandle } from "gpui-base";
import type { AsyncContext, Context } from "gpui-kit";

interface ChangeHost {
  reveal?: boolean;
  readonly page: Page | null;
  readonly short?: boolean;
  readonly typing?: boolean;
  readonly columnWidth?: number;
  readonly fileScroll: VirtualListScrollHandle;
  readonly fileInput: InputState;
  readonly nav: { select(): void };
  leaveInput(cx: Context): void;
  current(page: NewPage): boolean;
  rows(page: Page): Array<PullRow>;
  show(page: NewPage, cx: Context): void;
  reviewReads(page: NewPage, active: () => boolean): PageReads;
  loadReview(page: PageOf<"files">, cx: Context, read: (api: PageReads, task: AsyncContext) => PageUpdate): void;
}

export function changesPage(pr: Detail, n: number, parent: Page, overview: Page): PageOf<"files"> {
  return preparePage({
    kind: "files",
    files: [],
    title: `#${pr.number} · Files changed`,
    parent,
    pr,
    n,
    at: 2,
    positions: (overview.positions ??= new Map()),
  });
}

export class ChangeNavigator {
  private readonly panel: ChangeHost;
  private readonly last = new WeakMap<Page, Pick<PageOf<"files">, "n" | "at" | "resume" | "selection">>();

  remember(page: PageOf<"files">) {
    if (!page.loading && !page.error && page.files.length) {
      const { n, at, resume, selection } = page;
      this.last.set(page.parent, { n, at, resume, selection });
    }
  }

  // R replaces Conversation and invalidates the file contents. Only the
  // reading position can follow it, and only for the exact same comparison.
  restoreAfterRefresh(previous: PageOf<"detail">, next: PageOf<"detail">, pr: Detail) {
    const before = previous.pr;
    if (
      before?.number === pr.number &&
      before.url === pr.url &&
      pr.headRefOid &&
      before.headRefOid === pr.headRefOid &&
      pr.baseRefOid &&
      before.baseRefOid === pr.baseRefOid
    ) {
      next.positions = previous.positions;
      const saved = this.last.get(previous);
      if (saved) {
        this.last.set(next, saved);
      }
    }
  }

  reopen(parent: Page, pr: Detail, cx: Context) {
    const saved = this.last.get(parent);
    this.showBatch(pr, saved?.n ?? 1, cx, saved);
  }

  constructor(panel: ChangeHost) {
    this.panel = panel;
  }

  showBatch(pr: Detail, n: number, cx: Context, saved?: Pick<PageOf<"files">, "at" | "resume" | "selection">) {
    const parent = this.panel.page?.kind === "files" ? this.panel.page.parent : this.panel.page;
    if (!parent) {
      return;
    }
    const page = changesPage(pr, n, parent, parent);
    if (saved) {
      Object.assign(page, saved);
    }
    this.panel.loadReview(page, cx, async (api) => ({ files: await api.files(pr, n) }));
  }

  browseList(list: PageOf<"files">, cx: Context) {
    const picked = list.selection.pick(this.panel.rows(list), list.at);
    const file = picked && (picked.item.file ?? list.files[0]);
    if (file) {
      this.browse(this.openFile(list, file, cx), "browse-files", cx);
    }
  }

  openFile(parent: PageOf<"files">, file: FileChange, cx: Context) {
    const at = this.panel.rows(parent).findIndex((row) => row.file === file);
    // Stepping or filtering in the diff can move outside the viewport
    // we left. Returning should then reveal the newly chosen file.
    if (at !== parent.at || (this.panel.page?.kind === "diff" && this.panel.page.parent !== parent)) {
      parent.resume = undefined;
    }
    parent.at = at;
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
    this.panel.show(page, cx);
    return page;
  }

  // The compact list has its own cursor. Looking around, then cancelling,
  // must leave the patch's cursor and horizontal scroll untouched.
  browse(page: PageOf<"diff">, key: string, cx: Context) {
    if (!this.panel.current(page)) {
      return;
    }
    const browser = page.browsing;
    if (!browser) {
      if (key !== "browse-files") {
        return;
      }
      this.panel.nav.select();
      this.panel.fileInput.set_value("");
      page.browsing = new FileBrowser(page.parent.n, page.parent.files, page.file);
      page.control = undefined;
      page.visual = undefined;
      page.note = undefined;
    } else if (key === "pick") {
      const file = browser.matches[browser.at];
      if (file) {
        this.chooseFile(page, file.filename, cx);
      }
      return;
    } else if (key === "cancel" || key === "back" || key === "browse-files") {
      if (this.panel.typing) {
        this.panel.leaveInput(cx);
      }
      page.browsing = undefined;
    } else if (key === "type") {
      this.panel.fileInput.focus();
    } else if (key === "left" || key === "right") {
      return this.turnBatch(page, key === "left" ? -1 : 1, cx);
    } else if (browser.matches.length) {
      const step = key === "page-down" ? 1 : key === "page-up" ? -1 : 0;
      browser.at = listIndex(browser.at + step * this.fileCount(page), key, browser.matches.length);
    }
    page.revealFile = true;
    cx.notify();
  }

  turnBatch(page: PageOf<"diff">, by: -1 | 1, cx: Context) {
    const browser = page.browsing;
    if (!browser || browser.pending || !this.panel.current(page)) {
      return;
    }
    if (this.panel.typing) {
      this.panel.leaveInput(cx);
    }
    const active = () => this.panel.current(page) && page.browsing === browser;
    cx.spawn(async (cx) => {
      if (!active()) {
        return;
      }
      await browser.turn(by, fileBatches(page.pr.changedFiles), (n) => {
        cx.notify();
        if (n === page.parent.n) {
          return Promise.resolve(page.parent.files);
        }
        const api = this.panel.reviewReads(page, active);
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
    if (!this.panel.current(page)) {
      return;
    }
    const browser = page.browsing;
    const next = (browser?.matches ?? page.parent.files).find((file) => file.filename === filename);
    if (!next || browser?.pending) {
      return;
    }
    if (this.panel.typing) {
      this.panel.leaveInput(cx);
    }
    this.panel.nav.select();
    if (next === page.file) {
      page.browsing = undefined;
      page.revealFile = true;
      cx.notify();
      return;
    }
    const list =
      browser && browser.n !== page.parent.n
        ? { ...page.parent, files: browser.files, n: browser.n, selection: new PageSelection("files") }
        : page.parent;
    this.openFile(list, next, cx);
  }

  // Keep the file list as the single Back destination. Even across a
  // GitHub page boundary, reveal the file currently being read on return.
  stepHunk(page: PageOf<"diff">, by: -1 | 1, cx: Context) {
    if (!this.panel.current(page)) {
      return;
    }
    if (this.panel.typing) {
      this.panel.leaveInput(cx);
    }
    const here = page.hunks.filter((start) => start <= page.at).length - 1;
    const start = page.hunks[here + by];
    if (start === undefined) {
      return;
    }
    this.panel.nav.select();
    page.control = undefined;
    page.visual = undefined;
    page.note = undefined;
    page.at = start + 1;
    page.browsing = undefined;
    page.top = start;
    this.panel.reveal = true;
    cx.notify();
  }

  stepFile(page: PageOf<"diff">, by: -1 | 1, cx: Context) {
    if (!this.panel.current(page)) {
      return;
    }
    const { pr, parent, file } = page;
    const files = parent.files;
    const index = files.indexOf(file);
    if (index < 0) {
      return;
    }
    const position = fileOffset(parent.n, index) + by;
    if (position < 0 || position >= availableFiles(pr.changedFiles)) {
      return;
    }
    this.panel.nav.select();
    if (files[index + by]) {
      return this.openFile(parent, files[index + by], cx);
    }
    const n = parent.n + by;
    const loading = changesPage(pr, n, page, parent.parent);
    this.panel.loadReview(loading, cx, async (api, task) => {
      const batch = await api.files(pr, n);
      if (!this.panel.current(loading)) {
        return;
      }
      const next = by > 0 ? batch[0] : batch.at(-1);
      if (!next) {
        throw new Error("No more files available.");
      }
      loading.parent = parent.parent;
      loading.files = batch;
      loading.loading = false;
      this.openFile(loading, next, task);
    });
  }

  // Load on demand, including drafts saved before this visit. A failed
  // lookup or Back during a request returns to the review without edits.
  showComment(page: PageOf<"review">, anchor: Anchor, cx: Context) {
    if (!this.panel.current(page)) {
      return;
    }
    const { pr } = page;
    let detail = page.parent;
    while (detail && detail.kind !== "detail") {
      detail = detail.parent;
    }
    if (!detail) {
      return;
    }
    const overview = detail;
    const list = changesPage(pr, 1, page, overview);
    this.panel.loadReview(list, cx, async (api, task) => {
      for (let n = 1; n <= fileBatches(pr.changedFiles); n++) {
        const files = await api.files(pr, n);
        if (!this.panel.current(list)) {
          return;
        }
        const file = files.find((f) => f.filename === anchor.path);
        if (file?.patch) {
          list.n = n;
          list.files = files;
          list.loading = false;
          list.parent = overview;
          const diff = this.openFile(list, file, task);
          diff.fromReview = page;
          const at = diff.rows.findIndex((r) => (anchor.side === "LEFT" ? r.oldLine : r.newLine) === anchor.line);
          if (at >= 0) {
            diff.at = at;
            diff.top = Math.max(0, at - 3);
          }
          return;
        }
        if (files.length < FILES_PER_BATCH || file) {
          break;
        }
      }
      throw new Error("No patch available for this comment.");
    });
  }

  fileColumn(page: PageOf<"diff">) {
    return this.panel.columnWidth && (page.browsing || page.parent.files.length > 1) ? this.panel.columnWidth : 0;
  }

  fileCount(page: PageOf<"diff">) {
    const count = (page.browsing?.matches ?? page.parent.files).length;
    if (this.fileColumn(page)) {
      const height = this.panel.fileScroll.viewport_size().height;
      return Math.min(count, Math.max(1, Math.floor(height / FILE_HEIGHT)));
    }
    if (page.browsing !== undefined) {
      return Math.min(count, this.panel.short ? 3 : 8);
    }
    return count < 2 || this.panel.short ? 0 : Math.min(count, 3);
  }
}
