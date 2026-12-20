// A lazy file browser for the focused pane's folder, with bounded read-only previews.
import type { Context, AsyncContext } from "gpui-kit";
import type { Theme } from "../../frontend.js";
import type { Visit, ScanRequest, Watch, Scan } from "../../types/repository.js";
import { View, div, svg } from "gpui-kit";
import { v_flex, h_flex, Editor, EditorState, ScrollHandle, Scrollbar } from "gpui-base";
import { spaces, panes, focused, exec, readTextFile, watchFolder, theme, settings, window, props, shared } from "herdr";
import { listIndex } from "./dialog-keys.js";
import { Utility } from "./utility.js";

interface FileVisit extends Visit {
  cwd: string;
}
interface Entry {
  name: string;
  dir: boolean;
}
interface Row extends Entry {
  path: string;
  open: boolean;
  parent: string;
  depth: number;
}

// The panels share data in one VM, but their host tasks belong to separate copies.
const scans = ((globalThis as typeof globalThis & { [key: symbol]: Map<string, Scan> })[
  Symbol.for("herdr.repoStatus.v2")
] ??= new Map());

async function repoStatus(
  root: string,
  on: string | null,
  { after, visiting, urgent, allowInactive }: ScanRequest,
  cx: Context,
  current: () => boolean,
) {
  const repo = JSON.stringify([on, root]),
    now = Date.now();
  for (const [key, scan] of scans) {
    if (scan.pollAt! <= now || (!scan.pollAt && scan.task.is_done())) scans.delete(key);
  }
  while (current()) {
    let scan = scans.get(repo);
    const pending = scan && !scan.pollAt && !scan.task.is_done();
    const reusable =
      scan?.status?.code === 0 &&
      Date.now() < scan.pollAt! &&
      (scan.started! >= after || (!urgent && Date.now() < scan.watchAt!));
    if (!reusable && (!pending || (visiting && scan!.started !== undefined && scan!.started < after))) {
      if (!allowInactive && window()?.active === false) return null;
      const next = {} as Scan;
      next.task = cx.spawn(async (cx) => {
        await cx.sleep(25); // Let both listeners for a watch batch join before starting Git.
        if (!allowInactive && window()?.active === false) return;
        next.started = Date.now();
        try {
          next.status = await exec(
            "git",
            [
              "--no-optional-locks",
              "-c",
              "core.fsmonitor=false",
              "status",
              "--porcelain=v1",
              "-z",
              "--no-renames",
              "--untracked-files=all",
            ],
            { cwd: root, on },
          );
        } catch (error) {
          next.error = error;
        } finally {
          const finished = Date.now(),
            duration = finished - next.started;
          const delay = duration < 500 ? 0 : Math.min(60000, 5 * duration);
          next.watchAt = finished + delay;
          next.pollAt = finished + Math.max(10000, delay);
          if (next.status?.code !== 0 && scans.get(repo) === next) scans.delete(repo);
        }
      });
      scans.set(repo, next);
      scan = next;
    }
    // Resume through our own host task, so another copy's close cannot cancel our follow-up work.
    while (current() && !scan!.pollAt && !scan!.task.is_done()) await cx.sleep(50);
    if (!current()) return null;
    if (!scan!.pollAt) continue; // The scanning copy closed or reloaded.
    return scan as Required<Pick<Scan, "pollAt" | "watchAt" | "started" | "status">> & Scan;
  }
  return null;
}

function location() {
  const space = spaces().find((s) => s.active),
    f = focused();
  const pane = f?.pane ? panes().find((p) => p.pane === f.pane) : null;
  const on =
    f?.pane === null ? (f.terminal?.includes("/") ? f.terminal.split("/")[0] : null) : (space?.machine ?? null);
  return { cwd: pane?.cwd || f?.cwd || space?.folder, on, space: space?.id };
}
const key = () => JSON.stringify(location());
const under = (root: string, path: string) => `${root.endsWith("/") ? root : root + "/"}${path}`;
const LANG: Record<string, string> = {
  ts: "js",
  tsx: "js",
  mts: "js",
  cts: "js",
  jsx: "js",
  mjs: "js",
  toml: "yaml",
  jsonc: "json",
  svelte: "html",
  vue: "html",
};
const PER_FOLDER = 500,
  TOTAL = 5000,
  ROW_HEIGHT = 30;

async function directory(path: string, on: string | null): Promise<Entry[]> {
  const windowsDirectory = async () => {
    // Windows PowerShell otherwise uses the console code page; exec decodes UTF-8.
    // Links keep directory attributes even when dangling; check their target.
    // Other reparse points (OneDrive's folders) have no LinkType and are folders.
    // PowerShell reads curly single quotes as quotes too, so they're doubled like '.
    const r = await exec(
      "powershell",
      [
        "-NoProfile",
        "-Command",
        "[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false); & { param($p) @(Get-ChildItem -LiteralPath $p -Force -ErrorAction Stop | Where-Object Name -ne '.git' | Select-Object -First 501 | ForEach-Object { @{ name=$_.Name; dir=($_.PSIsContainer -and (-not ($_.Attributes -band [IO.FileAttributes]::ReparsePoint) -or -not $_.LinkType -or ($_.Target -and [IO.Directory]::Exists(([IO.Path]::Combine([IO.Path]::GetDirectoryName($_.FullName), $_.Target[0])))))) } }) | ConvertTo-Json -Compress } '" +
          path.replace(/['‘’‚‛]/g, "$&$&") +
          "'",
      ],
      { on },
    );
    if (r.code !== 0) throw new Error(r.stderr || "Cannot list this folder");
    const result = JSON.parse(r.stdout || "[]");
    return Array.isArray(result) ? result : [result];
  };
  if (!on && window()?.platform === "windows" && !settings()?.wsl) return windowsDirectory();
  const script =
    'n=0; for p in "$1"/* "$1"/.[!.]* "$1"/..?*; do [ -e "$p" ] || [ -L "$p" ] || continue; name=${p##*/}; [ "$name" = .git ] && continue; if [ -d "$p" ]; then kind=d; else kind=f; fi; printf "%s\\0%s\\0" "$kind" "$name"; n=$((n+1)); [ "$n" -gt 500 ] && break; done; test -d "$1"';
  let r: import("herdr").ExecResult;
  try {
    r = await exec("sh", ["-c", script, "files", path], { on });
  } catch (e) {
    if (on && String(e).includes("cannot start sh: program not found")) return windowsDirectory();
    throw e;
  }
  if (r.code !== 0) throw new Error(r.stderr || "Cannot list this folder");
  const fields = r.stdout.split("\0"),
    out = [];
  for (let i = 0; i + 1 < fields.length; i += 2) out.push({ name: fields[i + 1], dir: fields[i] === "d" });
  return out;
}

export default class Files extends View {
  declare nav: Utility;
  declare scroll: ScrollHandle;
  declare saved: Map<string, { folders: Set<string>; file?: string | null; selected?: string }>;
  declare entries: Map<string, Entry[]>;
  declare folders: Set<string>;
  declare pending: Set<string>;
  declare marks: Record<string, string>;
  declare context: FileVisit;
  declare windowActive: boolean;
  declare loading: boolean;
  declare limited: boolean;
  declare file?: string | null;
  declare selected?: string;
  declare root: string;
  declare on: string | null;
  declare error: string | null;
  declare code?: EditorState | null;
  declare fileError?: string | null;
  declare preview?: string | null;
  declare revealed?: number | null;
  declare previewHeight?: number;

  init(_props: unknown, cx: AsyncContext) {
    this.nav = new Utility("files", cx, (key, cx) => this.navigate(key, cx));
    this.scroll = ScrollHandle.new();
    this.saved = new Map();
    this.entries = new Map();
    this.folders = new Set();
    this.pending = new Set();
    this.marks = {};
    this.refresh(cx);
    cx.timer.every(500, (cx) => this.refreshIfDue(cx));
  }

  refreshIfDue(cx: Context) {
    const active = window()?.active !== false,
      context = this.context;
    const refocused = active && this.windowActive === false;
    this.windowActive = active;
    if (!context) return;
    if (refocused && (context.dirtyAt || !context.watch)) context.catchUp = true;
    if (!active || this.loading) return;
    const now = Date.now();
    if (context.catchUp || (context.dirtyAt && now >= context.watchAt!) || now >= context.pollAt!) this.refresh(cx);
  }

  watch(root: string, context: FileVisit, cx: Context) {
    if (context.on || context.watch?.root === root) return;
    context.watch?.pending?.cancel();
    const watch: Watch = { root };
    context.watch = watch;
    cx.spawn(async (cx) => {
      try {
        while (this.context === context && context.watch === watch) {
          watch.pending = watchFolder(root);
          const paths = await watch.pending;
          if (paths.length && context.watch === watch && this.current(context)) {
            context.dirtyAt = Date.now() + 1;
            this.refreshIfDue(cx);
          }
        }
      } catch {
        if (context.watch === watch) context.watch = null;
      }
    });
  }

  current(context: FileVisit) {
    return this.context === context && key() === context.key;
  }

  async loadFolder(path: string, context: FileVisit) {
    const { on, cwd: root } = context;
    const entries = await directory(path ? under(root, path) : root, on);
    if (!this.current(context) || (path && !this.folders.has(path))) return;
    const used = [...this.entries.entries()].filter(([p]) => p !== path).reduce((n, [, e]) => n + e.length, 0);
    this.entries.set(
      path,
      entries
        .slice(0, Math.max(0, Math.min(PER_FOLDER, TOTAL - used)))
        .sort((a, b) => Number(b.dir) - Number(a.dir) || a.name.localeCompare(b.name)),
    );
    if (entries.length > PER_FOLDER || used + entries.length > TOTAL) this.limited = true;
  }

  refresh(cx: Context) {
    const { cwd, on } = location(),
      next = key();
    const visiting = next !== this.context?.key;
    if (visiting) {
      if (this.context) {
        this.saved.set(this.context.key, { folders: this.folders, file: this.file, selected: this.selected });
        this.context.watch?.pending?.cancel();
      }
      const saved = this.saved.get(next);
      this.selected = saved?.selected;
      this.context = { key: next, cwd: cwd!, on, dirtyAt: 0 };
      this.root = cwd!;
      this.on = on;
      this.entries = new Map();
      this.folders = new Set(saved?.folders);
      this.pending = new Set();
      this.marks = {};
      this.show(null);
      this.error = null;
      this.limited = false;
      this.loading = false;
      if (saved?.file) this.show(saved.file, cx);
    }
    const context = this.context;
    const now = Date.now();
    if (!cwd) {
      context.catchUp = false;
      context.dirtyAt = 0;
      context.pollAt = now + 10000;
      return;
    }
    if (this.loading) return;
    if (context.catchUp && !context.dirtyAt) context.dirtyAt = now + 1;
    const request = {
      after: visiting ? now + 1 : context.dirtyAt || (context.lastStatus ?? -1) + 1,
      visiting,
      urgent: visiting || context.catchUp,
      allowInactive: visiting,
    };
    context.catchUp = false;
    context.pollAt = context.watchAt = now + 10000;
    this.loading = true;
    this.limited = false;
    cx.spawn(async (cx) => {
      try {
        this.watch(cwd, context, cx);
        const dirtyAtListing = context.dirtyAt;
        for (const path of ["", ...this.folders]) {
          if (!this.current(context)) return;
          await this.loadFolder(path, context);
        }
        const top = await exec("git", ["rev-parse", "--show-toplevel"], { cwd, on }).catch(() => null);
        if (!this.current(context)) return;
        const marks: Record<string, string> = {};
        let covered = dirtyAtListing;
        if (top?.code === 0) {
          const root = top.stdout.trim();
          const scan = await repoStatus(root, on, request, cx, () => this.context === context);
          if (!scan || !this.current(context)) return;
          const { status, started, pollAt, watchAt } = scan;
          context.lastStatus = started;
          context.pollAt = pollAt;
          context.watchAt = watchAt;
          covered = Math.min(dirtyAtListing, started);
          if (request.urgent && request.after > started) context.catchUp = true;
          if (status?.code === 0)
            for (const entry of status.stdout.split("\0").filter(Boolean).slice(0, TOTAL)) {
              const xy = entry.slice(0, 2);
              marks[under(root, entry.slice(3))] =
                xy === "??" || xy.includes("A") ? "A" : xy.includes("U") ? "U" : xy.includes("D") ? "D" : "M";
            }
        } else {
          context.watchAt = Date.now();
        }
        if (!this.current(context)) return;
        if (context.dirtyAt <= covered) context.dirtyAt = 0;
        this.marks = marks;
        this.error = null;
      } catch (e) {
        if (this.current(context)) this.error = String(e);
      } finally {
        if (this.context === context) this.loading = false;
        cx.notify();
      }
    });
  }

  toggle(path: string, cx: Context) {
    if (this.folders.has(path)) {
      for (const folder of [...this.folders])
        if (folder === path || folder.startsWith(path + "/")) {
          this.folders.delete(folder);
          this.entries.delete(folder);
        }
    } else {
      this.folders.add(path);
      if (!this.entries.has(path) && !this.pending.has(path)) {
        const context = this.context;
        this.pending.add(path);
        cx.spawn(async (cx) => {
          try {
            await this.loadFolder(path, context);
          } catch (e) {
            if (this.current(context)) this.error = String(e);
          } finally {
            if (this.context === context) this.pending.delete(path);
            cx.notify();
          }
        });
      }
    }
    cx.notify();
  }

  show(path: string | null, cx?: Context) {
    this.code?.release();
    this.code = null;
    this.file = path;
    this.fileError = null;
    this.preview = null;
    this.revealed = null;
    if (!path || !cx) return;
    const context = this.context,
      root = this.root,
      on = this.on;
    cx.spawn(async (cx) => {
      try {
        const text = await readTextFile(under(root, path), { on });
        if (this.file !== path || !this.current(context)) return;
        if (text === null) {
          this.fileError = "This file is no longer available";
          return;
        }
        if (text.includes("\0")) {
          this.fileError = "Binary file · no text preview";
          return;
        }
        const t = theme(),
          ext = path.includes(".") ? path.split(".").pop()! : "txt";
        this.preview = text.length > 400000 ? `${text.slice(0, 400000)}\n… (file truncated)` : text;
        const code = EditorState.new({
          language: LANG[ext] ?? ext,
          readonly: true,
          value: this.preview,
          syntax: {
            keyword: t.ansi5,
            string: t.ansi2,
            comment: t.dim,
            function: t.ansi4,
            type: t.ansi3,
            number: t.ansi1,
            constant: t.ansi6,
          },
        });
        this.code = code;
        // A focused native Input would take keys away from Whistle. In TYPE
        // leave its ordinary selection and copy behavior alone.
        code.on("focus", () => {
          if (this.code !== code || !this.nav.enabled || shared("whistle")?.mode !== "whistle") return;
          this.nav.select();
          // Return native keyboard ownership to a visible pane. Merely
          // blurring the editor can leave the next key without a focus path.
          this.nav.restoreFocus(code);
        });
      } catch {
        if (this.file === path && this.current(context))
          this.fileError = "Cannot preview this file (binary, too large, or unreadable)";
      } finally {
        cx.notify();
      }
    });
  }

  // Use the same visible order for keyboard motion, rendering and scroll indices.
  rows(prefix = "", depth = 0, out: Row[] = []) {
    if (out.length >= TOTAL || depth > 40) return out;
    for (const { name, dir } of this.entries.get(prefix) ?? []) {
      if (out.length >= TOTAL) break;
      const path = prefix ? `${prefix}/${name}` : name,
        open = dir && this.folders.has(path);
      out.push({ path, name, dir, open, parent: prefix, depth });
      if (open) this.rows(path, depth + 1, out);
    }
    return out;
  }

  selectedIndex(rows: Row[]) {
    const at = rows.findIndex((row) => row.path === this.selected);
    if (at >= 0) return at;
    // On a return visit, the saved child may still be loading. Don't replace
    // its path with the temporary selection on the first render.
    if (!this.loading) this.selected = rows[0]?.path;
    return 0;
  }

  openRow(row: Row, cx: Context) {
    this.selected = row.path;
    if (row.dir) return this.toggle(row.path, cx);
    this.show(row.path, cx);
    cx.notify();
  }

  movePreview(key: string) {
    if (!this.code || !["up", "down", "first", "last", "page-up", "page-down"].includes(key)) return;
    // EditorState and JS both use UTF-16 offsets. Start at the native cursor so
    // mouse selections work too, and skip the phantom row after a final LF.
    const text = this.preview!;
    const startOf = (at: number) => (at > 0 ? text.lastIndexOf("\n", at - 1) + 1 : 0);
    let at = startOf(this.code.selected_range().start);
    if (key === "first") at = 0;
    else if (key === "last") at = startOf(text.length - 1);
    else {
      const page = key === "page-up" || key === "page-down";
      const steps = page ? Math.max(1, Math.floor((this.previewHeight ?? 0) / (settings().font_size * 1.5)) - 1) : 1;
      for (let i = 0; i < steps; i++) {
        if (key === "up" || key === "page-up") {
          if (!at) break;
          at = startOf(at - 1);
        } else {
          const next = text.indexOf("\n", at) + 1;
          if (!next || next === text.length) break;
          at = next;
        }
      }
    }
    this.code.set_selected_range({ start: at, end: at });
  }

  navigate(key: string, cx: Context) {
    if (!this.nav.inside || key === "type") return;
    if (key === "cancel" || (this.file && key === "left")) {
      if (this.file) this.show(null);
      else this.nav.back();
    } else if (this.file) {
      this.movePreview(key);
    } else {
      const rows = this.rows(),
        at = this.selectedIndex(rows),
        row = rows[at];
      if (!row) return;
      if (key === "pick" || (key === "right" && !row.open)) return this.openRow(row, cx);
      if (key === "left") {
        if (row.open) return this.toggle(row.path, cx);
        this.selected = row.parent || row.path;
      } else if (key === "right") {
        if (rows[at + 1]?.parent === row.path) this.selected = rows[at + 1].path;
      } else {
        const page = Math.max(1, Math.floor(this.scroll.viewport_size().height / ROW_HEIGHT) - 1);
        const delta = key === "page-up" ? -page : key === "page-down" ? page : 0;
        this.selected = rows[listIndex(at + delta, key, rows.length)].path;
      }
      this.revealed = null;
    }
    cx.notify();
  }

  renderRow(row: Row, selected: boolean, inside: boolean, t: Theme, mono: string) {
    const { path, name, dir, open } = row,
      mark = this.marks[under(this.root, path)];
    const indent = Math.min(row.depth, 6);
    const el = h_flex()
      .id(`file-${path}`)
      .relative()
      .h(ROW_HEIGHT)
      .flex_none()
      .pl(10 + indent * 18)
      .pr(12)
      .gap(8)
      .items_center()
      .rounded(6)
      .cursor_pointer()
      .tooltip(path)
      .when(selected, (el) => el.bg(inside ? t.selection : t.selected))
      .when(!selected, (el) => el.hover((s) => s.bg(t.hover)))
      .on_click((_e, cx) => {
        this.nav.select();
        this.openRow(row, cx);
      });
    for (let level = 0; level < indent; level++) {
      el.child(
        div()
          .absolute()
          .left(16 + level * 18)
          .top(0)
          .bottom(0)
          .w(1)
          .bg(t.border),
      );
    }
    el.child(
      dir
        ? svg(`mods/files/chevron-${open ? "down" : "right"}.svg`)
            .size(12)
            .flex_none()
            .text_color(t.dim)
        : div().w(12).flex_none(),
    )
      .child(
        svg(`mods/files/${dir ? "folder" : "file"}.svg`)
          .size(15)
          .flex_none()
          .text_color(dir ? t.muted : t.dim),
      )
      .child(
        div()
          .flex_1()
          .min_w(0)
          .truncate()
          .when(selected, (el) => el.font_semibold())
          .child(name),
      )
      .when(Boolean(mark), (el) =>
        el.child(
          div()
            .font_family(mono)
            .text_size(12)
            .text_color(mark === "A" ? t.ansi2 : mark === "D" || mark === "U" ? t.ansi1 : t.blocked)
            .child(mark),
        ),
      );
    return this.nav.mark(el, selected);
  }

  tree(t: Theme) {
    const rows = this.rows(),
      at = this.selectedIndex(rows),
      inside = this.nav.inside,
      enabled = this.nav.enabled;
    const reveal = inside && rows.length ? at : null;
    if (reveal != null && this.revealed !== reveal) this.scroll.scroll_to_item(reveal);
    this.revealed = reveal;
    const mono = settings().font_family ?? "JetBrains Mono";
    const list = v_flex()
      .id("files-tree")
      .absolute()
      .inset_0()
      .overflow_y_scroll()
      .track_scroll(this.scroll)
      .px(8)
      .py(7)
      .on_size_change((_size, cx) => {
        if (this.revealed != null) {
          this.scroll.scroll_to_item(this.revealed);
          cx.notify();
        }
      })
      .children(rows.map((row, i) => this.renderRow(row, enabled && i === at, inside, t, mono)))
      .when(Boolean(this.error) || !rows.length, (el) =>
        el.child(
          this.nav.mark(
            div()
              .p(8)
              .text_size(12)
              .text_color(t.dim)
              .child(this.error || (this.loading ? "Loading files…" : this.root ? "No files" : "No folder")),
            !rows.length,
          ),
        ),
      )
      .when(this.limited, (el) =>
        el.child(
          div()
            .p(8)
            .text_size(11)
            .text_color(t.dim)
            .child("File list limited to 500 entries per folder and 5,000 total"),
        ),
      );
    return div().relative().flex_1().min_h(0).child(list).child(Scrollbar.vertical("files-tree").absolute().inset_0());
  }

  render(cx: Context) {
    if (key() !== this.context?.key) this.refresh(cx);
    else this.refreshIfDue(cx);
    const t = theme(),
      bare = props()?.bare === true;
    const root = v_flex()
      .id("files")
      .size_full()
      .min_h(0)
      .overflow_hidden()
      .text_color(t.foreground)
      .text_size(13)
      .when(!bare, (el) => el.rounded(10).bg(t.background).border_1().border_color(t.border));
    const header = h_flex()
      .id("files-header")
      .h(bare ? 32 : 42)
      .flex_none()
      .px(14)
      .gap(8)
      .items_center()
      .text_size(12.5)
      .border_b(1)
      .border_color(t.border)
      .when(this.nav.enabled, (el) => el.cursor_pointer().on_click(() => this.nav.back()))
      .child(
        svg("mods/files/file.svg")
          .size(14)
          .flex_none()
          .text_color(this.nav.pane ? t.accent : t.muted),
      )
      .when(!this.file, (el) => el.child(div().font_semibold().child("Files")))
      .child(
        div()
          .flex_1()
          .min_w(0)
          .truncate()
          .when(!this.file, (el) => el.text_right().text_color(t.muted))
          .child(this.file ?? this.root?.split(/[\\/]/).pop() ?? ""),
      )
      .when(Boolean(this.file), (el) =>
        el.child(
          div()
            .id("files-back")
            .flex_none()
            .cursor_pointer()
            .text_color(t.accent)
            .on_click((_e, cx) => {
              cx.stop_propagation();
              this.nav.select();
              this.show(null);
              cx.notify();
            })
            .child("← Back to tree"),
        ),
      )
      .when(this.nav.enabled, (el) =>
        el.child(div().w(1).h(14).bg(t.border)).child(
          h_flex()
            .id("files-close")
            .size(20)
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(4)
            .cursor_pointer()
            .text_color(t.muted)
            .hover((s) => s.bg(t.hover).text_color(t.foreground))
            .tooltip("Close Files")
            .accessibility_label("Close Files")
            .on_click((_e, cx) => {
              cx.stop_propagation();
              this.nav.close();
            })
            .child(svg("mods/pane/close.svg").size(13)),
        ),
      );
    if (!this.file) return this.nav.frame(root.child(header).child(this.tree(t)));
    const font = settings();
    const preview = v_flex()
      .id("files-preview")
      .flex_1()
      .min_h(0)
      .overflow_hidden()
      .when(this.nav.enabled, (el) => el.m(6).rounded(6))
      .child(header)
      .child(
        v_flex()
          .id("files-content")
          .flex_1()
          .min_h(0)
          .when(this.nav.enabled, (el) => el.on_click(() => this.nav.select()))
          .on_size_change((size) => {
            this.previewHeight = size.height / (font.zoom ?? 1);
          })
          .child(
            this.code
              ? Editor.new(this.code).font_family(font.font_family).text_size(font.font_size).flex_1().min_h(0)
              : div()
                  .p(12)
                  .text_color(t.dim)
                  .child(this.fileError || "Loading file…"),
          ),
      );
    // A native read-only selection in terminal TYPE still needs a route
    // back to Normal. Keep copy/selection native until the bound action.
    const reader = this.nav.bindEditor(preview, () => {
      this.nav.normal();
      this.nav.restoreFocus(this.code!);
    });
    // A click can give the read-only editor focus for one frame before
    // restoreFocus reaches the pane. Handle Escape on that path as well.
    reader.on_key_down((e, cx) => {
      if (e.keystroke !== "escape" || !this.file || !this.nav.inside || shared("whistle")?.mode !== "whistle") return;
      cx.stop_propagation();
      this.navigate("cancel", cx);
    });
    return this.nav.frame(root.child(this.nav.mark(reader, true)));
  }
}
