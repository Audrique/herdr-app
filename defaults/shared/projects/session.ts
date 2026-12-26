import { exec, run, setShared, shared, spaces } from "herdr";
import { directory, projectRoot, readProjects, startupTabs } from "./configuration.js";
import type { Project } from "./configuration.js";
import { createWorktree } from "./worktree.js";
import type { Review } from "./worktree.js";

export function suggestName(project?: Project, branches: Array<string> = []) {
  const root = directory(project?.folder);
  const ids = shared("nix-whistle.space-groups")?.find((g) => g.path === root)?.sessions ?? [];
  const taken = new Set(
    spaces()
      .filter((s) => ids.includes(s.id))
      .map((s) => s.name),
  );
  let prefix = (project?.sessionPrefix ?? project?.name ?? "Session").trim();
  if (project?.worktree) {
    prefix =
      Array.from(prefix, (char) => {
        const code = char.charCodeAt(0);
        return code < 32 || code === 127 ? " " : char;
      })
        .join("")
        .replaceAll(/[\s~^:?*[\\./]+/g, "-")
        .replaceAll(/^-+|-+$/g, "") || "session";
    for (const branch of branches) {
      taken.add(branch.split("/")[0]);
    }
  }
  let n = 1;
  while (taken.has(`${prefix}-${n}`)) {
    n++;
  }
  return `${prefix}-${n}`;
}

export function expandForSession(target: string) {
  const folds = shared("nix-whistle.folded-projects");
  if (folds?.includes(target)) {
    setShared(
      "nix-whistle.folded-projects",
      folds.filter((key) => key !== target),
    );
  }
}

export async function launchSession(
  project: Project | undefined,
  name: string,
  review: Review | null | undefined,
  raw: string | null,
  onSetup: () => void,
) {
  if (!project) {
    setShared("nix-whistle.project", null);
    run("space.new", { name });
    return;
  }
  const root = projectRoot(project.folder);
  const tabs = startupTabs(project);
  const script = project.beforeSession;
  const checkPlan = async () => {
    if ((await readProjects()).raw !== raw) {
      throw new Error("spaces.json changed; reopen New session");
    }
  };
  await checkPlan();
  const folder = project.worktree ? await createWorktree(root, name, project.base, review) : root;
  if (typeof folder !== "string") {
    return folder;
  }
  // Checkout and setup can each take minutes. Verify the plan again before
  // every subsequent command, including the final pane launch.
  try {
    if (project.worktree) {
      await checkPlan();
    }
    if (script) {
      onSetup();
      const { code, stderr, stdout } = await exec("/bin/sh", ["-ec", "--", script], { cwd: folder, timeout: 600_000 });
      if (code !== 0) {
        const detail = (stderr.trim() || stdout.trim()).slice(-500);
        throw new Error(`exit ${code}${detail ? `: ${detail}` : ""}`);
      }
      await checkPlan();
    }
  } catch (error) {
    const kept = project.worktree ? " Worktree kept; inspect it before retrying." : "";
    throw new Error(`Setup failed in ${folder}: ${String(error)}.${kept}`, { cause: error });
  }
  expandForSession(root);
  // run() only queues the launch. Keep the requested header for Edit and retry
  // until the sidebar sees the new session, including launches from hover.
  setShared("nix-whistle.project", root);
  run("space.new", { name, folder, project: root, machine: "", ...(tabs && { tabs }) });
}
