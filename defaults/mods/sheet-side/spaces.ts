// Workspace spaces adapted from Herdr's shipped spaces mod. Worktrees sit under their checkout,
// grouped by machine when more than one is known. After a space's name, the repo
// its first terminal is in now, only where unusual: branch, ahead/behind. Agent state lives in the agents list, not here. Click to
// switch, right-click for its menu, drag to reorder.

import type { Context, Element, Color } from "gpui-kit";
import type { Theme } from "../../frontend.js";
import type { SpaceInfo, PaneInfo, Status, ExecResult, FolderWatch } from "herdr";
import type { Machine } from "../../types/settings.js";
import type { Checkout, Session, Repair, Ordering } from "../../types/spaces.js";
import { div, svg } from "gpui-kit";
import { v_flex, h_flex } from "gpui-base";
import {
  spaces,
  machines,
  panes,
  run,
  openOverlay,
  exec,
  hc,
  shared,
  setShared,
  watchFolder,
  window,
  checking,
  layoutOptions,
  props,
} from "herdr";
import { fieldOutline, rowHover } from "./field-outline.js";
import { groupSessions, loadProjects, projectHeader, STANDALONE } from "./projects.js";

interface Row extends Session {
  tree: boolean;
}

const headerKey = (group: { path: string | null }) => group.path ?? STANDALONE;

// Where a space is now: its first terminal's live folder, else where it was made.
// `ps`: panes(), read once by the caller (each read copies every pane).
export function place(s: SpaceInfo, ps: PaneInfo[]) {
  const tabs = new Set((s.tabs ?? []).map((c) => c.id));
  return ps.find((p) => tabs.has(p.tab) && p.cwd)?.cwd || s.folder;
}

function spaceLocations(sp: SpaceInfo[], ps: PaneInfo[]) {
  const spaceByTab = new Map<string, string>();
  const cwdBySpace = new Map<string, string>();
  for (const s of sp) for (const tab of s.tabs ?? []) spaceByTab.set(tab.id, s.id);
  // Pane order decides the first live folder, even for a space with multiple tabs.
  for (const pane of ps) {
    const id = spaceByTab.get(pane.tab);
    if (id && pane.cwd && !cwdBySpace.has(id)) cwdBySpace.set(id, pane.cwd);
  }
  const locations = sp.map((s) => {
    const machine = s.machine ?? null;
    const cwd = cwdBySpace.get(s.id) ?? s.folder;
    return { machine, cwd, key: JSON.stringify([machine, cwd]) };
  });
  return { spaceByTab, locations };
}
const RAIL_CELL = 32;
const railCell = (el: Element) => h_flex().flex_none().justify_center().child(el);
const base = (path: string) => path.replace(/\/+$/, "").split("/").pop()!;
// A repo's name from its git folder: the folder holding .git, a bare repo's own
// name, or the folder holding a hidden bare repo (<project>/.bare).
const repoName = (common: string) => {
  if (common.endsWith("/.git")) return base(common.slice(0, -5));
  const own = base(common);
  return own === ".bare" ? base(common.slice(0, -own.length - 1)) : own.replace(/\.git$/, "");
};
// Changes made outside Herdr (an editor's save, a commit in another app): looked
// for this often, in repos the list shows, while the window is in front.
const FALLBACK = 60000;
// Places looked at together (two git runs each). All at once, a few hundred spaces
// run out of the app's open files (256 when started from the Dock on macOS) or
// past a machine core's 16 running execs, and those spaces wait for FALLBACK.
const AT_ONCE = 6;

// Both runs, finished: a place isn't done while one of its runs still holds a slot.
async function both(a: Promise<ExecResult>, b: Promise<ExecResult>) {
  const done = await Promise.allSettled([a, b]);
  const failed = done.find((d) => d.status === "rejected");
  if (failed) throw failed.reason;
  return done.map((d) => (d as PromiseFulfilledResult<ExecResult>).value);
}

export const PALETTE = [
  ["ansi6", "Cyan"],
  ["ansi3", "Yellow"],
  ["ansi4", "Blue"],
  ["ansi5", "Magenta"],
  ["ansi2", "Green"],
  ["ansi1", "Red"],
];
export const DEFAULT_COLOR = PALETTE[0][0];
// A colored square with the space's first letter, or its leading emoji. Theme colors can be
// too pale under a letter, so color names map to one strong color per hue, light and dark alike.
const STRONG: Record<string, Color> = {
  ansi6: "#1b8a7e",
  ansi3: "#c8653a",
  ansi4: "#3f74d9",
  ansi5: "#7461e0",
  ansi2: "#2f8f55",
  ansi1: "#c24f84",
};
const lettersOn = () => layoutOptions().space_marks === "letter";
// The color a space shows: the swatches in its menu use the same one.
export const markFill = (t: Theme, color: string | undefined) =>
  (lettersOn() && STRONG[color ?? DEFAULT_COLOR]) || colorFill(t, color);
const luminance = (hex: string) => {
  const [r, g, b] = [1, 3, 5]
    .map((i) => parseInt(hex.slice(i, i + 2), 16) / 255)
    .map((c) => (c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};
const letterMark = (name: string, fill: Color, size: number, text: number) =>
  h_flex()
    .size(size)
    .flex_none()
    .rounded(5)
    .bg(fill)
    .items_center()
    .justify_center()
    .text_size(text)
    .font_bold()
    // White on the strong colors; on a custom color, whichever of white or near-black reads better.
    .text_color(
      /^#[0-9a-f]{6}$/i.test(fill) && !Object.values(STRONG).includes(fill) && luminance(fill) > 0.18
        ? "#1b1b1b"
        : "#ffffff",
    )
    .child(EMOJI.exec(name)?.[0] ?? [...name][0]?.toUpperCase() ?? "?");

const colorFill = (t: Theme, color: string | undefined) =>
  typeof color === "string" && /^#[0-9a-f]{6}$/i.test(color)
    ? (color as Color)
    : (t[color ?? DEFAULT_COLOR] ?? t[DEFAULT_COLOR]);

// Keep the whole leading emoji in the avatar (same rule in spaces and picker).
// Newer pictographs such as 🖥 may be drawn as emoji without VS16. A trailing
// selector, modifier or joiner can signal that we matched only part of a glyph.
const EMOJI =
  /^(?:[#*0-9]\uFE0F?\u20E3|\p{Regional_Indicator}{2}|(?:\p{Emoji_Presentation}|(?=[\u{1F000}-\u{1FFFF}])\p{Extended_Pictographic}|\p{Extended_Pictographic}(?=\uFE0F)|\p{Emoji_Modifier_Base}(?=\p{Emoji_Modifier}))\uFE0F?[\p{Emoji_Modifier}\u{E0020}-\u{E007F}]*(?:\u200D\p{Extended_Pictographic}\uFE0F?\p{Emoji_Modifier}?)*)(?![\p{Grapheme_Extend}\p{Emoji_Modifier}\u200D])/u;

// A space speaks up only when something in it needs you.
function glyph(status: Status | null) {
  return status === "blocked" || status === "done" ? "●" : "·";
}

function tone(t: Theme, status: Status | null) {
  return (status && t[status]) ?? t.unknown;
}

export async function coreMachines() {
  const result = await hc(["machine", "ls", "--json"]);
  return result.code === 0 ? (JSON.parse(result.stdout).machines ?? []).filter((m: Machine) => !m.temporary) : null;
}

export class SpaceList {
  declare persist: boolean;
  declare git: Record<string, Checkout | null>;
  declare checked: Record<string, number>;
  declare unsure: Set<string>;
  declare pending: Set<string>;
  declare busy: Record<string, boolean>;
  declare ready: Record<string, boolean>;
  declare at: Record<string, string>;
  declare watching: Map<string, FolderWatch>;
  declare shown: Set<string>;
  declare born: Record<string, number>;
  declare pressed: string | null;
  declare over: string | null;
  declare activeAt: number;
  declare machines: Machine[];
  declare machinesLoaded: boolean;
  declare reconnecting: Record<string, Repair>;
  declare folded: Set<string | null>;
  declare managed: boolean;
  declare hover?: ReturnType<typeof rowHover>;
  declare refreshing: boolean;
  declare ordering?: Ordering | null;
  declare activeRow?: { id: string; key: string } | null;
  declare copiedLogin?: string | null;

  constructor(cx: Context, persist: boolean) {
    this.persist = persist;
    this.git = {}; // location key -> { name, branch, ahead, behind, repo, linked }, null: not a repo
    this.checked = {}; // location key -> when it was last looked at
    this.unsure = new Set(); // locations git couldn't answer for (a machine away)
    this.pending = new Set(); // locations to look at next
    this.busy = {}; // pane -> an agent working or a program in front of its shell
    this.ready = {}; // machine -> its layout was readable at the last look
    this.at = {}; // space -> its location key at the last look
    this.watching = new Map(); // local repos' pending folder watches
    // Spaces made while this runs wait (at most a moment) for their git, so a
    // worktree appears under its repo instead of jumping there.
    this.shown = new Set(spaces().map((s) => s.id));
    this.born = {};
    this.pressed = null;
    this.over = null;
    this.activeAt = -1; // the active space's place among the list's children (headers and rows), -1 when not drawn
    this.machines = [];
    this.machinesLoaded = false;
    try {
      this.reconnecting = JSON.parse(localStorage.getItem("machines.reconnecting") ?? "{}");
      if (!this.reconnecting || typeof this.reconnecting !== "object" || Array.isArray(this.reconnecting))
        this.reconnecting = {};
      for (const state of Object.values(this.reconnecting)) state.busy = false;
    } catch {
      this.reconnecting = {};
    }
    try {
      this.folded = new Set(JSON.parse(localStorage.getItem("machines.folded") ?? "[]"));
    } catch {
      this.folded = new Set();
    }
    if (checking()) return;
    this.managed = persist && props()?.selectionField === "spaces";
    if (this.managed) this.hover = rowHover("spaces", "nix-whistle.space-hover");
    loadProjects(cx);
    this.refreshMachines(cx);
    cx.timer.every(15000, (cx) => {
      if (window()?.visible) this.refreshMachines(cx);
    });
    // Refresh only when the refs could have changed (see `due`).
    cx.timer.every(250, (cx) => {
      if (window()?.visible) this.checkNew(cx);
    });
  }

  save(key: string, value: unknown) {
    if (this.persist) localStorage.setItem(key, JSON.stringify(value));
  }

  checkNew(cx: Context) {
    const now = Date.now();
    const sp = spaces(),
      ms = machines();
    for (const s of sp) if (!this.shown.has(s.id)) this.born[s.id] ??= now;
    const due = this.due(now, sp, panes(), ms);
    if (due.size) this.refreshGit(due, cx);
    if (sp.some((s) => !this.shown.has(s.id)) || this.orderingDue(now, ms)) cx.notify();
  }

  // Places whose git could have changed: new ones (a new space, a cd), where a
  // command or an agent's turn just ended (a checkout, a commit, edits), those on
  // a machine that is back, and repos in view whose fallback is due.
  due(now: number, sp: SpaceInfo[], ps: PaneInfo[], ms: ReturnType<typeof machines>) {
    // Moved there: what it knew of that place may be old.
    const { spaceByTab, locations } = spaceLocations(sp, ps);
    const at = Object.fromEntries(sp.map((s, i) => [s.id, locations[i].key]));
    const placeByKey = new Map<string, string | null>();
    for (const loc of locations) if (loc.cwd) placeByKey.set(loc.key, loc.machine);
    const keys = new Set(placeByKey.keys());
    for (const k of Object.keys(this.git))
      if (!keys.has(k)) {
        delete this.git[k];
        delete this.checked[k];
        this.unsure.delete(k);
      }
    const repos = new Set(
      Object.values(this.git)
        .filter((g) => !!g)
        .map((g) => g.repo),
    );
    for (const [repo, pending] of this.watching)
      if (!repos.has(JSON.stringify([null, repo]))) {
        this.watching.delete(repo);
        pending.cancel();
      }
    const due = new Set([...keys].filter((k) => !(k in this.git)));
    for (const [id, k] of Object.entries(at)) if (this.at[id] && this.at[id] !== k && keys.has(k)) due.add(k);
    this.at = at;
    const busy: Record<string, boolean> = {};
    for (const p of ps) {
      const space = spaceByTab.get(p.tab);
      if (!p.terminal || !space) continue;
      busy[p.pane] = p.status === "working" || !(p.program?.shell || p.program?.agent);
      if (this.busy[p.pane] && !busy[p.pane]) this.sameRepo(at[space], keys).forEach((k) => due.add(k));
    }
    this.busy = busy;
    const returned = new Set<string | null>();
    for (const m of ms) {
      const ready = m.layout === "ready";
      if (ready && this.ready[m.name!] === false) returned.add(m.name);
      this.ready[m.name!] = ready;
    }
    const active = window()?.active;
    for (const [key, machine] of placeByKey) {
      if (returned.has(machine)) due.add(key);
      if (
        active &&
        (this.git[key] || this.unsure.has(key)) &&
        !this.folded.has(machine) &&
        now - (this.checked[key] ?? 0) > FALLBACK
      )
        due.add(key);
    }
    return due;
  }

  // `key` and the other places in its repo (a commit there moves their ahead/behind).
  sameRepo(key: string, keys: Iterable<string>) {
    const repo = this.git[key]?.repo;
    return [key, ...(repo ? [...keys].filter((k) => this.git[k]?.repo === repo) : [])];
  }

  refreshMachines(cx: Context) {
    cx.spawn(async (cx) => {
      try {
        const known = await coreMachines();
        if (known) {
          this.machines = known;
          this.machinesLoaded = true;
          // Another version may have re-paired the machine while this store was inactive.
          let repaired = false;
          for (const machine of known) {
            if (machine.state !== "connected" || !Object.hasOwn(this.reconnecting, machine.name)) continue;
            if (this.reconnecting[machine.name].busy) continue;
            delete this.reconnecting[machine.name];
            repaired = true;
          }
          if (repaired) this.save("machines.reconnecting", this.reconnecting);
        }
      } catch {}
      cx.notify();
    });
  }

  rebuilt(machine: Machine | undefined) {
    return machine?.state === "unreachable" && /^a different core answers there \("[^"]+"\)$/.test(machine.why ?? "");
  }

  reconnect(machine: Machine, cx: Context) {
    const name = machine.name;
    if (this.reconnecting[name]?.busy) return;
    const state = (this.reconnecting[name] ??= { machine, removed: false });
    state.busy = true;
    state.error = null;
    this.save("machines.reconnecting", this.reconnecting);
    cx.notify();
    cx.spawn(async (cx) => {
      try {
        const ask = async (args: string[]) => {
          const r = await hc([...args, "--json"]);
          if (r.code !== 0) {
            let error: string | undefined;
            try {
              error = JSON.parse(r.stdout || r.stderr).error?.message;
            } catch {}
            throw new Error(error || r.stderr || r.stdout || "Couldn't connect.");
          }
        };
        if (!state.removed) {
          await ask(["machine", "rm", name]);
          state.removed = true;
          this.save("machines.reconnecting", this.reconnecting);
        }
        const args = ["machine", "add"];
        if (machine.via) args.push("--via", machine.target);
        else args.push(machine.target);
        args.push("--name", name);
        if (machine.session) args.push("--session", machine.session);
        if (machine.temporary) args.push("--temp");
        await ask(args);
        this.folded.delete(name);
        this.save("machines.folded", [...this.folded]);
        delete this.reconnecting[name];
      } catch (e) {
        state.error = String((e as Error).message ?? e);
        state.busy = false;
      }
      this.save("machines.reconnecting", this.reconnecting);
      this.refreshMachines(cx);
      cx.notify();
    });
  }

  // One look at a time, each place once however often it was asked for meanwhile.
  refreshGit(keys: Iterable<string>, cx: Context) {
    for (const k of keys) this.pending.add(k);
    if (this.refreshing) return;
    this.refreshing = true;
    cx.spawn(async (cx) => {
      while (this.pending.size) {
        const keys = [...this.pending];
        this.pending.clear();
        let next = 0;
        await Promise.all(
          Array.from({ length: Math.min(AT_ONCE, keys.length) }, async () => {
            while (next < keys.length) await this.check(keys[next++], cx);
          }),
        );
      }
      this.refreshing = false;
      cx.notify();
    });
  }

  // One place's git: branch, ahead/behind, its repo.
  async check(key: string, cx: Context) {
    const [on, cwd] = JSON.parse(key);
    this.checked[key] = Date.now();
    this.unsure.delete(key);
    try {
      // Ref-only reads avoid scanning the worktree or waking its index watch.
      // Two reads: a folder name may itself contain a newline.
      const [r, common] = await both(
        exec("git", ["rev-parse", "--path-format=absolute", "--show-toplevel"], { cwd, on }),
        exec("git", ["rev-parse", "--path-format=absolute", "--git-common-dir"], { cwd, on }),
      );
      if (r.code !== 0 || common.code !== 0) {
        // Only git's own "no" is remembered as no repo; anything else is asked again.
        if (!/not a git repository/i.test(r.code !== 0 ? r.stderr : common.stderr)) {
          this.unsure.add(key);
          this.git[key] ??= null;
        } else this.git[key] = null;
        return;
      }
      // The repo's own .git folder names it; a worktree's top differs from it.
      const top = r.stdout.replace(/\n$/, ""),
        repo = common.stdout.replace(/\n$/, "");
      const [branch, counts] = await both(
        exec("git", ["symbolic-ref", "-q", "HEAD"], { cwd, on }),
        exec("git", ["rev-list", "--left-right", "--count", "HEAD...@{upstream}"], { cwd, on }),
      );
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
      if (!on) this.watch(repo, cx);
    } catch {
      // Couldn't ask (the machine is away): keep what it showed, look again later.
      this.git[key] ??= null;
      this.unsure.add(key);
    }
  }

  watch(repo: string, cx: Context) {
    if (this.watching.has(repo)) return;
    const pending = watchFolder(repo);
    this.watching.set(repo, pending);
    cx.spawn(async (cx) => {
      let current = pending;
      try {
        for (;;) {
          await current;
          if (this.watching.get(repo) !== current) return;
          const mine = JSON.stringify([null, repo]);
          const keys = Object.keys(this.git).filter((k) => this.git[k]?.repo === mine);
          if (!keys.length) break;
          this.refreshGit(keys, cx);
          current = watchFolder(repo);
          this.watching.set(repo, current);
        }
      } catch {}
      if (this.watching.get(repo) === current) this.watching.delete(repo);
    });
  }

  menu(w: SpaceInfo) {
    openOverlay({ mod: "sheet-side", kind: "popup", width: 216, height: 260, props: { menu: "space", space: w.id } });
  }

  orderingDue(now: number, ms: ReturnType<typeof machines>) {
    return (
      this.ordering &&
      now - this.ordering.at >= 1000 &&
      this.ordering.machines.every((name) => ms.some((m) => m.name === name && m.layout === "ready"))
    );
  }

  // Spaces in order, each worktree space moved under its main checkout's.
  ordered(sp: SpaceInfo[], ms: ReturnType<typeof machines>) {
    const { locations } = spaceLocations(sp, panes());
    const now = Date.now();
    const list = sp.map((w, i) => {
      const key = locations[i].key;
      if (!this.shown.has(w.id) && (key in this.git || now - (this.born[w.id] ??= now) > 1500)) this.shown.add(w.id);
      return { w, i, g: this.git[key] ?? null };
    });
    const mains = new Set(
      list.filter((r): r is Session & { g: Checkout } => !!r.g && !r.g.linked).map((r) => r.g.repo),
    );
    const nested = (r: Session): r is Session & { g: Checkout & { linked: true } } =>
      !!r.g?.linked && mains.has(r.g.repo);
    const worktrees = new Map<string, Row[]>();
    for (const r of list) {
      if (!nested(r)) continue;
      if (!worktrees.has(r.g.repo)) worktrees.set(r.g.repo, []);
      worktrees.get(r.g.repo)!.push({ ...r, tree: true });
    }
    const out: Row[] = [];
    const placed = new Set<string>(); // repos whose worktrees are listed (under the first of its spaces)
    for (const r of list) {
      if (nested(r)) continue;
      out.push({ ...r, tree: false });
      if (!r.g || r.g.linked || placed.has(r.g.repo)) continue;
      placed.add(r.g.repo);
      for (const k of worktrees.get(r.g.repo) ?? []) out.push(k);
    }
    // Simulate the batch so later indexes include earlier moves. An attempted
    // write can lose a sync conflict: allow the echo to settle before retrying.
    const order = sp.map((w) => w.id);
    const target = out.map((r) => r.w.id);
    const key = JSON.stringify([order, target, ms]);
    if (order.every((id, i) => id === target[i])) {
      this.ordering = null;
    } else if (this.ordering?.key !== key || this.orderingDue(now, ms)) {
      const moved = new Set<string | null>();
      this.ordering = { key, at: Date.now(), machines: [] };
      for (let i = 0; i < out.length; i++) {
        const from = order.indexOf(out[i].w.id);
        if (from === i) continue;
        run("space.move", { id: out[i].w.id, index: i + 1 });
        moved.add(out[i].w.machine ?? null);
        order.splice(i, 0, order.splice(from, 1)[0]);
      }
      this.ordering.machines = [...moved];
    }
    return out.filter((r) => this.shown.has(r.w.id));
  }

  // The rows, under a header per machine once one isn't this computer.
  grouped(
    t: Theme,
    collapsed: boolean,
    sp: SpaceInfo[],
    ms: ReturnType<typeof machines>,
    colors: Record<string, string>,
    visibleSpaces: string[],
  ) {
    const groups = groupSessions(shared("nix-whistle.projects") ?? [], this.ordered(sp, ms));
    const active = sp.find((s) => s.active);
    const selectedProject = shared("nix-whistle.project");
    const group = groups.find((g) => g.sessions.some((r) => r.w.active));
    let project = selectedProject;
    // A new row can be delayed by checkout discovery. Follow it only when
    // visible, and don't steal a header the user has since selected elsewhere.
    if (active && group) {
      const key = headerKey(group);
      if (this.activeRow?.id !== active.id && project === key) project = null;
      if (!project && group.folded) project = key;
      this.activeRow = { id: active.id, key };
    } else if (!active && !project) {
      // Don't preselect Standalone while the initial saved Space list is loading.
      const previous = groups.find((g) => headerKey(g) === this.activeRow?.key);
      project = previous ? headerKey(previous) : groups[0].path;
      this.activeRow = null;
    }
    if (this.managed && project !== (selectedProject ?? null)) setShared("nix-whistle.project", project);
    const outline = fieldOutline(props()?.selectionField, project ?? active?.id);
    const fromIndex = this.pressed === null ? -1 : sp.findIndex((s) => s.id === this.pressed);
    const draw = (r: Row, branch?: string | null) => {
      visibleSpaces.push(r.w.id);
      if (collapsed) return this.compact(r, t, markFill(t, colors[r.w.id]), outline);
      return outline(this.row(r, t, fromIndex, sp, branch), r.w.id, 7);
    };
    // Where the active space's row lands among the children this returns: the list scrolls by its direct
    // children, and machine headers, login notes and loading rows count too.
    this.activeAt = -1;
    const items = [];
    for (const group of groups) {
      const key = headerKey(group);
      const selected = key === project;
      if (selected) this.activeAt = items.length;
      const header = projectHeader(group, t, collapsed, selected);
      items.push(outline(this.hover ? this.hover.track(header, key) : header, key, 6));
      if (!group.path || group.folded) continue;
      for (const row of group.sessions) {
        if (!project && row.w.active) this.activeAt = items.length;
        items.push(draw(row, row === group.sessions.at(-1) ? "last" : "child"));
      }
    }
    if (this.managed) {
      // Session creation and naming still need the complete membership of folded Spaces.
      const model = groups.map(({ path, name, folded, sessions }) => ({
        path,
        name,
        folded,
        sessions: sessions.map((r) => r.w.id),
      }));
      setShared("nix-whistle.space-groups", model);
    }
    // Only the standalone section has machine headers, loading rows and repair controls.
    const standalone = groups.at(-1)!;
    if (standalone.folded) return items;
    const rows = standalone.sessions;
    let before = items.length;
    const remote = [
      ...new Set([
        ...rows.map((r) => r.w.machine).filter(Boolean),
        ...this.machines.map((m) => m.name),
        ...Object.keys(this.reconnecting),
      ]),
    ].sort();
    const loading = (m: string | null) => {
      const layout = ms.find((k) => k.name === m)?.layout;
      return (
        layout === "loading" ||
        (!layout && this.machines.some((k) => k.name === m && k.state === "connected")) ||
        sp.some((s) => (s.machine ?? null) === m && !this.shown.has(s.id))
      );
    };
    const loadingRow = (m: string | null) =>
      h_flex()
        .id(`machine-loading-${m ?? "local"}`)
        .h(28)
        .flex_none()
        .px(collapsed ? 0 : 8)
        .items_center()
        .when(collapsed, (el) => el.justify_center())
        .text_size(12)
        .text_color(t.dim)
        .child(collapsed ? "…" : "Loading…");
    if (!remote.length) {
      if (loading(null) && !rows.length) return [...items, loadingRow(null)];
      const index = rows.findIndex((r) => r.w.active);
      if (!project && index >= 0) this.activeAt = before + index;
      return [...items, ...rows.map((row) => draw(row))];
    }
    const machineNames = [null, ...remote];
    return items.concat(
      machineNames.flatMap((m) => {
        const mine = rows.filter((r) => (r.w.machine ?? null) === m);
        const repair = this.reconnecting[m!];
        const machine = this.machines.find((k) => k.name === m) ?? repair?.machine;
        const connected = !m || machine?.state === "connected";
        const rebuilt = this.rebuilt(machine) || !!repair;
        const login = machine?.state === "needs_login" ? `hc machine login ${m}` : null;
        const folded = this.folded.has(m);
        const icon = svg(`mods/workspace-chrome/${m ? "server" : "monitor"}.svg`)
          .size(13)
          .flex_none();
        const badge = div()
          .absolute()
          .right(-3)
          .bottom(-2)
          .size(6)
          .rounded(3)
          .border_1()
          .border_color(t.chrome)
          .bg(connected ? t.ansi2 : t.dim);
        const head = h_flex()
          .id(`machine-${m ?? "local"}`)
          .h(26)
          .flex_none()
          .px(collapsed ? 0 : 8)
          .gap(7)
          .items_center()
          .text_size(11)
          .text_color(t.dim)
          .when(collapsed, (el) =>
            el
              .mt(4)
              .w(RAIL_CELL)
              .justify_center()
              .rounded(6)
              .tooltip(
                login
                  ? `${m} needs a login: run ${login}. Click for Copy.`
                  : m
                    ? `${m} · ${connected ? "connected" : (machine?.state ?? "asleep").replace(/_/g, " ")}`
                    : "This computer",
              ),
          )
          .cursor_pointer()
          .hover((s) => s.bg(t.hover))
          .on_click((_e, cx) => {
            if (collapsed && login) {
              run("app.settings", { section: "machines" });
              return;
            }
            folded ? this.folded.delete(m) : this.folded.add(m);
            this.save("machines.folded", [...this.folded]);
            cx.notify();
          })
          .when(machine?.keeps_running_after_logout === false, (el) =>
            el.child(
              div()
                .id(`machine-logout-${m}`)
                .flex_none()
                .text_color(t.blocked)
                .tooltip("Agents stop when you disconnect. Click for the fix.")
                .on_click((_e, cx) => {
                  cx.stop_propagation();
                  openOverlay({ mod: "machine-add", kind: "dialog", width: 620, modal: true, props: { tab: "ssh" } });
                })
                .child("⚠"),
            ),
          )
          .when(!collapsed, (el) => el.child(icon))
          .when(collapsed, (el) =>
            el.child(
              div()
                .relative()
                .flex_none()
                .child(icon)
                .when(Boolean(m), (el) => el.child(badge)),
            ),
          )
          .when(!collapsed, (el) =>
            el
              .child(
                div()
                  .flex_1()
                  .truncate()
                  .child(m ?? "This computer"),
              )
              .when(Boolean(machine?.shadows_network), (el) =>
                el.child(div().px(4).rounded(3).bg(t.raised).child("SSH")),
              )
              .when(!connected && !rebuilt && !login, (el) =>
                el.child(
                  div()
                    .flex_none()
                    .child((machine?.state ?? "asleep").replace(/_/g, " ")),
                ),
              )
              .when(rebuilt, (el) =>
                el.child(
                  h_flex()
                    .flex_none()
                    .gap(3)
                    .items_center()
                    .child(
                      div()
                        .max_w(140)
                        .truncate()
                        .child(repair?.error || "rebuilt ·"),
                    )
                    .child(
                      div()
                        .id(`machine-connect-${m}`)
                        .text_color(repair?.error ? t.blocked : t.muted)
                        .hover((s) => s.text_color(t.foreground))
                        .tooltip(
                          repair?.error || "This machine was rebuilt or replaced. Click to connect to the new one.",
                        )
                        .on_click((_e, cx) => {
                          cx.stop_propagation();
                          this.reconnect(machine, cx);
                        })
                        .child(repair?.busy ? "Connecting…" : "Connect"),
                    ),
                ),
              )
              .when(connected, (el) =>
                el.child(
                  div()
                    .id(`machine-add-${m ?? "local"}`)
                    .flex_none()
                    .px(4)
                    .rounded(4)
                    .hover((s) => s.bg(t.hover).text_color(t.foreground))
                    .on_click((_e, cx) => {
                      cx.stop_propagation();
                      run("space.new", { machine: m ?? "" });
                    })
                    .child("+"),
                ),
              )
              .child(
                div()
                  .size(6)
                  .rounded(3)
                  .flex_none()
                  .bg(connected ? t.ansi2 : t.dim),
              )
              .child(
                svg(`mods/workspace-chrome/chevron-${folded ? "right" : "down"}.svg`)
                  .size(11)
                  .flex_none(),
              ),
          );
        const empty = h_flex()
          .id(`machine-new-${m ?? "local"}`)
          .h(28)
          .flex_none()
          .px(collapsed ? 0 : 8)
          .gap(7)
          .items_center()
          .rounded(7)
          .text_size(12)
          .text_color(t.dim)
          .hover((s) => s.bg(t.hover).text_color(t.foreground))
          .on_click(() => run("space.new", { machine: m ?? "" }))
          .when(collapsed, (el) =>
            el
              .w(RAIL_CELL)
              .rounded(6)
              .justify_center()
              .tooltip(`New session on ${m ?? "this computer"}`)
              .child(
                h_flex()
                  .size(18)
                  .rounded(5)
                  .border_1()
                  .border_color(t.dim)
                  .items_center()
                  .justify_center()
                  .child(svg("mods/workspace-chrome/plus.svg").size(10)),
              ),
          )
          .when(!collapsed, (el) =>
            el.child(svg("mods/workspace-chrome/plus.svg").size(12)).child("New session there"),
          );
        const headRepresentsActive =
          active &&
          (active.machine ?? null) === m &&
          (folded || !mine.some((r) => r.w.active) || (!collapsed && rebuilt));
        const heading = outline(head, headRepresentsActive ? active.id : null, 6);
        if (!collapsed && rebuilt) {
          before += 1;
          return [heading];
        }
        const cell = collapsed ? railCell : (el: Element) => el;
        const guidance =
          !collapsed && login
            ? [
                v_flex()
                  .px(8)
                  .pb(6)
                  .gap(3)
                  .flex_none()
                  .child(div().text_size(11).text_color(t.blocked).child("needs a login: run"))
                  .child(
                    h_flex()
                      .gap(5)
                      .items_center()
                      .child(
                        div()
                          .flex_1()
                          .min_w(0)
                          .truncate()
                          .tooltip(login)
                          .text_size(11)
                          .text_color(t.muted)
                          .child(login),
                      )
                      .child(
                        div()
                          .id(`machine-login-copy-${m}`)
                          .flex_none()
                          .px(5)
                          .py(2)
                          .rounded(4)
                          .text_size(11)
                          .text_color(t.foreground)
                          .bg(t.raised)
                          .cursor_pointer()
                          .hover((s) => s.bg(t.hover))
                          .on_click((_e, cx) => {
                            cx.stop_propagation();
                            cx.write_to_clipboard(login);
                            this.copiedLogin = login;
                            cx.notify();
                          })
                          .child(this.copiedLogin === login ? "Copied" : "Copy"),
                      ),
                  ),
              ]
            : [];
        const items = [
          cell(heading),
          ...guidance,
          ...(folded ? [] : mine.length ? mine.map((row) => draw(row)) : [loading(m) ? loadingRow(m) : cell(empty)]),
        ];
        const first = folded ? -1 : mine.findIndex((r) => r.w.active);
        if (!project && first >= 0) this.activeAt = before + 1 + guidance.length + first;
        before += items.length;
        return items;
      }),
    );
  }

  row({ w, i, g }: Row, t: Theme, fromIndex: number, sp: SpaceInfo[], branch?: string | null) {
    const on = w.active;
    // The guide starts under the Space chevron and ends at its last session.
    const guideBottom = branch === "last" ? 15 : 0;
    return v_flex()
      .when(!!this.hover, (row) => this.hover!.track(row, w.id, true))
      .relative()
      .id(`space-${w.id}`)
      .px(8)
      .h(30)
      .flex_none()
      .justify_center()
      .rounded(7)
      .when(on, (el) => el.bg(t.selected))
      .when(!on, (el) => el.hover((s) => s.bg(t.hover)))
      .when(this.pressed === w.id && this.over !== w.id, (el) => el.opacity(0.5))
      .when(this.pressed !== null && this.over === w.id && this.pressed !== w.id, (el) =>
        el.child(
          div()
            .absolute()
            .left(0)
            .right(0)
            .h(2)
            .bg(t.accent)
            .when(fromIndex < i, (line) => line.bottom(0))
            .when(fromIndex > i, (line) => line.top(0)),
        ),
      )
      .on_mouse_down("left", () => {
        this.pressed = w.id;
        this.over = w.id;
      })
      .on_mouse_move((e, cx) => {
        if (this.pressed === null) return this.hover?.move(w.id, e);
        const source = sp.find((s) => s.id === this.pressed);
        const over = source && (source.machine ?? null) === (w.machine ?? null) ? w.id : null;
        if (this.over !== over) {
          this.over = over;
          cx.notify();
        }
      })
      .on_mouse_up("left", (_e, cx) => {
        const from = this.pressed;
        const over = this.over;
        this.pressed = null;
        this.over = null;
        if (from !== null && over === w.id && from !== w.id) {
          const index = spaces().findIndex((s) => s.id === w.id);
          if (index !== -1) run("space.move", { id: from, index: index + 1 });
        } else if (from === w.id) this.selectSession(w.id);
        cx.notify();
      })
      .on_mouse_down("right", () => this.menu(w))
      .when(!!branch, (el) =>
        el
          .child(div().absolute().left(13).top(0).bottom(guideBottom).w(1).bg(t.border))
          .child(div().absolute().left(13).top(15).w(13).h(1).bg(t.border)),
      )
      .child(
        h_flex()
          .pl(branch ? 29 : 0)
          .gap(5)
          .items_center()
          .text_size(12.5)
          .when(!branch, (el) =>
            el.child(svg("mods/workspace-chrome/terminal.svg").size(13).flex_none().text_color(t.dim)),
          )
          .child(
            div()
              .flex_1()
              .min_w(0)
              .truncate()
              .text_color(on ? t.foreground : t.muted)
              .child(w.name),
          )
          .when((g?.ahead ?? 0) > 0, (el) =>
            el.child(div().flex_none().text_size(11.5).text_color(t.dim).child(`↑${g!.ahead}`)),
          )
          .when((g?.behind ?? 0) > 0, (el) =>
            el.child(div().flex_none().text_size(11.5).text_color(t.dim).child(`↓${g!.behind}`)),
          ),
      );
  }

  compact({ w }: Row, t: Theme, fill: Color, outline: ReturnType<typeof fieldOutline>) {
    const emoji = EMOJI.exec(w.name)?.[0];
    const cell = h_flex()
      .when(!!this.hover, (row) => this.hover!.track(row, w.id))
      .id(`space-${w.id}`)
      .relative()
      .w(RAIL_CELL)
      .h(26)
      .rounded(6)
      .justify_center()
      .items_center()
      .when(w.active, (el) => el.bg(t.selected))
      .when(!w.active, (el) => el.hover((s) => s.bg(t.hover)))
      .on_click(() => this.selectSession(w.id))
      .on_mouse_down("right", () => this.menu(w))
      .tooltip(w.name)
      .child(
        lettersOn()
          ? letterMark(w.name, fill, 18, 10.5)
          : emoji
            ? div().text_size(14).child(emoji)
            : div()
                .size(12)
                .rounded(4)
                .bg(fill)
                .opacity(w.active ? 1 : 0.75),
      )
      .child(div().absolute().right(2).text_size(10).text_color(tone(t, w.status)).child(glyph(w.status)));
    return railCell(outline(cell, w.id, 6));
  }

  selectSession(id: string) {
    setShared("nix-whistle.project", null);
    run("space.select", { id });
  }

  rows(t: Theme, collapsed: boolean, sp: SpaceInfo[]) {
    const ms = machines();
    const colors = { ...(shared("space.colors") ?? {}) };
    let changed = false;
    // Absent spaces can be on a machine whose layout has not loaded yet.
    if (
      sp.length &&
      this.machinesLoaded &&
      ms.length &&
      ms.every((m) => m.layout === "ready") &&
      this.machines.every((m) => m.state === "connected" && ms.some((slot) => slot.name === m.name))
    ) {
      const ids = new Set(sp.map((p) => p.id));
      for (const id of Object.keys(colors)) {
        if (ids.has(id)) continue;
        delete colors[id];
        changed = true;
      }
    }
    const counts = new Map(PALETTE.map(([token]) => [token, 0]));
    for (const color of Object.values(colors)) if (counts.has(color)) counts.set(color, counts.get(color)! + 1);
    for (const p of sp) {
      if (colors[p.id] || p.name === "~") continue;
      let color = DEFAULT_COLOR;
      for (const [token, count] of counts) if (count < counts.get(color)!) color = token;
      colors[p.id] = color;
      counts.set(color, counts.get(color)! + 1);
      changed = true;
    }
    if (changed) setShared("space.colors", colors);
    const visibleSpaces: string[] = [];
    const rows = this.grouped(t, collapsed, sp, ms, colors, visibleSpaces);
    if (this.managed) {
      this.hover!.retain(
        (id) => visibleSpaces.includes(id) || !!shared("nix-whistle.space-groups")?.some((g) => headerKey(g) === id),
      );
      setShared("nix-whistle.spaces", visibleSpaces);
    }
    return rows;
  }
}
