import { panes, run, spaces, terminals } from "herdr";
import type { SpaceInfo, PaneInfo } from "herdr";
import type { Context } from "gpui-kit";
import { place } from "./shared/projects/locations.js";
import type { Repo } from "./shared/projects/locations.js";
import { git, worktreeRecords } from "./checkouts.js";
import type { Machine } from "./checkouts.js";

interface Submodule {
  name: string;
  dir: string;
  pinned: string;
}

// The submodule repos git keeps for a checkout (nested ones too, checked out
// or not): { name, dir, pinned }. `config` is the args that read its
// .gitmodules; `pinned` is the commit its parent records ("" if none).
async function modules(
  gitDir: string,
  config: Array<string>,
  on: Machine,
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
async function submodules(top: string, on: Machine) {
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

// Capture the exact session that the prompt describes before the first Git read.
export function removalTarget(space: SpaceInfo, all: Array<PaneInfo>) {
  const tabs = new Set(space.tabs.map((t) => t.id));
  const addresses = all.flatMap((p) => (p.terminal && tabs.has(p.tab) ? [p.terminal] : []));
  return { id: space.id, machine: space.machine ?? null, folder: place(space, all), tabs: [...tabs], addresses };
}

async function risks(repo: Repo, on: Machine) {
  const status = await git(
    repo.top,
    ["--no-optional-locks", "-c", "core.fsmonitor=false", "status", "--porcelain"],
    on,
  );
  if (!status.ok) {
    throw new Error(status.err || "git status failed.");
  }
  const { mods, unpushed } = await submodules(repo.top, on);
  return { dirty: status.out !== "", hasModules: mods.length > 0, unpushed };
}

export class Removal {
  readonly repo: Repo;
  readonly on: Machine;
  private readonly target?: ReturnType<typeof removalTarget>;
  private closing?: Set<string>;
  dirty = false;
  unpushed: Array<string> = [];

  constructor(repo: Repo, on: Machine, target?: ReturnType<typeof removalTarget>) {
    this.repo = repo;
    this.on = on;
    this.target = target;
  }

  async inspect() {
    const current = await risks(this.repo, this.on);
    const changed = (current.dirty && !this.dirty) || current.unpushed.some((name) => !this.unpushed.includes(name));
    this.dirty = current.dirty;
    this.unpushed = current.unpushed;
    return { changed, force: current.dirty || current.hasModules };
  }

  async remove(cx: Context) {
    const { repo, on, target } = this;
    const { changed, force } = await this.inspect();
    if (changed) {
      return "It changed since this opened. Enter again removes it anyway.";
    }
    const checkout = (await worktreeRecords(repo.main, on)).find(([path]) => path === `worktree ${repo.top}`);
    const lock = checkout?.find((field) => field === "locked" || field.startsWith("locked "));
    if (lock) {
      return lock === "locked" ? "This worktree is locked." : `This worktree is locked: ${lock.slice(7)}`;
    }

    if (target) {
      const space = spaces().find((s) => s.id === target.id);
      if (space) {
        const live = removalTarget(space, panes());
        if (JSON.stringify(live) !== JSON.stringify(target)) {
          return "Session changed. Reopen Remove worktree to review it.";
        }
        if (!this.closing) {
          this.closing = new Set(target.addresses);
          run("space.close", { id: target.id, confirmed: true });
        }
      } else if (!this.closing) {
        return "Session changed. Reopen Remove worktree to review it.";
      }
    }
    // Closing queues the kills. Wait for this session's programs to stop writing.
    const closing = this.closing;
    if (closing?.size) {
      const deadline = Date.now() + 10_000;
      while (terminals().some((t) => t.state === "live" && closing.has(t.address))) {
        if (Date.now() >= deadline) {
          return "The session's terminals haven't stopped yet. Try again after they exit.";
        }
        await cx.sleep(50);
      }
    }
    const result = await git(repo.main, ["worktree", "remove", ...(force ? ["--force"] : []), repo.top], on, 600_000);
    return result.ok ? "" : result.err || "git worktree remove failed.";
  }
}
