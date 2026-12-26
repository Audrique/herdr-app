import { blockOptions, textOption, dismiss } from "./host-options.js";
// Worktree dialog: { space, action: "new" | "open" | "remove" } or
// { folder, machine } for a repo without a space; optional { branch, tab, argv }.

import type { Context, AsyncContext } from "gpui-kit";
import type { Theme } from "../../frontend.js";
import type { SpaceInfo, PaneInfo, ExecResult } from "herdr";
import { View, div } from "gpui-kit";
import { DialogKeys, dialogBorder, dialogOutline } from "./dialog-keys.js";
import { listIndex, listMotion } from "./selection.js";
import { v_flex, h_flex, InputState, Input, Scrollbar, ScrollHandle } from "gpui-base";
import { run, theme, spaces, panes, terminals, exec, home, appHome, readTextFile } from "herdr";

type Repo = NonNullable<Awaited<ReturnType<typeof repoOf>>>;
interface Checkout {
  path: string;
  branch: string | null;
  main: boolean;
  at: number;
}
interface Submodule {
  name: string;
  dir: string;
  pinned: string;
}

// Where a space is now: its first terminal's live folder, else where it was made.
function place(s: Partial<SpaceInfo> | undefined, all = panes()) {
  if (!s) {
    return null;
  }
  const tabs = new Set((s.tabs ?? []).map((c) => c.id));
  return all.find((p) => tabs.has(p.tab) && p.cwd)?.cwd || s.folder || null;
}

// The mod owns this preference; paths belong to the space's machine, not the app.
async function root(userHome: string) {
  const raw = await readTextFile(`${appHome()}/settings.json`);
  const directory = (raw === null ? {} : JSON.parse(raw))?.worktrees?.directory ?? "~/.herdr/worktrees";
  if (typeof directory !== "string" || !directory.trim()) {
    throw new Error("worktrees.directory must be a non-empty path.");
  }
  let path = directory.replaceAll("\\", "/");
  if (path === "~" || path.startsWith("~/")) {
    path = userHome.replaceAll("\\", "/").replace(/\/$/, "") + path.slice(1);
  }
  if (!path.startsWith("/") && !/^[A-Za-z]:\//.test(path)) {
    throw new Error("worktrees.directory must be an absolute path or start with ~/.");
  }
  return path.replace(/\/+$/, "");
}
// Home as ~ (git says C:/Users/x where Windows says C:\Users\x).
const tilde = (path: string, userHome: string) => {
  const [p, h] = [path, userHome].map((s) => s.replaceAll("\\", "/"));
  return p.startsWith(h) ? `~${p.slice(h.length)}` : path;
};
const slug = (branch: string) => {
  const normalized = branch.normalize("NFC");
  const name = normalized.replaceAll(/[^\p{L}\p{M}\p{N}._-]+/gu, "-").replaceAll(/^-+|-+$/g, "");
  if (name) {
    return name;
  }
  // Hash the original name so symbol-only branches do not share a folder.
  let hash = 2_166_136_261;
  for (const char of normalized) {
    hash = Math.imul(hash ^ char.codePointAt(0)!, 16_777_619);
  }
  return `branch-${(hash >>> 0).toString(16).padStart(8, "0")}`;
};
const ago = (s: number) => {
  const d = Date.now() / 1000 - s;
  return d < 3600
    ? `${Math.max(1, Math.round(d / 60))}m`
    : d < 86_400
      ? `${Math.round(d / 3600)}h`
      : d < 86_400 * 60
        ? `${Math.round(d / 86_400)}d`
        : `${Math.round(d / 86_400 / 30)}mo`;
};

// Every checkout of a repo (`git worktree list`), the main one first, then
// the most recently committed: { path, branch, main, at }.
async function checkouts(repo: Repo, on: string | null | undefined) {
  const [list, refs] = await Promise.all([
    git(repo.main, ["worktree", "list", "--porcelain"], on),
    git(repo.main, ["for-each-ref", "--format=%(refname:short)%09%(committerdate:unix)", "refs/heads"], on),
  ]);
  if (!list.ok) {
    throw new Error(list.err || "git worktree list failed.");
  }
  const when = new Map<string, number>(
    refs.out
      .split("\n")
      .map((l) => l.split("\t"))
      .map(([b, at]) => [b, Number(at) || 0]),
  );
  const out: Array<Checkout> = [];
  for (const block of list.out.split(/\n\n+/)) {
    const lines = block.split("\n");
    const path = lines.find((l) => l.startsWith("worktree "))?.slice(9);
    if (!path || lines.some((l) => l === "bare" || l.startsWith("prunable"))) {
      continue;
    }
    const branch =
      lines
        .find((l) => l.startsWith("branch "))
        ?.slice(7)
        .replace(/^refs\/heads\//, "") ?? null;
    out.push({ path, branch, main: out.length === 0, at: branch ? (when.get(branch) ?? 0) : 0 });
  }
  return out.sort((a, b) => Number(b.main) - Number(a.main) || b.at - a.at);
}

// The space showing a checkout: its first terminal is in it (the deepest checkout wins).
function spaceOf(
  path: string,
  all: Array<Checkout>,
  on: string | null | undefined,
  spaceList: Array<SpaceInfo>,
  paneList: Array<PaneInfo>,
) {
  const inside = (p: string, dir: string) => p === dir || p.startsWith(dir + "/");
  return spaceList.find(
    (s) =>
      (s.machine ?? null) === (on ?? null) &&
      (() => {
        const at = place(s, paneList)?.replaceAll("\\", "/");
        if (!at || !inside(at, path)) {
          return false;
        }
        return !all.some((c) => c.path !== path && c.path.length > path.length && inside(at, c.path));
      })(),
  );
}

async function git(cwd: string, args: Array<string>, on: string | null | undefined, timeout?: number) {
  const r = await exec("git", args, { cwd, on, ...(timeout === undefined ? {} : { timeout }) });
  return { ok: r.code === 0, out: (r.stdout ?? "").trim(), err: (r.stderr ?? r.stdout ?? "").trim() };
}

// The submodule repos git keeps for a checkout (nested ones too, checked out
// or not): { name, dir, pinned }. `config` is the args that read its
// .gitmodules; `pinned` is the commit its parent records ("" if none).
async function modules(
  gitDir: string,
  config: Array<string>,
  on: string | null | undefined,
  out: Array<Submodule> = [],
  parent = "",
): Promise<Array<Submodule>> {
  const keys = await git(
    gitDir,
    ["--git-dir", gitDir, "config", ...config, "-z", "--get-regexp", String.raw`^submodule\..*\.path$`],
    on,
  );
  if (!keys.ok) {
    return out;
  } // no .gitmodules, or no submodules in it
  // -z: "key\nvalue" records ended by NUL, so names and paths may hold spaces.
  for (const record of keys.out.split("\0").filter(Boolean)) {
    const at = record.indexOf("\n");
    const name = record.slice("submodule.".length, at - ".path".length);
    const dir = `${gitDir}/modules/${name}`;
    if (!(await git(gitDir, ["--git-dir", dir, "rev-parse", "--git-dir"], on)).ok) {
      continue;
    } // never checked out
    const pinned = await git(gitDir, ["--git-dir", gitDir, "rev-parse", `HEAD:${record.slice(at + 1)}`], on);
    // Names are only unique within their parent: nested ones carry its name.
    out.push({ name: parent + name, dir, pinned: pinned.ok ? pinned.out : "" });
    if ((await git(gitDir, ["--git-dir", dir, "cat-file", "-e", "HEAD:.gitmodules"], on)).ok) {
      await modules(dir, ["--blob", "HEAD:.gitmodules"], on, out, `${parent + name}/`);
    }
  }
  return out;
}

// The worktree's submodules, and the names of those with commits that exist
// nowhere else: not on a remote, and not the commit the parent pins (git
// fetches that by hash, so it is often on no remote branch here).
async function submodules(top: string, on: string | null | undefined) {
  const gitDir = await git(top, ["rev-parse", "--absolute-git-dir"], on);
  if (!gitDir.ok) {
    throw new Error(gitDir.err || "git rev-parse failed.");
  }
  const mods = await modules(gitDir.out, ["--file", `${top}/.gitmodules`], on);
  const unpushed = [];
  for (const m of mods) {
    const local = await git(
      gitDir.out,
      ["--git-dir", m.dir, "rev-list", "-n1", "--all", "--not", "--remotes", ...(m.pinned ? [m.pinned] : [])],
      on,
    );
    if (!local.ok) {
      throw new Error(local.err || `Couldn't check submodule ${m.name}.`);
    }
    if (local.out) {
      unpushed.push(m.name);
    }
  }
  return { mods, unpushed };
}

// The repo a folder belongs to: its main checkout and name, and whether
// the folder is itself a linked worktree. null outside git.
async function repoOf(folder: string, on: string | null | undefined) {
  const [top, common] = await Promise.all([
    git(folder, ["rev-parse", "--show-toplevel"], on),
    git(folder, ["rev-parse", "--path-format=absolute", "--git-common-dir"], on),
  ]);
  if (!top.ok) {
    if (/^fatal: not a git repository\b/i.test(top.err)) {
      return null;
    }
    throw new Error(top.err || "git rev-parse --show-toplevel failed.");
  }
  if (!common.ok) {
    throw new Error(common.err || "git rev-parse --git-common-dir failed.");
  }
  const main = common.out.endsWith("/.git") ? common.out.slice(0, -5) : common.out;
  // A bare repo hidden beside its worktrees (<project>/.bare) is named after its project.
  const parts = main.split("/"),
    name = parts.at(-1) === ".bare" ? parts.at(-2) : parts.at(-1);
  return { top: top.out, main, name, linked: main !== top.out };
}

export default class Worktree extends View {
  declare on?: string | null;
  declare userHome: string;
  declare opening: boolean;
  declare text: string;
  declare list?: Array<Checkout>;
  declare at: number;
  declare input: InputState;
  declare error: string;
  declare scroll: ScrollHandle;
  declare keys: DialogKeys;
  declare busy: boolean;
  declare repo?: Repo | null;
  declare dirty: boolean;
  declare unpushed: Array<string>;
  declare root: string;
  declare folder: string;
  declare closingTerminals?: Set<string>;

  init(_props: unknown, cx: AsyncContext) {
    this.on = this.space()?.machine;
    this.userHome = this.on ? "" : home();
    this.opening = textOption("action") === "open";
    this.text = textOption("branch") ?? "";
    this.list = undefined; // open: the checkouts, once read
    this.at = 0;
    this.input = InputState.new({ value: this.text, placeholder: this.opening ? "filter worktrees" : "branch name" });
    this.input.on("change", (_e, cx) => {
      this.text = this.input.value();
      this.error = "";
      this.at = 0;
      if (this.opening) {
        this.scroll.scroll_to_item(0);
      }
      cx.notify();
    });
    this.input.on("submit", (_e, cx) => (this.opening ? this.open(this.shown()[this.at]) : this.go(cx)));
    this.scroll = ScrollHandle.new();
    this.keys = new DialogKeys(cx, textOption("action") === "remove" ? "remove" : "name", { name: this.input });
    this.busy = false;
    this.error = "";
    this.repo = undefined; // undefined: looking, null: not in git
    this.dirty = false;
    this.unpushed = [];
    cx.spawn(async (cx) => {
      try {
        if (this.on) {
          let result: ExecResult | undefined;
          try {
            result = await exec("sh", ["-c", 'printf %s "$HOME"'], { on: this.on });
          } catch {}
          if (!result || result.code !== 0 || !result.stdout.trim()) {
            result = await exec("powershell.exe", ["-NoProfile", "-Command", "[Console]::Write($HOME)"], {
              on: this.on,
            });
          }
          if (result.code !== 0 || !result.stdout.trim()) {
            throw new Error("Could not find the remote home folder.");
          }
          this.userHome = result.stdout.trim().replaceAll("\\", "/");
        }
        if (!this.opening && textOption("action") !== "remove") {
          this.root = await root(this.userHome);
        }
        this.folder = textOption("folder") || place(this.space()) || this.userHome;
        // The repo is set last: Enter does nothing until the warnings it consents to are known.
        const repo = await repoOf(this.folder, this.on);
        if (repo && textOption("action") === "remove") {
          this.dirty =
            (
              await git(
                repo.top,
                ["--no-optional-locks", "-c", "core.fsmonitor=false", "status", "--porcelain"],
                this.on,
              )
            ).out !== "";
          this.unpushed = (await submodules(repo.top, this.on)).unpushed;
        }
        if (repo && this.opening) {
          this.list = await checkouts(repo, this.on);
        }
        this.repo = repo;
        cx.notify();
        // The list (and with it the filter input) only mounts once loading is
        // done, so the keyboard must move there now — a focus call made while
        // loading lands on nothing and the dialog stays keyboard-dead.
        if (repo && textOption("action") !== "remove") {
          this.keys.autofocus(cx, 100);
        }
        if (textOption("branch")) {
          await this.work(cx);
        }
      } catch (error) {
        this.repo = null;
        this.error = String(error);
        cx.notify();
      }
    });
  }

  space(): Partial<SpaceInfo> | undefined {
    const space = textOption("space");
    const folder = textOption("folder");
    return (
      spaces().find((s) => s.id === space) ??
      (folder ? { folder, machine: textOption("machine") ?? null, name: "" } : undefined)
    );
  }

  close() {
    dismiss();
  }

  go(cx: Context) {
    if (this.busy || !this.repo) {
      return;
    }
    cx.spawn(async (cx) => this.work(cx));
  }

  async work(cx: Context) {
    const remove = textOption("action") === "remove";
    if (this.busy || !this.repo || (remove && !this.repo.linked)) {
      return;
    }
    this.busy = true;
    this.error = "";
    cx.notify();
    try {
      this.error = remove ? await this.remove(cx) : await this.create();
    } catch (error) {
      this.error = String(error);
    }
    this.busy = false;
    if (!this.error) {
      this.close();
    }
    cx.notify();
  }

  async create() {
    const branch = this.text.trim();
    if (!branch) {
      return "Type a branch name.";
    }
    const path = `${this.root}/${this.repo!.name}/${slug(branch)}`;
    const exists = (await git(this.repo!.main, ["show-ref", "--verify", "--quiet", `refs/heads/${branch}`], this.on))
      .ok;
    const add = exists ? ["worktree", "add", path, branch] : ["worktree", "add", "-b", branch, path, "HEAD"];
    const r = await git(this.repo!.top, add, this.on, 600_000);
    if (!r.ok) {
      return r.err || "git worktree add failed.";
    }
    const p = blockOptions();
    // Leave spaces unnamed so they follow the checkout folder and nest under the repo.
    run("space.new", { folder: path, machine: this.on ?? "", tab: p.tab, argv: p.argv });
    return "";
  }

  shown() {
    const f = this.text.trim().toLowerCase();
    return (this.list ?? []).filter((c) => !f || `${c.branch ?? ""} ${c.path}`.toLowerCase().includes(f));
  }

  open(c: Checkout) {
    if (!c) {
      return;
    }
    this.close();
    const s = spaceOf(c.path, this.list!, this.on, spaces(), panes());
    if (s) {
      run("space.select", { id: s.id });
    } else {
      run("space.new", { folder: c.path, machine: this.on ?? "" });
    }
  }

  async remove(cx: Context) {
    const s = this.space();
    const status = await git(
      this.repo!.top,
      ["--no-optional-locks", "-c", "core.fsmonitor=false", "status", "--porcelain"],
      this.on,
    );
    if (!status.ok) {
      return status.err || "git status failed.";
    }
    // git refuses a worktree with submodules unless forced, because their
    // history goes with it. The popup already showed what's at risk; only
    // risk that appeared since it opened gets one more warning.
    const { mods, unpushed } = await submodules(this.repo!.top, this.on);
    const changed = (status.out && !this.dirty) || unpushed.some((name) => !this.unpushed.includes(name));
    this.dirty ||= status.out !== "";
    this.unpushed = [...new Set([...this.unpushed, ...unpushed])];
    if (changed) {
      return "It changed since this opened. Enter again removes it anyway.";
    }
    const list = await git(this.repo!.main, ["-c", "core.quotePath=false", "worktree", "list", "--porcelain"], this.on);
    if (!list.ok) {
      return list.err || "git worktree list failed.";
    }
    const checkout = list.out
      .split(/\n\n+/)
      .map((record) => record.split("\n"))
      .find(([path]) => path === `worktree ${this.repo!.top}`);
    const lock = checkout?.find((field) => field === "locked" || field.startsWith("locked "));
    if (lock) {
      return lock === "locked" ? "This worktree is locked." : `This worktree is locked: ${lock.slice(7)}`;
    }

    if (s?.id) {
      const tabs = new Set(s.tabs!.map((tab) => tab.id));
      this.closingTerminals = new Set(
        panes()
          .filter((p) => p.terminal && tabs.has(p.tab))
          .map((p) => p.terminal!),
      );
      run("space.close", { id: s.id, confirmed: true });
    }
    // Closing the space queues the kills. Wait for its programs to stop writing.
    const deadline = Date.now() + 10_000;
    while (
      this.closingTerminals?.size &&
      terminals().some((t) => t.state === "live" && this.closingTerminals!.has(t.address))
    ) {
      if (Date.now() >= deadline) {
        return "The session's terminals haven't stopped yet. Try again after they exit.";
      }
      await cx.sleep(50);
    }
    const force = this.dirty || mods.length > 0;
    const r = await git(
      this.repo!.main,
      ["worktree", "remove", ...(force ? ["--force"] : []), this.repo!.top],
      this.on,
      600_000,
    );
    if (!r.ok) {
      return r.err || "git worktree remove failed.";
    }
    return "";
  }

  dialog() {
    return this.keys.bind(
      v_flex().id("worktree"),
      (key, cx) => {
        if (key === "enter" && !this.keys.typing) {
          if (this.opening) {
            this.open(this.shown()[this.at]);
          } else {
            this.go(cx);
          }
        } else if (this.opening && listMotion(key)) {
          this.at = listIndex(this.at, key, this.shown().length);
          this.scroll.scroll_to_item(this.at);
        } else {
          return;
        }
        cx.stop_propagation();
        cx.notify();
      },
      () => !!this.repo && !this.busy,
    );
  }

  renderOpen(t: Theme) {
    const r = this.repo;
    const rows = this.shown();
    const all = this.list ?? [];
    const spaceList = spaces();
    const paneList = panes();
    const row = (c: Checkout, i: number) => {
      const on = i === this.at;
      const there = spaceOf(c.path, all, this.on, spaceList, paneList);
      return v_flex()
        .id(`wt-${i}`)
        .flex_none()
        .h(44)
        .px(10)
        .justify_center()
        .rounded(7)
        .cursor_pointer()
        .when(on, (el) => el.bg(t.selected))
        .when(on && !this.keys.typing, dialogOutline)
        .when(!on, (el) => el.hover((s) => s.bg(t.hover)))
        .on_click(() => this.open(c))
        .child(
          h_flex()
            .gap(8)
            .items_center()
            .child(
              div()
                .flex_1()
                .min_w(0)
                .truncate()
                .text_color(t.foreground)
                .child(c.branch ?? "detached"),
            )
            .when(c.main, (el) => el.child(div().flex_none().text_size(11).text_color(t.dim).child("main checkout")))
            .when(Boolean(there), (el) => el.child(div().flex_none().text_size(11).text_color(t.accent).child("open")))
            .when(!there && c.at > 0, (el) =>
              el.child(div().flex_none().text_size(11).text_color(t.dim).child(ago(c.at))),
            ),
        )
        .child(
          div()
            .truncate()
            .text_size(11.5)
            .text_color(t.dim)
            .child(tilde(c.path, this.userHome ?? "")),
        );
    };
    const count = rows.length === all.length ? `${all.length} checkouts` : `${rows.length}/${all.length} checkouts`;
    const body = this.dialog()
      .size_full()
      .p(16)
      .gap(10)
      .bg(t.popover)
      .text_size(13)
      .child(
        h_flex()
          .child(
            div()
              .flex_1()
              .font_semibold()
              .text_color(t.foreground)
              .child(`Open worktree${r ? ` of ${r.name}` : ""}`),
          )
          .child(
            div()
              .text_size(11)
              .text_color(t.dim)
              .child(r ? count : ""),
          ),
      )
      .when(r === undefined || (r && this.list === undefined), (el) =>
        el.child(div().text_color(t.muted).child("\u2026")),
      )
      .when(r === null && !this.error, (el) =>
        el.child(
          div()
            .text_color(t.muted)
            .child(
              `${this.folder ? tilde(this.folder, this.userHome ?? "") : "This folder"} is not in a git repository.`,
            ),
        ),
      )
      .when(Boolean(this.error), (el) => el.child(div().text_color(t.blocked).child(this.error)))
      .when(Boolean(r && this.list), (el) =>
        el
          .child(
            dialogBorder(
              Input.new(this.input)
                .h(32)
                .px(10)
                .items_center()
                .rounded(6)
                .border(1)
                .border_color(this.keys.typing ? t.accent : t.input)
                .bg(t.background)
                .text_color(t.foreground),
              this.keys.typing,
              this.keys.typing || !rows.length,
            ),
          )
          .child(
            div()
              .relative()
              .flex_1()
              .min_h(0)
              .child(
                v_flex()
                  .id("wt-list")
                  .size_full()
                  .overflow_y_scroll()
                  .track_scroll(this.scroll)
                  .children(rows.map(row))
                  .when(rows.length === 0, (el) =>
                    el.child(div().p(10).text_color(t.dim).child("No matching worktrees.")),
                  ),
              )
              .child(Scrollbar.vertical("wt-list").absolute().inset_0()),
          ),
      )
      .child(
        h_flex()
          .flex_none()
          .items_center()
          .justify_end()
          .gap(6)
          .text_size(11)
          .text_color(t.dim)
          .child(
            div()
              .px(6)
              .py(3)
              .child(rows.length ? "↑↓ choose · ↵ open · esc close" : "esc close")
              .when(!r, dialogOutline),
          ),
      );
    return this.keys.frame(body, { fill: true, editable: !!r });
  }

  render(cx: Context) {
    const t = theme();
    if (this.opening) {
      return this.renderOpen(t);
    }
    const remove = textOption("action") === "remove";
    const s = this.space();
    const r = this.repo;
    const title = remove ? `Remove worktree ${s?.name ?? ""}?` : `New worktree${r ? ` of ${r.name}` : ""}`;
    const detail =
      r === undefined
        ? "…"
        : r === null
          ? `${this.folder ? tilde(this.folder, this.userHome) : "This folder"} is not in a git repository.`
          : remove
            ? !r.linked
              ? "This is the repository's main checkout, not a worktree."
              : `Closes the session and deletes ${tilde(r.top, this.userHome)}. The branch stays.`
            : `A new session on a checkout in ${tilde(this.root, this.userHome)}/${r.name}/. A branch that exists is checked out; a new one starts from here.`;
    const blocked = !r || (remove && !r.linked);
    const body = this.dialog()
      .size_full()
      .p(16)
      .gap(10)
      .bg(t.popover)
      .text_size(13)
      .child(div().font_semibold().text_color(t.foreground).child(title))
      .when(r !== null || !this.error, (el) => el.child(div().text_color(t.muted).child(detail)))
      .when(remove && this.dirty, (el) =>
        el.child(div().text_color(t.blocked).child("It has uncommitted changes: they will be lost.")),
      )
      .when(remove && this.unpushed.length > 0, (el) =>
        el.child(
          div()
            .text_color(t.blocked)
            .child(`Submodule ${this.unpushed.join(", ")} has commits that aren't pushed anywhere: they will be lost.`),
        ),
      )
      .when(!remove && !blocked, (el) =>
        el.child(
          dialogBorder(
            Input.new(this.input)
              .h(32)
              .px(10)
              .items_center()
              .rounded(6)
              .border(1)
              .border_color(this.keys.typing ? t.accent : t.input)
              .bg(t.background)
              .text_color(t.foreground),
            this.keys.typing,
          ),
        ),
      )
      .when(Boolean(this.error), (el) => el.child(div().text_color(t.blocked).child(this.error)))
      .child(div().flex_1())
      .child(
        h_flex()
          .justify_end()
          .text_size(11)
          .text_color(t.dim)
          .gap(6)
          .when(this.busy, (el) => el.child(div().frames(["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"], 90)))
          .child(
            div()
              .px(6)
              .py(3)
              .when(blocked || remove, dialogOutline)
              .child(
                this.busy
                  ? "working…"
                  : blocked
                    ? "esc close"
                    : remove
                      ? "↵ remove · esc cancel"
                      : "↵ create · esc cancel",
              ),
          ),
      );
    return this.keys.frame(body, { fill: true, editable: !blocked && !remove && (!this.busy || this.keys.typing) });
  }
}
