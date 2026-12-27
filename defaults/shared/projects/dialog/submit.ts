import { run, setShared, shared } from "herdr";
import { checkPlan, directory, projectRoot, readProjects, saveProjects, validate } from "../configuration.js";
import { expandForSession, launchSession } from "../session.js";
import { STANDALONE } from "../selection.js";
import { prepareWorktree } from "../worktree.js";
import type { Review } from "../worktree.js";
import type { Submission } from "./form.js";
import { targetSession } from "./load.js";

export async function submit(draft: Submission, review: Review | undefined, onSetup: () => void) {
  if (draft.action === "Edit session") {
    const { name, original } = draft;
    const session = targetSession(original.id);
    if (session.name !== original.name || session.named !== original.named) {
      throw new Error("Session name changed; reopen to edit");
    }
    if (name !== session.name) {
      run("space.rename", { id: session.id, name });
    }

    return;
  }
  if (draft.action === "New session") {
    const { name, project, raw } = draft;
    if (!name) {
      throw new Error(project?.worktree ? "Enter a new branch name" : "Enter a session name");
    }
    if (!draft.standalone) {
      return launchSession(project, name, review, raw, onSetup);
    }
    expandForSession(STANDALONE);
    // An empty folder asks Core for its default instead of inheriting the focused cwd.
    run("space.new", { name, folder: "", machine: "" });
    return;
  }
  const { projects, raw } = draft.action === "Create" ? await readProjects() : draft.form;
  const next = [...projects];
  const project = draft.action === "Remove" ? undefined : draft.project;
  if (draft.action === "Remove") {
    next.splice(draft.form.index, 1);
  } else if (draft.action === "Create") {
    next.push(draft.project);
  } else {
    next[draft.form.index] = draft.project;
  }
  if (project?.worktree) {
    validate(next);
    if (draft.action === "Edit") {
      await checkPlan(raw, "Edit");
    }
    const pending = await prepareWorktree(projectRoot(project.folder), review);
    if (pending) {
      return pending;
    }
  }
  await saveProjects(next, raw);
  if (!draft.target || draft.target === shared("nix-whistle.project")) {
    setShared("nix-whistle.project", directory(project?.folder));
  }
}
