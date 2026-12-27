// Read shared snapshots only. main.ts owns the live subscriptions and applies effects.
import type { JsonObject } from "./shared/json.js";
import type { PaneInfo, OverlaySpec } from "herdr";
import type { Shared, LayoutNode } from "../../frontend.js";
import type { Size } from "gpui-kit";
import type { Bar, Published, KeynavEntry } from "../../types/whistle.js";
import { isObject } from "./shared/json.js";
import { hintsBox } from "./box.js";
import { configOf, eventsSince, hintsOf, readState, stable } from "./shared/whistle/protocol.js";
import { utilityFor } from "./shared/whistle/utilities.js";
import { selectedRows, VISUAL_ACCENT } from "./shared/input/visual-lines.js";

interface Flash {
  text: string;
  until: number;
  sequence: string;
}
export interface Kept {
  last: number | null;
  flash: Flash | null;
  box?: string | null;
}
export interface UiWorld extends Kept {
  layout: LayoutNode;
  focused: { pane: string | null } | null;
  panes: Array<Pick<PaneInfo, "pane"> & Partial<Pick<PaneInfo, "title" | "program">>>;
  now: number;
  props?: JsonObject;
  folder: string;
  shared: {
    keynav: KeynavEntry | null;
    "whistle-ui.seen": number | null;
    "nix-whistle.pr-view"?: Shared["nix-whistle.pr-view"] | null;
    [key: `keynav.field:${string}`]: KeynavEntry | null;
  };
  size: Size | null;
  viewport: Size | null;
}
export type UiEffect =
  | { run: string }
  | { seen: number }
  | { closeOverlay: string }
  | { openOverlay: string; spec: OverlaySpec };

type State = NonNullable<ReturnType<typeof readState>> & { utilityInput?: string; entry?: string; cancel?: string };
interface Block {
  id: string;
  mod?: string;
  shown: boolean;
  props: JsonObject;
  outline?: NonNullable<NonNullable<LayoutNode["content"]>["pane"]>["selection_outline"] | null;
}

// How long a flash shows (ms), unless the key sequence changes first.
export const FLASH_MS = 2000;
// The hints box's overlay name, and the settings dialog's.
const HINTS = "hints",
  SETTINGS = "settings";

const propsOf = (n: LayoutNode) => (isObject(n.content?.props) ? n.content.props : {});
// The corner block (`corner: true`, sized 0 px): it draws nothing and shows the hints with no
// bar shown.
export const isCorner = (props: unknown) => isObject(props) && props.corner === true;

function blocks(layout: LayoutNode) {
  const out: Array<Block> = [];
  const walk = (n: LayoutNode, hidden: boolean) => {
    if (!n) {
      return;
    }
    const h = hidden || Boolean(n.hidden);
    if (n.type === "block") {
      out.push({
        id: n.id,
        mod: n.content?.mod,
        props: propsOf(n),
        shown: !h,
        outline: typeof n.content?.tab === "string" ? n.content.pane?.selection_outline : null,
      });
    }
    const children = n.children ?? [];
    const active =
      n.type === "stack"
        ? (children.find((c) => !c.hidden && c.id === n.active) ?? children.find((c) => !c.hidden))
        : null;
    for (const c of children) {
      walk(c, h || (active !== null && c !== active));
    }
  };
  walk(layout, false);
  return out;
}

// The block that shows the hints and opens the settings: the first bar that shows, else the
// corner block if it shows, else none.
export function lead(layout: LayoutNode, folder: string) {
  const all = blocks(layout).filter((b) => b.mod === folder && b.shown);
  return all.find((b) => !isCorner(b.props)) ?? all.find((b) => isCorner(b.props)) ?? null;
}

// Whether this copy is the lead's (copies know their block only by its props).
const leads = (world: UiWorld) => {
  const l = lead(world.layout, world.folder);
  return l !== undefined && l !== null && stable(l.props) === stable(world.props ?? {});
};

// The names of Herdr's own spaces, tabs and agents mods' blocks, which whistle selects as stock
// fields (they take no part in keynav, so only the whistle state's field names them).
const STOCK: Record<string, string> = { spaces: "Spaces", tabs: "Tabs", agents: "Agents" };

// The mod of a keynav field key: the folder name before the first space (docs/contracts/keynav.md).
const modOfFieldKey = (key: string) => key.split(" ")[0];

type Navigation = NonNullable<Published["whistle"]>["navigation"];
const hint = (key: string | undefined, action: string) => (key ? `${key} ${action}` : "");

// Budget about 240 px for the label between the badge and the guide.
// Keep whole actions in priority order, even before the first measurement.
function hints(...items: Array<string>) {
  let label = "";
  for (const item of items) {
    if (!item) {
      continue;
    }
    if (!label) {
      label = item;
    } else if (label.length + 3 + item.length <= 36) {
      label += ` · ${item}`;
    }
  }
  return label;
}

const pair = (a: string, b: string) => [a, b].filter(Boolean).join(" ");

function prHints(view: UiWorld["shared"]["nix-whistle.pr-view"], k: Navigation) {
  if (!k) {
    return "Pull requests";
  }
  const back = hint(k.cancel || k.back, "back");
  const move = hint(k.move, "move");
  const open = hint(k.pick, "open");
  const browse = hint(k.files, "browse");
  const review = hint(k.review, "review");
  const select = hint(k.visual, "select");
  const refresh = hint(k.activateLast, "refresh");
  switch (view?.page) {
    case "ready":
      return back;
    case "diff": {
      const row =
        view.row === "thread"
          ? hint(k.pick || k.type, "thread")
          : view.row === "back"
            ? hint(k.pick, "back")
            : view.row === "heading"
              ? move
              : select || hint(k.comment || k.pick || k.type, "comment");
      return hints(
        hint(pair(k.previous, k.next), "files"),
        row,
        view.hunks ? hint(pair(k.before, k.after), "hunks") : "",
        browse,
        review,
        back,
      );
    }
    case "browse":
      return hints(
        view.action === "batches" ? hint(k.pan, "batch") : hint(k.move, "files"),
        hint(k.type, "filter"),
        open,
        back,
      );
    case "detail":
      return hints(
        hint(k.files, "Changes"),
        view.action === "merge" ? hint(k.merge, "merge") : "",
        review,
        hint(k.type, "comment"),
        refresh,
        back,
      );
    case "files":
      if (view.row === "back") {
        return hints(hint(k.pick, "Overview"), hint(k.move, "files"));
      }
      if (view.row === "tabs") {
        return hints(hint(k.pan, "tabs"), hint(k.pick, "switch"), browse, back);
      }
      return hints(hint(k.move, "files"), view.row === "file" ? hint(k.pick, "diff") : "", browse, back);
    case "stack": {
      let action = "";
      if (view.action === "merge") {
        action = hint(k.merge, "merge stack");
      }
      if (view.action === "extend") {
        action = hint(k.activateLast, "add to stack");
      }
      if (view.action === "create") {
        action = hint(k.activateLast, "create stack");
      }
      return hints(action, hint(k.move, "layers"), open, back);
    }
    case "list":
      return hints(hint(k.move, "PRs"), open, select, refresh, back);
    case "batch":
      if (view.action === "progress") {
        return "Updating selected PRs on GitHub…";
      }
      if (view.action === "result") {
        return hints(move, hint(k.pick, "refresh"));
      }
      return hints(move, hint(k.pick, "choose"), back);
    case "merge":
      return hints(hint(k.move, "method"), hint(k.pick, "review"), back);
    case "confirm-action":
    case "confirm":
    case "deliver":
      return hints(move, hint(k.pick, "choose"), hint(k.cancel || k.back, "cancel"));
    case "link":
      return hints(hint(k.type, "link"), open, back);
    case "edit":
    case "conversation":
      return hints(hint(k.type, view.page === "edit" ? "edit" : "reply"), review, back, move);
    case "review":
    case "agents":
      return hints(hint(k.move, view.page === "review" ? "drafts" : "agents"), open, back);
    default:
      return hints(move, open, back);
  }
}

function where(state: State, world: UiWorld, published: Published) {
  if (state.utilityInput) {
    return hints(
      hint([state.cancel ?? "Esc", state.entry ?? "Ctrl+Space"].filter(Boolean).join(" or "), "to navigate"),
      utilityFor(state.utilityInput)?.title ?? "Utility",
    );
  }
  if (state.mode !== "whistle") {
    return world.focused?.pane ? "Terminal" : "";
  }
  if (state.sequence) {
    const group = hintsOf(published.hints);
    return hints(group?.keys ?? "", group?.exit ?? "") || state.sequence.group || "";
  }
  const { navigation: k, welcome, spaceHint } = published.whistle ?? {};
  if (state.onTerminal) {
    if (welcome) {
      return hints(hint(welcome.type, "type"), hint(welcome.move, "move"), hint(welcome.picker, "go to")) || "Terminal";
    }
    const p = (world.panes ?? []).find((x) => x.pane === state.pane);
    const name = (p?.title || p?.program?.name || "").slice(0, 40);
    return name ? `Terminal · ${name}` : "Terminal";
  }
  if (state.field === "utilities") {
    return hints(hint(welcome?.pan, "tools"), hint(welcome?.pick, "toggle")) || "Utilities";
  }
  if (state.field === "panel") {
    return hints(hint(k?.pick, "browse"), hint(k?.close, "close"), hint(k?.panes, "return")) || "Utility pane";
  }
  const select = hint(k?.visual, "select");
  const create = hint(k?.create, "new");
  const close = hint(k?.close, "close");
  if (state.field === "spaces") {
    return spaceHint || hints(hint(k?.move, "sessions"), create, hint(k?.edit, "edit"), select, close) || "Session";
  }
  if (state.field === "tabs") {
    return hints(hint(k?.pan, "tabs"), create, select, close) || "Tabs";
  }
  if (state.field === "agents") {
    return hints(hint(k?.move, "agents"), hint(k?.pick, "open"), create, select, close) || "Agents";
  }
  if (state.field === "prs") {
    return prHints(world.shared["nix-whistle.pr-view"], k) || "Pull requests";
  }
  const tool = utilityFor(state.field);
  if (tool) {
    return (
      hints(
        hint(k?.move, "move"),
        hint(k?.pick, "open"),
        tool.id === "artifacts" ? hint(k?.left, "return") : hint(k?.type, tool.id === "browser" ? "interact" : "edit"),
        hint(k?.cancel, "back"),
        close,
      ) || tool.title
    );
  }
  const active = world.shared?.keynav?.active;
  if (typeof active === "string") {
    const label = world.shared?.[`keynav.field:${active}`]?.label;
    return typeof label === "string" ? label : modOfFieldKey(active);
  }
  const block = blocks(world.layout).find((b) => b.id === state.field);
  const stock = block?.mod === "sheet-side" ? block.props.part : block?.mod === "sheet-tabs" ? "tabs" : block?.mod;
  return typeof stock === "string" ? (STOCK[stock] ?? "") : "";
}

// The bar: inert, why; whistle not running, that; switched off, "Whistle off"; else the mode
// badge and where the keyboard is. A flash shows over the label; the marker counts config
// problems.
function bar(state: State | null, published: Published, flash: Flash | null, world: UiWorld): Bar {
  if (!state) {
    return { badge: null, label: "Whistle isn't running", marker: null };
  }
  if (state.inert) {
    return { badge: null, label: "", marker: null, problem: state.inert.problem };
  }
  const { resize, visual, navigation: k } = published.whistle ?? {};
  const n = configOf(published.config)?.problems?.length ?? 0;
  const marker = n ? `⚠ ${n}` : null;
  if (state.enabled === false) {
    return { badge: null, label: flash?.text ?? "Whistle off", marker };
  }
  const mode = state.mode === "whistle" ? "whistle" : "type";
  const outline = blocks(world.layout).find((b) => b.shown && b.outline)?.outline;
  if (mode === "whistle" && resize) {
    const direction = resize === "sidebar" ? hint(k?.resizeSidebar, "sidebar") : hint(k?.resizePane, "dividers");
    const label = hints(direction, hint(k?.type, "type")) || (resize === "sidebar" ? "Sidebar" : "Pane dividers");
    return { badge: "RESIZE", color: outline?.resize ?? outline?.whistle, label, marker };
  }
  const lines = world.shared["nix-whistle.pr-view"]?.lines;
  if (mode === "whistle" && state.field === "prs" && lines) {
    const label = hints(
      `${lines} line${lines === 1 ? "" : "s"}`,
      hint(k?.move, "extend"),
      hint(k?.comment || k?.pick || k?.type, "comment"),
      hint(k?.cancel || k?.back, "cancel"),
    );
    return { badge: "VISUAL LINE", color: VISUAL_ACCENT, label, marker };
  }
  const pulls = state.field === "prs" ? world.shared["nix-whistle.pr-view"]?.pulls : undefined;
  const pullSelection = typeof pulls === "number";
  if (mode === "whistle" && (visual || pullSelection)) {
    const count = pulls ?? (visual ? selectedRows(visual).length : 0);
    const noun = pullSelection ? "PR" : (visual?.kind ?? "session");
    const label = hints(
      `${count} ${noun}${count === 1 ? "" : "s"}`,
      count ? "" : hint(k?.skip, "restore"),
      hint(noun === "pane" ? [k?.pan, k?.move].filter(Boolean).join("/") : noun === "tab" ? k?.pan : k?.move, "extend"),
      count && pullSelection ? hint(k?.merge, "merge") : "",
      count ? hint(k?.close, "close") : "",
      count ? hint(k?.skip, "toggle") : "",
      hint(k?.cancel, "cancel"),
    );
    return { badge: "VISUAL LINE", color: VISUAL_ACCENT, label, marker };
  }
  return {
    badge: mode.toUpperCase(),
    color: outline?.[mode],
    label: flash?.text ?? where(state, world, published),
    marker,
  };
}

const sequenceOf = (state: State | null) => JSON.stringify(state?.sequence?.keys ?? null);

// The private shared key holding the seq of the last event a copy handled, so a new copy
// (Herdr makes one on every layout change) goes on from there.
export const SEEN = "whistle-ui.seen";

// The events a bar flashes: those in the problem group (docs/contracts/events.md).
const FLASHED = { groups: ["problem"] };

// The flash after this call: the new problem events' texts, else the one kept while it lasts and
// the key sequence hasn't changed. A new copy (last null) goes on from SEEN; with none kept, it handles
// the events already there unshown. When seqs go back (whistle started again), every event is new.
function flashed(published: Published, state: State | null, world: UiWorld) {
  const seen = world.shared?.[SEEN];
  const from = world.last ?? (Number.isInteger(seen) ? seen : null);
  const { events, last } = eventsSince(published.events, from ?? Infinity, FLASHED);
  if (from === null || from === undefined) {
    return { last: last === Infinity ? 0 : last, flash: null };
  }
  const sequence = sequenceOf(state);
  if (events.length) {
    return { last, flash: { text: events.map((e) => e.text).join(" · "), until: world.now + FLASH_MS, sequence } };
  }
  const f = world.flash;
  return { last, flash: f && world.now < f.until && f.sequence === sequence ? f : null };
}

// The hints box this copy should have open: the lead's, while whistle runs in WHISTLE with hints
// to show and the block's `hints` isn't false. Docked on the bar, or at the corner.
function box(published: Published, state: State | null, world: UiWorld): OverlaySpec | null {
  if (!state || state.inert || state.mode !== "whistle" || !leads(world) || world.props?.hints === false) {
    return null;
  }
  const h = hintsOf(published.hints);
  if (!h) {
    return null;
  }
  const b = hintsBox(
    h.items,
    world.viewport,
    isCorner(world.props) ? null : { place: world.props ?? {}, size: world.size ?? null },
  );
  return {
    mod: world.folder,
    kind: "window",
    frame: "none",
    width: b.width,
    height: b.height,
    at: b.at,
    props: { part: "hints", width: b.width },
  };
}

// A broken shortcut file must not turn a mode change into an implicit
// keystroke. Recheck the selected terminal when the user clicks.
export function canResumeTyping({ whistle, config }: Published) {
  return (
    whistle?.v === 1 &&
    whistle.sticky &&
    whistle.mode === "whistle" &&
    whistle.onTerminal &&
    !whistle.resize &&
    !whistle.sequence &&
    whistle.welcome?.type === "" &&
    configOf(config)?.problems?.some(({ source }) => source === "keybindings.toml" || source === "keybindings.json")
  );
}

export function ui(published: Published, world: UiWorld) {
  const current = readState(published.whistle);
  const state =
    current && "utilityInput" in current
      ? { ...current, entry: published.whistle?.desktop?.entry, cancel: published.whistle?.desktop?.cancel }
      : current;
  const { last, flash } = flashed(published, state, world);
  const spec = box(published, state, world);
  const sent = spec ? JSON.stringify(spec) : null;
  const effects: Array<UiEffect> = [];
  // Any copy that handled events keeps where it got to, for the next new copy.
  if (last !== (world.shared?.[SEEN] ?? 0)) {
    effects.push({ seen: last });
  }
  // Only the lead closes a box: another copy's close would close the lead's (the shell finds
  // the box open under the name, whichever copy opened it).
  if (spec && sent !== world.box) {
    effects.push({ openOverlay: HINTS, spec });
  } else if (!spec && world.box !== null && leads(world)) {
    effects.push({ closeOverlay: HINTS });
  }
  return {
    model: {
      bar: isCorner(world.props) ? null : bar(state, published, flash, world),
      last,
      flash,
      box: sent,
    },
    effects,
  };
}

// Every copy receives settings commands; only the lead opens the dialog. With
// sticky Normal the native dialog borrows keyboard input without leaving Normal.
export function command(c: string, published: Published, world: UiWorld): Array<UiEffect> {
  if (c !== "settings" || !leads(world)) {
    return [];
  }
  const dialog: UiEffect = {
    openOverlay: SETTINGS,
    spec: { mod: world.folder, kind: "dialog", width: 640, height: 0.8, props: { part: SETTINGS } },
  };
  return !published.whistle?.sticky && readState(published.whistle) ? [{ run: "whistle.mode:type" }, dialog] : [dialog];
}

// The settings commands the dialog runs (docs/contracts/commands.md, Settings commands): a mod's
// mappings on or off, and keeping one mod's mapping at a conflicting key sequence (keys: Herdr
// key names, as whistle.config's conflicts give them in `seq`).
export const mappingsCommand = (mod: string, on: boolean) => `whistle.mappings-${on ? "on" : "off"}:${mod}`;
export const keepCommand = (mod: string, keys: Array<string>) =>
  `whistle.keep-mapping:${JSON.stringify({ mod, keys })}`;
