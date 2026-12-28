// Read shared snapshots only. main.ts owns the live subscriptions and applies effects.
import type { JsonObject } from "./shared/json.js";
import type { PaneInfo, OverlaySpec } from "herdr";
import type { Shared, LayoutNode } from "../../frontend.js";
import type { Size } from "gpui-kit";
import type { Bar, Published, WhistleState as State } from "../../types/whistle.js";
import { visibleBlocks } from "./shared/desktop/visibility.js";
import { isObject } from "./shared/json.js";
import { hintsBox } from "./box.js";
import { configOf, eventsSince, hintsOf, readState, stable } from "./shared/whistle/protocol.js";
import { reviewHelp } from "./shared/whistle/presentation/pull-requests.js";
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
    "whistle-ui.seen": number | null;
    "nix-whistle.pr-view"?: Shared["nix-whistle.pr-view"] | null;
  };
  size: Size | null;
  viewport: Size | null;
}
export type UiEffect =
  | { run: string }
  | { seen: number }
  | { closeOverlay: string }
  | { openOverlay: string; spec: OverlaySpec };

export const FLASH_MS = 2000;
const HINTS = "hints";
const SETTINGS = "settings";
export const isCorner = (props: unknown) => isObject(props) && props.corner === true;

// The first visible bar owns the overlay. A zero-sized corner handles it
// only when no bar is visible. Copies identify their block by its props.
function placement({ layout, folder, props }: UiWorld) {
  let bar: JsonObject | undefined;
  let corner: JsonObject | undefined;
  let outline;
  for (const { content } of visibleBlocks(layout)) {
    if (typeof content?.tab === "string") {
      outline ??= content.pane?.selection_outline;
    }
    if (content?.mod === folder) {
      if (isCorner(content.props)) {
        corner ??= content.props;
      } else {
        bar ??= content.props ?? {};
      }
    }
  }
  const owner = bar ?? corner;
  return { leads: owner !== undefined && stable(owner) === stable(props ?? {}), outline };
}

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

function where(state: State, world: UiWorld, published: Published) {
  if (state.utilityInput) {
    return hints(
      hint(
        [state.utilityInput === "browser" ? "" : (state.desktop?.cancel ?? "Esc"), state.desktop?.entry ?? "Ctrl+Space"]
          .filter(Boolean)
          .join(" or "),
        "to navigate",
      ),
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
  const { navigation: k, welcome, spaceHint } = state;
  const fullscreen = hint(state.fullscreenKey, "fullscreen");
  if (state.onTerminal) {
    if (welcome) {
      return (
        hints(hint(welcome.type, "type"), hint(welcome.move, "move"), fullscreen, hint(welcome.picker, "go to")) ||
        "Terminal"
      );
    }
    const p = (world.panes ?? []).find((x) => x.pane === state.pane);
    const name = (p?.title || p?.program?.name || "").slice(0, 40);
    return name ? `Terminal · ${name}` : "Terminal";
  }
  if (state.field === "utilities") {
    return hints(hint(welcome?.pan, "tools"), hint(welcome?.pick, "toggle")) || "Utilities";
  }
  if (state.field === "panel") {
    return (
      hints(
        hint(k?.edit, "address"),
        hint(k?.pick, "open"),
        fullscreen,
        hint(k?.resize, "resize"),
        hint(k?.close, "close"),
        hint(k?.panes, "return"),
      ) || "Utility pane"
    );
  }
  if (state.field === "browser") {
    return (
      hints(
        hint(k?.edit, "address"),
        fullscreen,
        hint(k?.resize, "resize"),
        hint(k?.pick, "open"),
        hint(k?.cancel, "back"),
        hint(k?.close, "close"),
      ) || "Browser"
    );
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
    const view = world.shared["nix-whistle.pr-view"];
    if (view?.action === "progress") {
      return view.page === "batch" ? "Updating selected PRs on GitHub…" : "Sending…";
    }
    const rows = view && k && reviewHelp(view, k, "bar")[0]?.rows;
    return rows ? hints(...rows.map(({ shortcut, label }) => hint(shortcut, label))) : "Pull requests";
  }
  const tool = utilityFor(state.field);
  if (tool) {
    return (
      hints(
        hint(k?.move, "move"),
        hint(k?.pick, "open"),
        fullscreen,
        tool.id === "artifacts" ? hint(k?.left, "return") : hint(k?.type, "edit"),
        hint(k?.cancel, "back"),
        close,
      ) || tool.title
    );
  }
  return state.fieldLabel ?? "";
}

function bar(
  state: State | null,
  published: Published,
  flash: Flash | null,
  world: UiWorld,
  outline: ReturnType<typeof placement>["outline"],
): Bar {
  if (!state) {
    return { badge: null, label: "Whistle isn't running", marker: null };
  }
  if (state.inert) {
    return { badge: null, label: "", marker: null, problem: state.inert.problem };
  }
  const { resize, visual, navigation: k } = state;
  const n = configOf(published.config)?.problems?.length ?? 0;
  const marker = n ? `⚠ ${n}` : null;
  if (state.enabled === false) {
    return { badge: null, label: flash?.text ?? "Whistle off", marker };
  }
  const mode = state.mode === "whistle" ? "whistle" : "type";
  if (mode === "whistle" && resize) {
    const target = resize === "sidebar" ? "sidebar" : resize === "panel" ? "utility" : "dividers";
    const direction = hint(resize === "sidebar" ? k?.resizeSidebar : k?.resizePane, target);
    const label =
      hints(direction, resize === "panel" ? hint(state.desktop?.entry, "done") : hint(k?.type, "type")) || target;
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
  if (!state || state.inert || state.mode !== "whistle" || world.props?.hints === false) {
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
  const state = readState(published.whistle);
  const { leads, outline } = placement(world);
  const { last, flash } = flashed(published, state, world);
  const spec = leads ? box(published, state, world) : null;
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
  } else if (!spec && world.box !== null && leads) {
    effects.push({ closeOverlay: HINTS });
  }
  return {
    model: {
      bar: isCorner(world.props) ? null : bar(state, published, flash, world, outline),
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
  if (c !== "settings" || !placement(world).leads) {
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
