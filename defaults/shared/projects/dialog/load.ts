import { shared, spaces } from "herdr";
import { directory, projectRoot, readProjects } from "../configuration.js";
import { STANDALONE } from "../selection.js";
import { suggestName } from "../session.js";
import { localBranches } from "../worktree.js";

export function targetSession(target?: string) {
  const session = spaces().find((s) => s.id === target && s.tabs.length);
  if (!session) {
    throw new Error("Selected session no longer exists");
  }
  return session;
}

// The active sidebar row may change while reading the file or checking branches.
export function selection(initial: string | undefined, session: boolean) {
  const active = spaces().find((s) => s.active)?.id;
  const cached = shared("nix-whistle.projects") ?? [];
  const selected =
    initial ??
    shared("nix-whistle.project") ??
    (active ? shared("nix-whistle.space-groups")?.find((g) => g.sessions.includes(active))?.path : undefined) ??
    null;
  const fallback =
    selected === null ? !session || !active : initial === undefined && !session && selected === STANDALONE;
  const project = fallback ? cached[0] : cached.find((p) => directory(p.folder) === selected);
  const path = fallback ? directory(project?.folder) : selected;
  return { project, path, fallback };
}

export async function loadForm({ path, fallback }: ReturnType<typeof selection>, session: boolean) {
  const { projects, raw } = await readProjects();
  if (!session && !projects.length) {
    throw new Error("No spaces to manage");
  }
  const index =
    path !== null ? projects.findIndex((p) => directory(p.folder) === path) : fallback && projects.length ? 0 : -1;
  if (path !== null && index < 0) {
    throw new Error("Selected space no longer exists");
  }
  const project = projects[index];
  const branches = session && project?.worktree ? await localBranches(projectRoot(project.folder)) : [];
  const suggestion = session && project ? suggestName(project, branches) : "";

  return { form: { projects, raw, index }, suggestion };
}
