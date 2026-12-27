import { blockOptions, textOption, dismiss } from "./shared/desktop/host-options.js";
// Worktree dialog: { space, action: "new" | "open" | "remove" } or
// { folder, machine } for a repo without a space; optional { branch, tab, argv }.

import type { Context, AsyncContext } from "gpui-kit";
import type { Theme } from "../../frontend.js";
import { View, div } from "gpui-kit";
import { DialogKeys, dialogBorder, dialogOutline } from "./shared/input/dialog-keys.js";
import { listIndex, listMotion } from "./shared/input/selection.js";
import { v_flex, h_flex, InputState, Input, Scrollbar, ScrollHandle } from "gpui-base";
import { run, theme, spaces, panes, home } from "herdr";

import { repoOf } from "./shared/projects/locations.js";
import type { Repo } from "./shared/projects/locations.js";
import { checkouts, git, openSpaces, root, slug, remoteHome, tilde } from "./checkouts.js";
import type { Checkout } from "./checkouts.js";
import { Removal, removalTarget } from "./removal.js";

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
export default class Worktree extends View {
  declare on?: string | null;
  declare userHome: string;
  declare opening: boolean;
  declare removing: boolean;
  declare sessionName?: string;
  declare text: string;
  declare list?: Array<Checkout>;
  declare at: number;
  declare input: InputState;
  declare error: string;
  declare scroll: ScrollHandle;
  declare keys: DialogKeys;
  declare busy: boolean;
  declare repo?: Repo | null;
  declare removal?: Removal;
  declare root: string;
  declare folder: string;

  init(_props: unknown, cx: AsyncContext) {
    const id = textOption("space");
    const space = id ? spaces().find((s) => s.id === id) : undefined;
    const folder = textOption("folder");
    const action = textOption("action");
    const branch = textOption("branch");
    const target = space ? removalTarget(space, panes()) : undefined;
    this.sessionName = space?.name;
    this.on = space ? space.machine : (textOption("machine") ?? null);
    this.userHome = this.on ? "" : home();
    this.opening = action === "open";
    this.removing = action === "remove";
    this.text = branch ?? "";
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
    this.keys = new DialogKeys(cx, this.removing ? "remove" : "name", { name: this.input });
    this.busy = false;
    this.error = "";
    this.repo = undefined; // undefined: looking, null: not in git

    cx.spawn(async (cx) => {
      try {
        if ((id && !target) || (this.removing && folder && target && folder !== target.folder)) {
          throw new Error("Session changed. Reopen the worktree dialog.");
        }
        if (this.on) {
          this.userHome = await remoteHome(this.on);
        }
        if (!this.opening && !this.removing) {
          this.root = await root(this.userHome);
        }
        this.folder = folder || target?.folder || this.userHome;
        // The repo is set last: Enter does nothing until the warnings it consents to are known.
        const repo = await repoOf(this.folder, this.on);
        if (repo?.linked && this.removing) {
          this.removal = new Removal(repo, this.on, target);
          await this.removal.inspect();
        }
        if (repo && this.opening) {
          this.list = await checkouts(repo, this.on);
        }
        this.repo = repo;
        cx.notify();
        // The list (and with it the filter input) only mounts once loading is
        // done, so the keyboard must move there now — a focus call made while
        // loading lands on nothing and the dialog stays keyboard-dead.
        if (repo && !this.removing) {
          this.keys.autofocus(cx, 100);
        }
        if (branch) {
          await this.work(cx);
        }
      } catch (error) {
        this.repo = null;
        this.error = String(error);
        cx.notify();
      }
    });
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
    const removal = this.removal;
    if (this.busy || !this.repo || (this.removing && !removal)) {
      return;
    }
    this.busy = true;
    this.error = "";
    cx.notify();
    try {
      this.error = removal ? await removal.remove(cx) : await this.create();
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
    const repo = this.repo;
    if (!repo) {
      return "No repository selected.";
    }
    const branch = this.text.trim();
    if (!branch) {
      return "Type a branch name.";
    }
    const path = `${this.root}/${repo.name}/${slug(branch)}`;
    const exists = (await git(repo.main, ["show-ref", "--verify", "--quiet", `refs/heads/${branch}`], this.on)).ok;
    const add = exists ? ["worktree", "add", path, branch] : ["worktree", "add", "-b", branch, path, "HEAD"];
    const r = await git(repo.top, add, this.on, 600_000);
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

  open(c: Checkout | undefined) {
    if (!c || !this.list) {
      return;
    }
    this.close();
    const s = openSpaces(this.list, this.on, spaces(), panes()).get(c.path);
    if (s) {
      run("space.select", { id: s.id });
    } else {
      run("space.new", { folder: c.path, machine: this.on ?? "" });
    }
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
    const opened = openSpaces(all, this.on, spaces(), panes());
    const row = (c: Checkout, i: number) => {
      const on = i === this.at;
      const there = opened.has(c.path);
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

  render() {
    const t = theme();
    if (this.opening) {
      return this.renderOpen(t);
    }
    const remove = this.removing;
    const unpushed = this.removal?.unpushed ?? [];
    const r = this.repo;
    const title = remove ? `Remove worktree ${this.sessionName ?? ""}?` : `New worktree${r ? ` of ${r.name}` : ""}`;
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
      .when(remove && this.removal?.dirty === true, (el) =>
        el.child(div().text_color(t.blocked).child("It has uncommitted changes: they will be lost.")),
      )
      .when(remove && unpushed.length > 0, (el) =>
        el.child(
          div()
            .text_color(t.blocked)
            .child(`Submodule ${unpushed.join(", ")} has commits that aren't pushed anywhere: they will be lost.`),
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
