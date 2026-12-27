import type { SpaceInfo } from "herdr";
import type { Project } from "../configuration.js";
import type { Review } from "../worktree.js";

export interface Form {
  projects: Array<Project>;
  raw: string | null;
  index: number;
}

export type Submission =
  | { action: "Edit session"; original: SpaceInfo; name: string }
  | { action: "New session"; project: Project | undefined; raw: string | null; name: string; standalone: boolean }
  | { action: "Create"; project: Project; target?: string }
  | { action: "Edit"; form: Form; project: Project; target?: string }
  | { action: "Remove"; form: Form; target?: string };

export type Loading = { step: "loading"; motions: Array<string>; submittedName?: string };
export type Stage =
  | Loading
  | { step: "failed"; error: string }
  | { step: "editing"; form: Form; error?: string }
  | { step: "saving"; form: Form; review?: Review }
  | { step: "review"; form: Form; review: Review; submission: Submission }
  | { step: "setup"; form: Form }
  | { step: "closed" };

export function readAction(value = "Create"): Submission["action"] {
  if (
    value === "Create" ||
    value === "Edit" ||
    value === "Remove" ||
    value === "New session" ||
    value === "Edit session"
  ) {
    return value;
  }
  throw new Error("Unknown project dialog action");
}

export function fields(
  action: Submission["action"],
  form: Form | undefined,
  target: string | undefined,
  startup: string,
) {
  if (!form || action === "New session" || action === "Edit session") {
    return ["name"];
  }
  const keys = form.index >= 0 && !target ? ["space"] : [];
  if (action !== "Remove") {
    keys.push("name", "folder", "prefix", "worktree");
    if (!form.projects[form.index]?.tabs) {
      keys.push("startup");
      if (startup !== "shell") {
        keys.push("agent", "model");
      }
    }
    keys.push("beforeSession");
  }
  return keys;
}
