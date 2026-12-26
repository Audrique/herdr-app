import type { SpaceInfo, PaneInfo, ExecResult } from "herdr";
import { exec } from "herdr";

export type SessionPath = Pick<SpaceInfo, "id" | "folder"> & { machine?: string | null; tabs?: Array<{ id: string }> };
export interface Location {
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
// A failed read must still wait for its partner. The per-machine limit is 16 processes.
export async function both(a: Promise<ExecResult>, b: Promise<ExecResult>) {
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

export interface Repo {
  top: string;
  main: string;
  common: string;
  name: string;
  linked: boolean;
}

export async function repoOf(cwd: string, on?: string | null): Promise<Repo | null> {
  // Paths can contain newlines. Request them separately and strip only Git's delimiter.
  const [root, shared] = await both(
    exec("git", ["rev-parse", "--path-format=absolute", "--show-toplevel"], { cwd, on }),
    exec("git", ["rev-parse", "--path-format=absolute", "--git-common-dir"], { cwd, on }),
  );
  for (const result of [root, shared]) {
    if (result.code !== 0) {
      if (/not a git repository/i.test(result.stderr)) {
        return null;
      }
      throw new Error(result.stderr.trim() || "git rev-parse failed.");
    }
  }
  const top = root.stdout.replace(/\n$/, "");
  const common = shared.stdout.replace(/\n$/, "");
  if (!top || !common) {
    throw new Error("Missing Git checkout path");
  }
  const main = common.endsWith("/.git") ? common.slice(0, -5) || "/" : common;
  return { top, main, common, name: repoName(common), linked: main !== top };
}
