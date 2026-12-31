import type { JsonObject } from "../shared/json.js";
import type { Config, Model, Target, World, Run, RouterOverlay } from "../model.js";
import { STANDALONE } from "../shared/projects/selection.js";

type Selection = NonNullable<Model["visual"]>;
export type ListKind = Selection["kind"];
type Motion = "vertical" | "horizontal" | "spatial" | "grid";
export type Action = Exclude<keyof Config["bindings"]["actions"], "guide"> | "pick" | "cancel";
export interface RangeStart {
  kind: ListKind;
  id: string;
  project?: string;
}
export type Recipe =
  | Run
  | { keynav: string }
  | { range: RangeStart }
  | { fullscreen: NonNullable<Model["fullscreen"]> }
  | { terminal: true }
  | { focus: string | null | undefined }
  | { session: string }
  | { overlay: RouterOverlay }
  | { setShared: "nix-whistle.folded-projects"; value: Array<string> };
type Handler = (target: Target, world: World) => Recipe | null | undefined | false | "";
type Divider = NonNullable<Model["resize"]>["kind"];
type Direction = keyof Config["bindings"]["resize"];
export const resizeDirections: Record<Divider, Array<Direction>> = {
  pane: ["left", "down", "up", "right"],
  sidebar: ["left", "right"],
  panel: ["left", "down", "up", "right"],
};

function reviewClose(selection: Selection): { overlay: RouterOverlay } {
  return { overlay: { mod: "confirm", kind: "dialog", width: 460, height: 340, props: { selection } } };
}

interface Modes {
  input?: "terminal" | "owner";
  divider?: Divider;
}
interface Block {
  readonly move: Motion;
  readonly motion: Readonly<Record<string, number>>;
  readonly actions: Readonly<Partial<Record<Action, Handler>>>;
  readonly modes: Readonly<Modes>;
}

const horizontal = { left: -1, right: 1 };
const vertical = { down: 1, up: -1 };
const grid = { ...horizontal, ...vertical };
const motions = { horizontal, vertical, spatial: grid, grid };

// The builder runs once. It stores no focus, preferences or host objects.
// An action sees only the target revalidated for this particular stroke.
function whistle(move: Motion, actions: Partial<Record<Action, Handler>>) {
  const modes: Modes = {};
  const base: Block = { move, motion: motions[move], actions, modes };
  return {
    ...base,
    insert(input: "terminal" | "owner") {
      modes.input = input;
      return this;
    },
    resize(divider: Divider) {
      modes.divider = divider;
      return this;
    },
    visualLine(
      kind: ListKind,
      block: string,
      label: string,
      close: (selection: Selection) => Run | { overlay: RouterOverlay } = reviewClose,
    ) {
      actions.visual = ({ id, firstSession, kind: row }) =>
        row === "project"
          ? id && firstSession && { range: { kind, id: firstSession, project: id } }
          : id && { range: { kind, id } };
      return { ...base, block, label, close };
    },
  };
}

export function spaceDialog(
  action: string,
  selection: { target?: string; initial?: string },
): { overlay: RouterOverlay } {
  const session = action.endsWith("session");
  const mod =
    action === "New session" ? "nix-space-session" : action === "Remove" ? "nix-space-remove" : "nix-space-edit";
  return {
    overlay: {
      kind: "dialog",
      mod,
      width: session ? 540 : 560,
      height: action === "New session" ? 400 : session ? 336 : 540,
      props: { action, ...selection },
    },
  };
}

const run = (command: string, args: JsonObject = {}) => ({ run: command, args });
const agentRow =
  (action: string): Handler =>
  ({ row }) =>
    row && { keynav: `${action}:${encodeURIComponent(row)}` };
const closeTool = ({ id, space }: Target) =>
  id && run(`sheet-tabs.close-utility:${id}:${encodeURIComponent(space ?? "")}`);
const editAddress = ({ id, space }: Target) =>
  id === "browser" && space && run(`nix-browser.edit:${encodeURIComponent(space)}`);
const fullscreenUtility: Handler = ({ id }, { focused }) =>
  id && { fullscreen: { kind: "utility", id, space: focused?.space ?? null } };

function fold(expand: boolean): Handler {
  return ({ kind, id }, world) => {
    if (kind !== "project" || !id) {
      return;
    }
    const folded = new Set(world.foldedProjects);
    if (expand || folded.has(id)) {
      folded.delete(id);
    } else {
      folded.add(id);
    }
    return { setShared: "nix-whistle.folded-projects", value: [...folded] };
  };
}

const spaces = whistle("vertical", {
  pick: ({ kind, id, firstSession }) =>
    kind === "session" && id ? { focus: "main" } : firstSession && { session: firstSession },
  create: ({ standalone, hover, path }) =>
    standalone
      ? spaceDialog("New session", { target: STANDALONE })
      : hover
        ? path && spaceDialog("New session", { target: path })
        : run("mod.open", { name: "nix-space-session" }),
  edit: ({ kind, id }) =>
    id && id !== STANDALONE && spaceDialog(kind === "session" ? "Edit session" : "Edit", { target: id }),
  close: ({ kind, id }) => kind === "session" && id && run("space.close", { id }),
  rename: ({ kind, id }) => kind === "session" && id && run("space.rename", { id }),
  fold: fold(false),
  expand: fold(true),
})
  .insert("terminal")
  .resize("sidebar")
  .visualLine("session", "spaces", "Spaces", (selection) =>
    selection.anchor === selection.cursor
      ? run("space.close", { id: selection.rows[selection.cursor] })
      : reviewClose(selection),
  );

const agents = whistle("vertical", {
  pick: agentRow("pick"),
  fold: agentRow("toggle-fold"),
  expand: agentRow("expand"),
  create: () => run("mod.open", { name: "new-menu" }),
  close: ({ id }) => id && run(`sheet-side.close-agent:${encodeURIComponent(id)}`),
  rename: ({ id }) => id && run(`sheet-side.rename-agent:${encodeURIComponent(id)}`),
})
  .insert("terminal")
  .resize("sidebar")
  .visualLine("agent", "agents", "Agents");

const tabs = whistle("horizontal", {
  create: ({ space }) => run("tab.new", space ? { space } : {}),
  close: ({ id }) => id && run("tab.close", { id }),
})
  .insert("terminal")
  .visualLine("tab", "tabs", "Tabs");

const panes = whistle("spatial", {
  fullscreen: ({ id }, { focused }) => id && focused?.tab && { fullscreen: { kind: "pane", id, tab: focused.tab } },
  create: ({ id }) => id && run("pane.split", { pane: id, direction: "right" }),
  close: ({ id }) => id && run("pane.close", { pane: id }),
})
  .insert("terminal")
  .resize("pane")
  .visualLine("pane", "main", "Panes");

const strip = whistle("horizontal", {
  pick: ({ id, space }) => id && { keynav: `pick:${id}:${encodeURIComponent(space ?? "")}` },
  close: ({ id, space, open }) => id && id === open && { keynav: `close:${id}:${encodeURIComponent(space ?? "")}` },
});

const frame = whistle("spatial", {
  fullscreen: fullscreenUtility,
  edit: editAddress,
  pick: ({ id }) => ({ focus: id }),
  cancel: () => ({ terminal: true }),
  close: closeTool,
}).resize("panel");

const contents = whistle("grid", {
  fullscreen: fullscreenUtility,
  edit: editAddress,
  pick: () => ({ keynav: "pick" }),
  cancel: () => ({ keynav: "cancel" }),
  close: closeTool,
})
  .insert("owner")
  .resize("panel");

// PR rows and diff lines belong to the utility. Queue rapid v x in order
// even before paint, and never close the panel for a vanished selection.
const review = whistle("grid", {
  ...contents.actions,
  fold: () => ({ keynav: "next-region" }),
  expand: () => ({ keynav: "previous-region" }),
  close: (target, { prView }) =>
    prView?.popup
      ? { keynav: "close-popup" }
      : prView?.page === "list"
        ? { keynav: typeof prView.pulls === "number" ? "close-selection" : "close-list" }
        : closeTool(target),
  visual: () => ({ keynav: "visual" }),
  skip: (_target, { prView }) => prView?.page === "list" && { keynav: "skip" },
})
  .insert("owner")
  .resize("panel");

// Only used when a shipped list has no active keynav registration.
export const STOCK_FIELDS: Record<string, Record<string, string>> = {
  spaces: { label: spaces.label, down: "space.next", up: "space.prev" },
  tabs: { label: tabs.label, right: "tab.next", left: "tab.prev" },
  agents: { label: agents.label, down: "agent.next", up: "agent.prev", pick: "terminal" },
};

export const visualBlocks = { session: spaces, agent: agents, tab: tabs, pane: panes };
const blocks = {
  session: spaces,
  project: spaces,
  agents,
  tab: tabs,
  pane: panes,
  utilities: strip,
  frame,
  utility: contents,
};

export function blockFor(target: Target | null): Block | undefined {
  if (!target || target.kind === "stale" || target.kind === "workspace") {
    return;
  }
  return target.kind === "utility" && target.id === "prs" ? review : blocks[target.kind];
}

export function reviewsPulls(target: Target | null) {
  return blockFor(target) === review;
}

export function recipe(target: Target | null, action: Action, world: World) {
  return (target && blockFor(target)?.actions[action]?.(target, world)) || undefined;
}
