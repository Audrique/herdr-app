import type { Context } from "gpui-kit";
import type { SpaceInfo, PaneInfo, FolderWatch, ExecResult, machines } from "herdr";
import type { Checkout } from "../../types/spaces.js";
import { exec, watchFolder, window } from "herdr";

type SessionPath = Pick<SpaceInfo, "id" | "folder"> & { machine?: string | null; tabs?: Array<{ id: string }> };
interface Location {
  machine: string | null;
  cwd: string;
  key: string;
}

export function place(space: SpaceInfo, panes: Array<PaneInfo>) {
  return spaceLocations([space], panes).locations[0].cwd;
}

export function spaceLocations(sp: Array<SessionPath>, ps: Array<PaneInfo>) {
  const spaceByTab = new Map<string, string>();
  const cwdBySpace = new Map<string, string>();
  for (const s of sp) {
    for (const tab of s.tabs ?? []) {
      spaceByTab.set(tab.id, s.id);
    }
  }
  // Pane order decides the first live folder, even for a space with multiple tabs.
  for (const pane of ps) {
    const id = spaceByTab.get(pane.tab);
    if (id && pane.cwd && !cwdBySpace.has(id)) {
      cwdBySpace.set(id, pane.cwd);
    }
  }
  const locations = sp.map((s) => {
    const machine = s.machine ?? null;
    const cwd = cwdBySpace.get(s.id) ?? s.folder;
    return { machine, cwd, key: JSON.stringify([machine, cwd]) };
  });
  return { spaceByTab, locations };
}
const base = (path: string) => path.replace(/\/+$/, "").split("/").pop() ?? "";
// A repo's name from its git folder: the folder holding .git, a bare repo's own
// name, or the folder holding a hidden bare repo (<project>/.bare).
const repoName = (common: string) => {
  if (common.endsWith("/.git")) {
    return base(common.slice(0, -5));
  }
  const own = base(common);
  return own === ".bare" ? base(common.slice(0, -own.length - 1)) : own.replace(/\.git$/, "");
};
const FALLBACK = 60_000;
// Hold a slot until both processes settle. Core allows 16 execs per machine
// and the macOS app has a low file descriptor limit.
const AT_ONCE = 6;
async function both(a: Promise<ExecResult>, b: Promise<ExecResult>) {
  const done = await Promise.allSettled([a, b]);
  const [left, right] = done;
  if (left.status === "rejected") {
    throw left.reason;
  }
  if (right.status === "rejected") {
    throw right.reason;
  }
  return [left.value, right.value];
}

export class CheckoutCache {
  readonly git: Record<string, Checkout | null> = {};
  readonly checked: Record<string, number> = {};
  readonly unsure = new Set<string>();
  readonly watching = new Map<string, FolderWatch>();
  private locations = new Map<string, Location>();
  private readonly pending = new Set<string>();
  private readonly ready = new Map<string | null, boolean>();
  private busy: Record<string, boolean> = {};
  private at: Record<string, string> = {};
  private refreshing = false;
  due(
    now: number,
    sp: Array<SessionPath>,
    ps: Array<PaneInfo>,
    ms: ReturnType<typeof machines>,
    folded: ReadonlySet<string | null> = new Set(),
  ) {
    const { spaceByTab, locations } = spaceLocations(sp, ps);
    const at = Object.fromEntries(sp.map((s, i) => [s.id, locations[i].key]));
    // Retain a location only while it is continuously displayed. A late check
    // must not paint or start a watch on a reopened checkout at the same path.
    const current = new Map<string, Location>();
    for (const location of locations) {
      if (location.cwd) {
        current.set(location.key, this.locations.get(location.key) ?? location);
      }
    }
    this.locations = current;
    const keys = new Set(current.keys());
    for (const k of new Set([...Object.keys(this.git), ...Object.keys(this.checked), ...this.pending])) {
      if (!keys.has(k)) {
        delete this.git[k];
        delete this.checked[k];
        this.unsure.delete(k);
        this.pending.delete(k);
      }
    }
    const repos = new Set(
      Object.values(this.git)
        .filter((g) => !!g)
        .map((g) => g.repo),
    );
    for (const [repo, pending] of this.watching) {
      if (!repos.has(JSON.stringify([null, repo]))) {
        this.watching.delete(repo);
        pending.cancel();
      }
    }
    const due = new Set([...keys].filter((k) => !(k in this.git)));
    for (const [id, k] of Object.entries(at)) {
      if (this.at[id] && this.at[id] !== k && keys.has(k)) {
        due.add(k);
      }
    }
    this.at = at;
    const busy: Record<string, boolean> = {};
    for (const p of ps) {
      const space = spaceByTab.get(p.tab);
      if (!p.terminal || !space) {
        continue;
      }
      busy[p.pane] = p.status === "working" || !(p.program?.shell || p.program?.agent);
      if (this.busy[p.pane] && !busy[p.pane]) {
        this.sameRepo(at[space], keys).forEach((k) => due.add(k));
      }
    }
    this.busy = busy;
    const returned = new Set<string | null>();
    for (const m of ms) {
      const ready = m.layout === "ready";
      if (ready && this.ready.get(m.name) === false) {
        returned.add(m.name);
      }
      this.ready.set(m.name, ready);
    }
    const active = window()?.active;
    for (const [key, { machine }] of current) {
      if (returned.has(machine)) {
        due.add(key);
      }
      if (
        active &&
        (this.git[key] || this.unsure.has(key)) &&
        !folded.has(machine) &&
        now - (this.checked[key] ?? 0) > FALLBACK
      ) {
        due.add(key);
      }
    }
    return due;
  }

  // `key` and the other places in its repo (a commit there moves their ahead/behind).
  sameRepo(key: string, keys: Iterable<string>) {
    const repo = this.git[key]?.repo;
    return [key, ...(repo ? [...keys].filter((k) => this.git[k]?.repo === repo) : [])];
  }

  // One look at a time, each place once however often it was asked for meanwhile.
  refreshGit(keys: Iterable<string>, cx: Context) {
    for (const k of keys) {
      this.pending.add(k);
    }
    if (this.refreshing) {
      return;
    }
    this.refreshing = true;
    cx.spawn(async (cx) => {
      try {
        while (this.pending.size) {
          const keys = [...this.pending];
          this.pending.clear();
          let next = 0;
          await Promise.all(
            Array.from({ length: Math.min(AT_ONCE, keys.length) }, async () => {
              while (next < keys.length) {
                await this.check(keys[next++], cx);
              }
            }),
          );
        }
      } finally {
        this.refreshing = false;
        cx.notify();
      }
    });
  }

  // One place's git: branch, ahead/behind, its repo.
  async check(key: string, cx: Context) {
    const location = this.locations.get(key);
    if (!location) {
      return;
    }
    const { machine: on, cwd } = location;
    this.checked[key] = Date.now();
    this.unsure.delete(key);
    try {
      // Ref-only reads avoid scanning the worktree or waking its index watch.
      // Two reads: a folder name may itself contain a newline.
      const [r, common] = await both(
        exec("git", ["rev-parse", "--path-format=absolute", "--show-toplevel"], { cwd, on }),
        exec("git", ["rev-parse", "--path-format=absolute", "--git-common-dir"], { cwd, on }),
      );
      if (this.locations.get(key) !== location) {
        return;
      }
      if (r.code !== 0 || common.code !== 0) {
        // Only git's own "no" is remembered as no repo; anything else is asked again.
        if (!/not a git repository/i.test(r.code !== 0 ? r.stderr : common.stderr)) {
          this.unsure.add(key);
          this.git[key] ??= null;
        } else {
          this.git[key] = null;
        }
        return;
      }
      // The repo's own .git folder names it; a worktree's top differs from it.
      const top = r.stdout.replace(/\n$/, ""),
        repo = common.stdout.replace(/\n$/, "");
      const [branch, counts] = await both(
        exec("git", ["symbolic-ref", "-q", "HEAD"], { cwd, on }),
        exec("git", ["rev-list", "--left-right", "--count", "HEAD...@{upstream}"], { cwd, on }),
      );
      if (this.locations.get(key) !== location) {
        return;
      }
      const name = repoName(repo);
      const [ahead, behind] = counts.code === 0 ? counts.stdout.trim().split(/\s+/).map(Number) : [0, 0];
      const info = {
        name,
        branch: branch.code === 0 ? branch.stdout.trim().replace(/^refs\/heads\//, "") : "(detached)",
        ahead,
        behind,
        repo: JSON.stringify([on, repo]),
        linked: repo !== `${top}/.git`,
      };
      this.git[key] = info;
      if (!on) {
        this.watch(repo, cx);
      }
    } catch {
      if (this.locations.get(key) !== location) {
        return;
      }
      // A transport failure leaves the last good branch visible.
      this.git[key] ??= null;
      this.unsure.add(key);
    }
  }

  watch(repo: string, cx: Context) {
    if (this.watching.has(repo)) {
      return;
    }
    const pending = watchFolder(repo);
    this.watching.set(repo, pending);
    cx.spawn(async (cx) => {
      let current = pending;
      try {
        for (;;) {
          await current;
          if (this.watching.get(repo) !== current) {
            return;
          }
          const mine = JSON.stringify([null, repo]);
          const keys = Object.keys(this.git).filter((k) => this.git[k]?.repo === mine);
          if (!keys.length) {
            break;
          }
          this.refreshGit(keys, cx);
          current = watchFolder(repo);
          this.watching.set(repo, current);
        }
      } catch {
        // Missing or cancelled watches still have the periodic refresh.
        return;
      } finally {
        if (this.watching.get(repo) === current) {
          this.watching.delete(repo);
        }
      }
    });
  }
}
