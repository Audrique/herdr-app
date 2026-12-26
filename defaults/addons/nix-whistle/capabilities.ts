import type { JsonObject } from "../../shared/json.js";
import type { Model, Target, World, RouterOverlay } from "../../types/whistle.js";
// Private interaction contract for managed Normal. Resolve an identity first,
// then ask what it can do. Missing operations never act on the pane behind it.
// A recipe is data: only the router executes it. Owners of dynamic rows (e.g.
// agents) revalidate the visible item when they receive a delegated command.
export const STANDALONE = "@standalone";
type Selection = NonNullable<Model["visual"]>;
export type ListKind = Selection["kind"];
function reviewClose(selection: Selection): { overlay: RouterOverlay } {
  // Retain the shipped session dialog contract for older copies.
  const props = selection.kind === "session" ? { sessions: selection } : { selection };
  return { overlay: { mod: "confirm", kind: "dialog", width: 460, height: 340, props } };
}
const vertical: Record<string, number> = { down: 1, up: -1 };
const horizontal: Record<string, number> = { left: -1, right: 1 };
export const visualBlocks = {
  session: {
    block: "spaces",
    label: "Spaces",
    motion: vertical,
    close: (selection: Selection) =>
      selection.anchor === selection.cursor
        ? run("space.close", { id: selection.rows[selection.cursor] })
        : reviewClose(selection),
  },
  agent: { block: "agents", label: "Agents", motion: vertical, close: reviewClose },
  tab: { block: "tabs", label: "Tabs", motion: horizontal, close: reviewClose },
  pane: { block: "main", label: "Panes", motion: { ...horizontal, ...vertical }, close: reviewClose },
} as const;
const select = (kind: ListKind, id: string, project?: string) => ({ range: { kind, id, project } });
export function hasSelection({ rows, anchor, cursor, skipped }: Selection) {
  const omit = new Set(skipped);
  return rows.slice(Math.min(anchor, cursor), Math.max(anchor, cursor) + 1).some((id) => !omit.has(id));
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
const pick = { keynav: "pick" };
const agentRow = (row: string | null | undefined, action: string) =>
  row && { keynav: `${action}:${encodeURIComponent(row)}` };
const closeTool = ({ id, space }: Target) =>
  id && run(`sheet-tabs.close-utility:${id}:${encodeURIComponent(space ?? "")}`);
export function capabilities(target: Target | null, prView?: World["prView"]) {
  const id = target?.id;
  switch (target?.kind) {
    case "agents":
      return {
        move: "vertical",
        input: "terminal",
        resize: "sidebar",
        open: agentRow(target.row, "pick"),
        toggleFold: agentRow(target.row, "toggle-fold"),
        expand: agentRow(target.row, "expand"),
        create: run("mod.open", { name: "new-menu" }),
        visual: id && select("agent", id),
        close: id && run(`sheet-side.close-agent:${encodeURIComponent(id)}`),
        rename: id && run(`sheet-side.rename-agent:${encodeURIComponent(id)}`),
      };
    case "project":
    case "session": {
      const session = target.kind === "session" && id;
      return {
        move: "vertical",
        input: "terminal",
        resize: "sidebar",
        open: session ? { focus: "main" } : target.firstSession && { session: target.firstSession },
        create: target.standalone
          ? spaceDialog("New session", { target: STANDALONE })
          : target.hover
            ? target.path && spaceDialog("New session", { target: target.path })
            : run("mod.open", { name: "nix-space-session" }),
        edit: id && id !== STANDALONE && spaceDialog(session ? "Edit session" : "Edit", { target: id }),
        close: session && run("space.close", { id }),
        visual: session
          ? select("session", session)
          : id && target.firstSession && select("session", target.firstSession, id),
        rename: session && run("space.rename", { id }),
      };
    }
    case "tab":
      return {
        move: "horizontal",
        input: "terminal",
        create: run("tab.new", target.space ? { space: target.space } : {}),
        visual: id && select("tab", id),
        close: id && run("tab.close", { id }),
      };
    case "pane":
      return {
        move: "spatial",
        input: "terminal",
        resize: "pane",
        visual: id && select("pane", id),
        create: id && run("pane.split", { pane: id, direction: "right" }),
        close: id && run("pane.close", { pane: id }),
      };
    case "utilities":
      return {
        move: "horizontal",
        open: id && { keynav: `pick:${id}:${encodeURIComponent(target.space ?? "")}` },
        close: id && id === target.open && { keynav: `close:${id}:${encodeURIComponent(target.space ?? "")}` },
      };
    case "frame":
      return { move: "spatial", enter: { focus: id }, cancel: { terminal: true }, close: closeTool(target) };
    case "utility":
      return {
        move: "vertical",
        input: "owner",
        open: pick,
        cancel: { keynav: "cancel" },
        // Let the list owner resolve a rapid v x in order, even before paint.
        // A close meant for a published range must never close the panel.
        close:
          id === "prs" && prView?.page === "list"
            ? { keynav: typeof prView.pulls === "number" ? "close-selection" : "close-list" }
            : closeTool(target),
        visual: id === "prs" && { keynav: "visual" },
        skip: id === "prs" && prView?.page === "list" && { keynav: "skip" },
        review: id === "prs",
      };
    default:
      return {};
  }
}

// Undefined means perpendicular motion. A missing item is a boundary, not
// permission to wrap. Only the layout router knows the next adjacent field.
export function listStep(target: Target, direction: string) {
  const axis = capabilities(target).move;
  const [before, after] = axis === "horizontal" ? ["left", "right"] : ["up", "down"];
  if (direction !== before && direction !== after) {
    return;
  }
  const { items, index } = target;
  if (!items || index === undefined) {
    return;
  }
  const forward = direction === after;
  const id = index < 0 ? items.at(forward ? 0 : -1) : items[index + (forward ? 1 : -1)];
  return { id, exit: forward && index >= 0 && !id };
}
