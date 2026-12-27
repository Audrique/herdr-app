import { STANDALONE } from "./selection.js";
import type { Context } from "gpui-kit";
import { appHome, home, readTextFile, setShared, shared, writeTextFile } from "herdr";
import { isArray, isObject, parseJson } from "../json.js";

export interface Project {
  name: string;
  folder: string;
  sessionPrefix?: string;
  worktree?: boolean;
  base?: string;
  beforeSession?: string;
  startup?: string;
  agent?: string;
  model?: string;
  tabs?: Array<{ name?: string; split?: "right" | "down"; panes: Array<Array<string>> }>;
}

const file = () => `${appHome()}/spaces.json`;

export function directory(folder: string | null | undefined) {
  const path = (folder ?? "").replace(/^~(?=\/|$)/, home());
  if (!path.startsWith("/")) {
    return null;
  }
  const parts = [];
  for (const part of path.split("/")) {
    if (part === "..") {
      parts.pop();
    } else if (part && part !== ".") {
      parts.push(part);
    }
  }
  return "/" + parts.join("/");
}

export const startups = { shell: "Shell", agent: "Agent", "agent+nvim": "Agent + nvim ." };
export const agents: Record<string, string> = { pi: "Pi", codex: "Codex", claude: "Claude" };

export const claudeModels = { "": "Claude default", sonnet: "Sonnet", opus: "Opus", haiku: "Haiku" };

function validateTabs(tabs: unknown): asserts tabs is NonNullable<Project["tabs"]> {
  if (!isArray(tabs) || !tabs.length) {
    throw new Error("Expected a nonempty tabs list");
  }
  for (const tab of tabs) {
    if (!isObject(tab) || !isArray(tab.panes) || !tab.panes.length) {
      throw new Error("Each tab needs a nonempty panes list");
    }
    if (tab.name !== undefined && (typeof tab.name !== "string" || !tab.name.trim())) {
      throw new Error("Invalid tab name");
    }
    if (tab.split !== undefined && tab.split !== "right" && tab.split !== "down") {
      throw new Error("Use split right or down");
    }
    for (const argv of tab.panes) {
      if (
        !isArray(argv) ||
        argv.some((arg) => typeof arg !== "string" || arg.includes("\0")) ||
        (argv.length && (typeof argv[0] !== "string" || !argv[0].trim()))
      ) {
        throw new Error("Use an argv list per pane, or [] for a shell");
      }
    }
  }
}
export function startupTabs({
  startup = "shell",
  agent = "pi",
  model,
  tabs,
}: {
  startup?: unknown;
  agent?: unknown;
  model?: unknown;
  tabs?: unknown;
}) {
  if (typeof startup !== "string" || !Object.hasOwn(startups, startup)) {
    throw new Error("Use startup shell, agent or agent+nvim");
  }
  if (typeof agent !== "string" || !Object.hasOwn(agents, agent)) {
    throw new Error("Use agent pi, codex or claude");
  }
  if (model !== undefined && typeof model !== "string") {
    throw new Error("Enter a model ID or leave it blank for the default");
  }
  if (tabs !== undefined) {
    validateTabs(tabs);
    return tabs;
  }
  if (startup === "shell") {
    return undefined;
  }
  const argv = agent === "codex" ? [agent, "--no-daemon"] : [agent];
  if (model !== undefined) {
    if (!/^[a-z0-9][a-z0-9._:/@+-]*$/i.test(model)) {
      throw new Error("Enter a model ID or leave it blank for the default");
    }
    if (agent === "codex" && !/^(gpt-|codex-|o\d)[\w.-]*$/.test(model)) {
      throw new Error("Use an OpenAI model ID for Codex");
    }
    if (agent === "claude" && !Object.keys(claudeModels).includes(model)) {
      throw new Error("Choose a Claude model");
    }
    argv.push("--model", model);
  }
  return [{ panes: startup === "agent" ? [argv] : [argv, ["nvim", "."]] }];
}

export function projectRoot(folder: unknown) {
  const path = typeof folder === "string" && directory(folder);
  if (!path) {
    throw new Error("Use an absolute folder or ~/…");
  }
  return path;
}
export function validate(projects: unknown): asserts projects is Array<Project> {
  if (!isArray(projects)) {
    throw new Error("Expected a list in spaces.json");
  }
  const seen = new Set<string>();
  for (const p of projects) {
    if (!isObject(p) || typeof p.name !== "string" || !p.name.trim()) {
      throw new Error("Enter a space name");
    }
    const path = projectRoot(p.folder);
    if (p.sessionPrefix !== undefined && (typeof p.sessionPrefix !== "string" || !p.sessionPrefix.trim())) {
      throw new Error("Enter a session prefix or omit sessionPrefix");
    }
    if (p.worktree !== undefined && typeof p.worktree !== "boolean") {
      throw new Error("worktree must be true or false");
    }
    if (p.base !== undefined && (typeof p.base !== "string" || !p.base.trim())) {
      throw new Error("base must be a branch name");
    }
    if (
      p.beforeSession !== undefined &&
      (typeof p.beforeSession !== "string" || !p.beforeSession.trim() || p.beforeSession.includes("\0"))
    ) {
      throw new Error("beforeSession must be a nonempty shell script without NUL characters");
    }
    startupTabs(p);
    if (seen.has(path)) {
      throw new Error("That folder already has a space");
    }
    seen.add(path);
  }
}

export async function checkPlan(raw: string | null, dialog: "Edit" | "New session") {
  if ((await readTextFile(file())) !== raw) {
    throw new Error("spaces.json changed. Reopen " + dialog);
  }
}

export async function readProjects() {
  const raw = await readTextFile(file());
  const projects: unknown = raw === null ? [] : parseJson(raw);
  validate(projects);
  return { raw, projects };
}

// The sidebar only needs metadata. Don't persist another copy of a user's
// shell script in shared.json; New session reads the actual file before launch.
function publishProjects(projects: Array<Project>) {
  setShared(
    "nix-whistle.projects",
    projects.map(({ beforeSession: _script, ...project }) => project),
  );
}

export async function saveProjects(projects: Array<Project>, raw: string | null) {
  validate(projects);
  await writeTextFile(file(), JSON.stringify(projects, null, 2) + "\n", raw);
  publishProjects(projects);
}

export function loadProjects(cx: Context) {
  cx.spawn(async () => {
    const previous = shared("nix-whistle.projects");
    try {
      const { projects } = await readProjects();
      if (JSON.stringify(previous) !== JSON.stringify(shared("nix-whistle.projects"))) {
        return;
      }
      publishProjects(projects);
      const selected = shared("nix-whistle.project");
      if (selected && selected !== STANDALONE && !projects.some((p) => directory(p.folder) === selected)) {
        setShared("nix-whistle.project", null);
      }
    } catch (error) {
      console.error(`spaces.json: ${error}`);
    }
  });
}
