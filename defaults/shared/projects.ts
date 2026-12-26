import type { SpaceInfo } from "herdr";
import type { Context } from "gpui-kit";
import type { Theme } from "../frontend.js";
import { div, svg } from "gpui-kit";
import { h_flex } from "gpui-base";
import { appHome, home, openOverlay, readTextFile, setShared, shared, writeTextFile } from "herdr";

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
interface Group<Row> {
  path: string | null;
  name: string;
  folded: boolean;
  sessions: Array<Row>;
}

// A sidebar selection/fold key, never a project path or native session ID.
export const STANDALONE = "@standalone";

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

export function startupTabs({ startup = "shell", agent = "pi", model, tabs }: Partial<Project>) {
  if (tabs !== undefined) {
    if (!Array.isArray(tabs) || !tabs.length) {
      throw new Error("Expected a nonempty tabs list");
    }
    for (const tab of tabs) {
      if (!Array.isArray(tab?.panes) || !tab.panes.length) {
        throw new Error("Each tab needs a nonempty panes list");
      }
      if (tab.name !== undefined && (typeof tab.name !== "string" || !tab.name.trim())) {
        throw new Error("Invalid tab name");
      }
      if (tab.split !== undefined && !["right", "down"].includes(tab.split)) {
        throw new Error("Use split right or down");
      }
      for (const argv of tab.panes) {
        if (
          !Array.isArray(argv) ||
          argv.some((arg) => typeof arg !== "string" || arg.includes("\0")) ||
          (argv.length && !argv[0].trim())
        ) {
          throw new Error("Use an argv list per pane, or [] for a shell");
        }
      }
    }
    return tabs;
  }
  if (!Object.keys(startups).includes(startup)) {
    throw new Error("Use startup shell, agent or agent+nvim");
  }
  if (!Object.keys(agents).includes(agent)) {
    throw new Error("Use agent pi, codex or claude");
  }
  if (startup === "shell") {
    return undefined;
  }
  const argv = agent === "codex" ? [agent, "--no-daemon"] : [agent];
  if (model !== undefined) {
    if (typeof model !== "string" || !/^[a-z0-9][a-z0-9._:/@+-]*$/i.test(model)) {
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

export function validate(projects: unknown): asserts projects is Array<Project> {
  if (!Array.isArray(projects)) {
    throw new Error("Expected a list in spaces.json");
  }
  const seen = new Set();
  for (const p of projects) {
    if (typeof p?.name !== "string" || !p.name.trim()) {
      throw new Error("Enter a space name");
    }
    const path = typeof p.folder === "string" && directory(p.folder);
    if (!path) {
      throw new Error("Use an absolute folder or ~/…");
    }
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

export async function readProjects() {
  const raw = await readTextFile(file());
  const projects: unknown = raw === null ? [] : JSON.parse(raw);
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

// Keep native IDs for space.select. The most specific local project owns a session.
export function groupSessions<Row extends { w: SpaceInfo }>(projects: Array<Project>, rows: Array<Row>) {
  const folded = new Set(shared("nix-whistle.folded-projects") ?? []);
  const groups = projects.map((p) => {
    const path = directory(p.folder)!;
    return { ...p, path, folded: folded.has(path), sessions: [] as Array<Row> };
  });
  const byDepth = [...groups].sort((a, b) => b.path.length - a.path.length);
  const other: Group<Row> = { name: "Standalone", path: null, folded: folded.has(STANDALONE), sessions: [] };
  for (const row of rows) {
    const { machine, folder, project } = row.w;
    const path = !machine && directory(folder);
    const group =
      (!machine && groups.find((p) => p.path === project)) ||
      (path && byDepth.find((p) => path === p.path || path.startsWith(p.path === "/" ? "/" : p.path + "/")));
    (group || other).sessions.push(row);
  }
  return [...groups, other];
}

export function projectHeader(group: Group<unknown>, t: Theme, collapsed: boolean, selected: boolean) {
  const { path, name, folded, sessions } = group;
  const key = path ?? STANDALONE;
  const label = path ? `${name} · ${path}` : "Standalone sessions";
  const shortcuts = shared("whistle")?.welcome;
  const toggle = shortcuts?.fold || (folded && shortcuts?.expand);
  const header = h_flex()
    .id(path ? `project:${path}` : "standalone-sessions")
    .h(path ? 26 : 30)
    .px(collapsed ? 2 : 8)
    .flex_none()
    .items_center()
    .rounded(6)
    .gap(collapsed ? 2 : 7)
    .when(collapsed, (el) => el.justify_center())
    .text_size(11.5)
    .text_color(selected ? t.accent : t.muted)
    .tooltip(`${label} · Click${toggle ? " or " + toggle : ""} to ${folded ? "expand" : "collapse"}`)
    .cursor_pointer()
    .hover((s) => s.bg(t.hover))
    .on_click(() => {
      const folds = new Set(shared("nix-whistle.folded-projects") ?? []);
      if (!folds.delete(key)) {
        folds.add(key);
      }
      setShared("nix-whistle.project", key);
      setShared("nix-whistle.folded-projects", [...folds]);
    })
    .child(
      svg(`mods/workspace-chrome/chevron-${folded ? "right" : "down"}.svg`)
        .size(11)
        .flex_none()
        .text_color(t.dim),
    )
    .when(!!path, (el) =>
      el.child(
        svg("mods/workspace-chrome/folder.svg")
          .size(collapsed ? 12 : 14)
          .flex_none()
          .text_color(selected ? t.accent : t.muted),
      ),
    )
    .when(!collapsed || !!path, (el) =>
      el.child(
        div()
          .font_medium()
          .min_w(0)
          .truncate()
          .child(collapsed ? [...name][0] : name),
      ),
    )
    .when(folded && !collapsed, (el) => el.child(div().flex_none().text_color(t.dim).child(String(sessions.length))));
  if (path) {
    return header;
  }
  return header
    .mt(4)
    .pr(collapsed ? 2 : 0)
    .border_t(1)
    .border_color(t.border)
    .child(div().flex_1())
    .child(
      h_flex()
        .id("new-standalone-session")
        .size(collapsed ? 22 : 26)
        .flex_none()
        .rounded(7)
        .items_center()
        .justify_center()
        .text_color(t.dim)
        .hover((s) => s.bg(t.selected).text_color(t.foreground))
        .tooltip("New standalone session · n")
        .on_click((_e, cx) => {
          cx.stop_propagation();
          openOverlay({
            kind: "dialog",
            mod: "nix-space-session",
            width: 540,
            height: 400,
            props: { action: "New session", target: STANDALONE },
          });
        })
        .child(svg("mods/workspace-chrome/plus.svg").size(15)),
    );
}
