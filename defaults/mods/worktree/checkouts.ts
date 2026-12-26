import { exec, readTextFile, appHome } from "herdr";
import type { SpaceInfo, PaneInfo } from "herdr";
import type { Repo } from "./shared/projects/locations.js";
import { spaceLocations } from "./shared/projects/locations.js";
import { isObject, parseJson } from "./shared/json.js";

export type Machine = string | null | undefined;
export interface Checkout {
  path: string;
  branch: string | null;
  main: boolean;
  at: number;
}
// The mod owns this preference; paths belong to the space's machine, not the app.
export async function root(userHome: string) {
  const raw = await readTextFile(`${appHome()}/settings.json`);
  const settings = raw === null ? {} : parseJson(raw);
  if (!isObject(settings) || (settings.worktrees !== undefined && !isObject(settings.worktrees))) {
    throw new Error("Invalid worktrees.directory settings.");
  }
  const directory = settings.worktrees?.directory ?? "~/.herdr/worktrees";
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
export const tilde = (path: string, userHome: string) => {
  const [p, h] = [path, userHome].map((s) => s.replaceAll("\\", "/"));
  return h && (p === h || p.startsWith(h + "/")) ? `~${p.slice(h.length)}` : path;
};
export const slug = (branch: string) => {
  const normalized = branch.normalize("NFC");
  const name = normalized.replaceAll(/[^\p{L}\p{M}\p{N}._-]+/gu, "-").replaceAll(/^-+|-+$/g, "");
  if (name) {
    return name;
  }
  // Hash the original name so symbol-only branches do not share a folder.
  let hash = 2_166_136_261;
  for (const char of normalized) {
    hash = Math.imul(hash ^ (char.codePointAt(0) ?? 0), 16_777_619);
  }
  return `branch-${(hash >>> 0).toString(16).padStart(8, "0")}`;
};

export async function remoteHome(on: string) {
  const result = await exec("sh", ["-c", 'printf %s "$HOME"'], { on }).catch(() => null);
  if (result?.code === 0 && result.stdout.trim()) {
    return result.stdout.trim().replaceAll("\\", "/");
  }
  const powershell = await exec("powershell.exe", ["-NoProfile", "-Command", "[Console]::Write($HOME)"], { on });
  if (powershell.code !== 0 || !powershell.stdout.trim()) {
    throw new Error("Could not find the remote home folder.");
  }
  return powershell.stdout.trim().replaceAll("\\", "/");
}

export async function git(cwd: string, args: Array<string>, on: Machine, timeout?: number) {
  const result = await exec("git", args, { cwd, on, ...(timeout !== undefined && { timeout }) });
  return {
    ok: result.code === 0,
    out: result.stdout.replace(/\n$/, ""),
    err: result.stderr.trim() || result.stdout.trim(),
  };
}

export async function worktreeRecords(main: string, on: Machine) {
  // -z keeps the path and lock reason literal, including tabs and newlines.
  const list = await git(main, ["worktree", "list", "--porcelain", "-z"], on);
  if (!list.ok) {
    throw new Error(list.err || "git worktree list failed.");
  }
  return list.out
    .split("\0\0")
    .filter(Boolean)
    .map((block) => block.split("\0"));
}

export async function checkouts(repo: Repo, on: Machine) {
  const [records, refs] = await Promise.all([
    worktreeRecords(repo.main, on),
    git(repo.main, ["for-each-ref", "--format=%(refname:short)%09%(committerdate:unix)", "refs/heads"], on),
  ]);
  const when = new Map<string, number>(
    refs.out
      .split("\n")
      .map((l) => l.split("\t"))
      .map(([b, at]) => [b, Number(at) || 0]),
  );
  const out: Array<Checkout> = [];
  for (const lines of records) {
    const path = lines.find((l) => l.startsWith("worktree "))?.slice(9);
    if (!path || lines.some((l) => l === "bare" || l.startsWith("prunable"))) {
      continue;
    }
    const branch =
      lines
        .find((l) => l.startsWith("branch "))
        ?.slice(7)
        .replace(/^refs\/heads\//, "") ?? null;
    out.push({ path, branch, main: path === repo.main, at: branch ? (when.get(branch) ?? 0) : 0 });
  }
  return out.sort((a, b) => Number(b.main) - Number(a.main) || b.at - a.at);
}

// Each session belongs to its deepest checkout, even while a filter hides that row.
export function openSpaces(all: Array<Checkout>, on: Machine, spaces: Array<SpaceInfo>, panes: Array<PaneInfo>) {
  const paths = all.map((c) => c.path).sort((a, b) => b.length - a.length);
  const { locations } = spaceLocations(spaces, panes);
  const opened = new Map<string, SpaceInfo>();
  for (const [index, location] of locations.entries()) {
    if (location.machine !== (on ?? null) || !location.cwd) {
      continue;
    }
    const at = location.cwd.replaceAll("\\", "/");
    const match = paths.find((path) => at === path || at.startsWith(path.endsWith("/") ? path : path + "/"));
    if (match && !opened.has(match)) {
      opened.set(match, spaces[index]);
    }
  }
  return opened;
}
