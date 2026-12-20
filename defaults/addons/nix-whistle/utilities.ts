import type { LayoutNode } from "../../frontend.js";
// Private shipped registry. The layout owns placement and stable block IDs;
// these ID/mod pairs get shipped controls. See defaults/ADDONS.md.
export const utilities = [
  {
    id: "files",
    mod: "files",
    key: "f",
    title: "Files",
    width: 64,
    icon: "mods/files/file.svg",
    welcomeIcon: "files",
    about: "The folder you're in as a tree. Open a file to read it, highlighted.",
    hint: "hjkl to move  ·  Enter to open",
  },
  {
    id: "changes",
    mod: "changes",
    key: "c",
    title: "Changes",
    width: 86,
    icon: "mods/changes/changes.svg",
    welcomeIcon: "git-compare",
    about: "What your agents changed: every file with its diff, and a commit box.",
    hint: "j/k to move  ·  Enter for diff  ·  i edit",
  },
  {
    id: "prs",
    mod: "prs",
    key: "p",
    title: "PRs",
    width: 62,
    icon: "mods/workspace-chrome/prs.svg",
    welcomeIcon: "prs",
    about: "Review GitHub pull requests, post comments or send drafts to a new agent. Requires gh.",
    hint: "j/k to move  ·  Enter to open  ·  i to comment",
  },
  {
    id: "browser",
    mod: "nix-browser",
    key: "b",
    title: "Browser",
    width: 86,
    platform: "linux",
    icon: "mods/workspace-chrome/browser.svg",
    welcomeIcon: "browser",
    about: "Browse public sites or localhost in a temporary Chrome profile. Requires google-chrome and Node.js 22+.",
    hint: "hjkl to move  ·  Enter or i to interact",
  },
  {
    id: "tasks",
    mod: "tasks",
    key: "t",
    title: "Scheduled Tasks",
    width: 144,
    icon: "mods/workspace-chrome/clock.svg",
    welcomeIcon: "clock",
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
    welcomeIcon: "automation",
    about: "Start agents on a schedule or when a pull request opens on a session branch.",
    hint: "j/k to move  ·  Enter to choose  ·  i to edit",
  },
];

export const utilityFor = (id: string | null) => utilities.find((tool) => tool.id === id);
export const offered = (platform: string | null | undefined) =>
  utilities.filter((tool) => !tool.platform || tool.platform === platform);

// Match layout::active_child, including when a saved selection is hidden.
export const stackActive = (stack: LayoutNode) =>
  stack.children?.find((child) => !child.hidden && child.id === stack.active)?.id ??
  stack.children?.find((child) => !child.hidden)?.id;

export function availableUtilities(
  platform: string | null | undefined,
  body: LayoutNode | null | undefined,
  enabled: string[] | null | undefined,
) {
  const supported = offered(platform).filter(({ id }) => !Array.isArray(enabled) || enabled.includes(id));
  // Old custom sheet layouts without a stack retain the two original buttons.
  if (!body) return supported.filter(({ id }) => id === "files" || id === "changes");
  if (body.hidden) return [];
  return (body.children ?? []).flatMap(({ id, content, hidden }) =>
    supported.filter((tool) => !hidden && tool.id === id && tool.mod === content?.mod),
  );
}
