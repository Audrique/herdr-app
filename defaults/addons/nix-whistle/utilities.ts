import type { LayoutNode } from "../../frontend.js";
// Private shipped registry. The layout owns placement and stable block IDs;
// these ID/mod pairs get shipped controls. See defaults/ADDONS.md.
export const utilities = [
  {
    id: "prs",
    mod: "prs",
    key: "p",
    title: "PRs",
    width: 62,
    icon: "mods/workspace-chrome/prs.svg",
    about: "Review, stack or merge pull requests. Send comments to an agent or GitHub. Requires gh.",
    hint: "j/k move  ·  Enter open  ·  i comment  ·  r review",
  },
  {
    id: "browser",
    mod: "nix-browser",
    key: "b",
    title: "Browser",
    width: 86,
    platforms: ["linux", "macos", "windows"],
    icon: "mods/workspace-chrome/browser.svg",
    about: "Browse with a separate Herdr profile on X11 or macOS. Linux also offers temporary Chrome previews.",
    hint: "Enter to choose  ·  i to interact  ·  Ctrl+Space to leave",
  },
  {
    id: "tasks",
    mod: "tasks",
    key: "t",
    title: "Scheduled Tasks",
    width: 144,
    icon: "mods/workspace-chrome/clock.svg",
    about: "Run an agent on a local schedule. Catch up once when you reopen Desktop.",
    hint: "j/k to move  ·  Enter to choose  ·  i to edit",
  },
  {
    id: "automations",
    mod: "automations",
    key: "a",
    title: "Automations",
    width: 122,
    icon: "mods/workspace-chrome/automation.svg",
    about: "Start agents on a schedule or when a pull request opens on a session branch.",
    hint: "j/k to move  ·  Enter to choose  ·  i to edit",
  },
  {
    id: "artifacts",
    mod: "artifacts",
    key: "r",
    title: "Artifacts",
    width: 96,
    icon: "mods/workspace-chrome/artifacts.svg",
    about: "Read Briefs from all scheduled tasks in your private agent-artifacts checkout.",
    hint: "j/k to move  ·  Enter or l to open  ·  h to return",
  },
];

export const utilityFor = (id: string | null) => utilities.find((tool) => tool.id === id);
export const offered = (platform: string | null | undefined) =>
  utilities.filter((tool) => !tool.platforms || tool.platforms.includes(platform ?? ""));

// Match layout::active_child, including when a saved selection is hidden.
export const stackActive = (stack: LayoutNode) =>
  stack.children?.find((child) => !child.hidden && child.id === stack.active)?.id ??
  stack.children?.find((child) => !child.hidden)?.id;

export function availableUtilities(platform: string | null | undefined, body: LayoutNode | null | undefined) {
  const supported = offered(platform);
  if (!body || body.hidden) return [];
  return (body.children ?? []).flatMap(({ id, content, hidden }) =>
    supported.filter((tool) => !hidden && tool.id === id && tool.mod === content?.mod),
  );
}
