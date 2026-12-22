// whistle-ui's core: ui(published, world) -> { model, effects }, and command(c, published,
// world) -> effects. Pure and synchronous like whistle's (ADR 0004): it imports nothing from
// Herdr, and main.js (the shell) reads Herdr into its arguments and carries out the effects.
// It reads only whistle's public contract (docs/contracts/), never whistle's own modules.
//
// published: whistle's public keys as Herdr holds them: { whistle: shared("whistle"),
//            hints: shared("whistle.hints"), events: shared("whistle.events"),
//            config: shared("whistle.config") } (each undefined or null while unset).
//
// world: { folder: this mod's folder ("whistle-ui"), props: this copy's block props,
//          size: its drawn size { width, height } | null (not measured), viewport: the window's
//          drawable size | null, layout: Herdr's layout tree, focused: { pane, terminal } | null,
//          panes: [{ pane, title, program }], shared: { keynav: shared("keynav"),
//          "keynav.field:<active>": that field's entry, "whistle-ui.seen": the seq of the last
//          event any copy handled }, now: ms,
//          and what this copy kept from its last call (the model's fields): last: the seq of
//          the last event it handled (null: none read yet, a new copy), flash: the bar's flash
//          { text, until, sequence } | null, box: the hints box it opened, as JSON (null: none;
//          undefined: unknown, a new copy) }
//
// model: { bar: what the bar draws { badge, label, marker, color?, problem? }, null for the corner
//          block; last, flash, box: to hand back in the next world }
//
// effects: { openOverlay: name, spec } (closing the one open under that name first),
//          { closeOverlay: name }, { run: "<command>" }, { seen: seq } (written to SEEN).

import type { LayoutNode } from "../../frontend.js";
import type { Published, PublicConfig, UiWorld, Flash, Bar, UiEffect } from "../../types/whistle.js";
import type { OverlaySpec } from "herdr";
import { readState, hintsOf, eventsSince, configOf } from "./read.js";
import { hintsBox } from "./box.js";
import { utilityFor } from "./utilities.js";
import { selectedRows, VISUAL_ACCENT } from "./visual-lines.js";

type State = NonNullable<ReturnType<typeof readState>>;
interface Block {
  id: string;
  mod?: string;
  shown: boolean;
  props: Record<string, unknown>;
  outline?: NonNullable<NonNullable<LayoutNode["content"]>["pane"]>["selection_outline"] | null;
}

// How long a flash shows (ms), unless the key sequence changes first.
export const FLASH_MS = 2000;
// The hints box's overlay name, and the settings dialog's.
const HINTS = "hints",
  SETTINGS = "settings";

const isObject = (v: unknown): v is Record<string, unknown> => Boolean(v) && typeof v === "object" && !Array.isArray(v);
const propsOf = (n: LayoutNode) => (isObject(n.content?.props) ? n.content.props : {});
// Props as text, object keys sorted at every depth: copies tell their blocks apart by props.
const stable = (v: unknown): string => {
  if (Array.isArray(v)) return `[${v.map(stable).join(",")}]`;
  if (isObject(v))
    return `{${Object.keys(v)
      .sort()
      .map((k) => `${JSON.stringify(k)}:${stable(v[k])}`)
      .join(",")}}`;
  return JSON.stringify(v ?? null);
};

// The corner block (`corner: true`, sized 0 px): it draws nothing and shows the hints with no
// bar shown.
export const isCorner = (props: unknown) => isObject(props) && props.corner === true;

function blocks(layout: LayoutNode) {
  const out: Block[] = [];
  const walk = (n: LayoutNode, hidden: boolean) => {
    if (!n) return;
    const h = hidden || Boolean(n.hidden);
    if (n.type === "block")
      out.push({
        id: n.id,
        mod: n.content?.mod,
        props: propsOf(n),
        shown: !h,
        outline: n.content?.tab != null ? n.content.pane?.selection_outline : null,
      });
    const children = n.children ?? [];
    const active =
      n.type === "stack"
        ? (children.find((c) => !c.hidden && c.id === n.active) ?? children.find((c) => !c.hidden))
        : null;
    for (const c of children) walk(c, h || (active !== null && c !== active));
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
  return Boolean(l) && stable(l!.props) === stable(world.props ?? {});
};

// The names of Herdr's own spaces, tabs and agents mods' blocks, which whistle selects as stock
// fields (they take no part in keynav, so only the whistle state's field names them).
const STOCK: Record<string, string> = { spaces: "Spaces", tabs: "Tabs", agents: "Agents" };

// The mod of a keynav field key: the folder name before the first space (docs/contracts/keynav.md).
const modOfFieldKey = (key: string) => key.split(" ")[0];

type Navigation = NonNullable<Published["whistle"]>["navigation"];
const hint = (key: string | undefined, action: string) => (key ? `${key} ${action}` : "");
const hints = (...items: string[]) => items.filter(Boolean).join("  ·  ");

// Where the keyboard is, as the bar says it: in TYPE, the terminal if a pane is focused; in
// WHISTLE, the terminal and its selected pane's title, the selected keynav field's label
// (docs/contracts/keynav.md), or a stock field's name (the whistle state's field), else nothing.
function where(state: State, world: UiWorld, spaceHint?: string, k?: Navigation) {
  if (state.utilityInput)
    return hints(
      utilityFor(state.utilityInput)?.title ?? "Utility",
      hint([state.cancel ?? "Esc", state.entry ?? "Ctrl+Space"].filter(Boolean).join(" or "), "to navigate"),
    );
  if (state.mode !== "whistle") return world.focused?.pane ? "Terminal" : "";
  if (state.onTerminal) {
    const p = (world.panes ?? []).find((x) => x.pane === state.pane);
    const name = (p?.title || p?.program?.name || "").slice(0, 40);
    return name ? `Terminal · ${name}` : "Terminal";
  }
  if (state.field === "panel")
    return hints("Utility pane", hint(k?.pick, "to browse"), hint(k?.close, "close"), hint(k?.panes, "to return"));
  if (state.field === "spaces")
    return (
      spaceHint ?? hints("Session", hint(k?.visual, "select sessions"), hint(k?.close, "close"), hint(k?.edit, "edit"))
    );
  if (state.field === "tabs" || state.field === "agents")
    return hints(STOCK[state.field], hint(k?.visual, "select"), hint(k?.close, "close"));
  if (state.field === "prs") {
    const view = world.shared["nix-whistle.pr-view"];
    const compact = !!world.size && world.size.width < 420;
    const label = (title: string, ...actions: string[]) =>
      compact ? hints(...actions.filter(Boolean).slice(0, 2)) || title : hints(title, ...actions);
    const back = hint(k?.cancel, "back");
    const move = hint(k?.move, "move");
    const enter = hint(k?.pick, "open");
    if (view?.page === "diff") {
      const pair = (previous?: string, next?: string) => [previous, next].filter(Boolean).join(compact ? " " : " / ");
      return label(
        "PR diff",
        hint(pair(k?.previous, k?.next), "files"),
        hint(k?.files, "browse"),
        !view.hunks ? "" : hint(pair(k?.before, k?.after), "hunks"),
        view.row === "thread" ? hint(k?.pick, "thread") : view.row ? "" : hint(k?.visual, "select"),
        hint(k?.review, "review"),
      );
    }
    if (view?.page === "browse")
      return label(
        "Changed files",
        move,
        hint(k?.type, "filter"),
        view.action === "batches" ? hint(k?.pan, "batch") : "",
        enter,
        hint(k?.cancel, "cancel"),
      );
    if (view?.page === "detail")
      return label(
        "Overview",
        hint(k?.files, "Changes"),
        view.action === "merge" ? hint(k?.merge, "Merge") : "",
        hint(k?.review, "review"),
        hint(k?.activateLast, "refresh"),
      );
    if (view?.page === "files") return label("Changes", hint(k?.files, "browse"), enter, hint(k?.cancel, "Overview"));
    if (view?.page === "stack") {
      const apply = view.action === "extend" ? "add to stack" : "create stack";
      const review =
        view.action === "merge" ? hint(k?.merge, "merge stack") : view.action ? hint(k?.activateLast, apply) : "";
      if (compact && review) return review;
      return label("Stack", move, enter, review, back);
    }
    if (view?.page === "list")
      return label("Pull requests", move, enter, hint(k?.visual, "select"), hint(k?.activateLast, "refresh"));
    if (view?.page === "batch") {
      if (view.action === "progress") return "Updating selected PRs on GitHub…";
      if (view.action === "result") return label("Batch result", move, hint(k?.pick, "refresh"));
      return label("Selected PRs", move, hint(k?.pick, "choose"), hint(k?.cancel, "cancel"));
    }
    if (view?.page === "merge") return label("Merge options", move, hint(k?.pick, "review"), back);
    if (view?.page === "confirm-action" || view?.page === "confirm" || view?.page === "deliver")
      return label("Confirmation", move, hint(k?.pick, "choose"), hint(k?.cancel, "cancel"));
    return label("Pull requests", move, hint(k?.pick, "select"), back);
  }
  const tool = utilityFor(state.field);
  if (tool)
    return hints(
      tool.title,
      hint(k?.move, "move"),
      hint(k?.pick, "open"),
      tool.id === "artifacts" ? hint(k?.left, "return") : hint(k?.type, tool.id === "browser" ? "interact" : "edit"),
      hint(k?.cancel, "back"),
      hint(k?.close, "close"),
    );
  const active = world.shared?.keynav?.active;
  if (typeof active === "string") {
    const label = world.shared?.[`keynav.field:${active}`]?.label;
    return typeof label === "string" ? label : modOfFieldKey(active);
  }
  const block = blocks(world.layout).find((b) => b.id === state.field);
  const stock = block?.mod === "sheet-side" ? block.props.part : block?.mod === "sheet-tabs" ? "tabs" : block?.mod;
  return STOCK[stock as string] ?? "";
}

// The bar: inert, why; whistle not running, that; switched off, "Whistle off"; else the mode
// badge and where the keyboard is. A flash shows over the label; the marker counts config
// problems.
function bar(
  state: State | null,
  config: PublicConfig | null,
  flash: Flash | null,
  world: UiWorld,
  resize: string | null | undefined,
  visual: NonNullable<Published["whistle"]>["visual"],
  spaceHint?: string,
  k?: Navigation,
): Bar {
  if (!state) return { badge: null, label: "Whistle isn't running", marker: null };
  if (state.inert) return { badge: null, label: "", marker: null, problem: state.inert.problem };
  const n = config?.problems?.length ?? 0;
  const marker = n ? `⚠ ${n}` : null;
  if (state.enabled === false) return { badge: null, label: flash?.text ?? "Whistle off", marker };
  const mode = state.mode === "whistle" ? "whistle" : "type";
  const outline = blocks(world.layout).find((b) => b.shown && b.outline)?.outline;
  if (mode === "whistle" && resize) {
    const label =
      resize === "sidebar"
        ? hints(k?.resizeSidebar ?? "h/l", "Resize sidebar")
        : hints(k?.resizePane ?? "h/j/k/l", "Move pane dividers");
    return { badge: "RESIZE", color: outline?.resize ?? outline?.whistle, label, marker };
  }
  const lines = world.shared["nix-whistle.pr-view"]?.lines;
  if (mode === "whistle" && state.field === "prs" && lines) {
    const label = hints(
      `${lines} line${lines === 1 ? "" : "s"}`,
      hint(k?.move, "extend"),
      hint(k?.comment || k?.pick, "comment"),
      hint(k?.cancel, "cancel"),
    );
    return { badge: "VISUAL LINE", color: VISUAL_ACCENT, label, marker };
  }
  const pulls = state.field === "prs" ? world.shared["nix-whistle.pr-view"]?.pulls : undefined;
  if (mode === "whistle" && (visual || pulls != null)) {
    const count = pulls ?? selectedRows(visual!).length;
    const noun = pulls != null ? "PR" : (visual?.kind ?? "session");
    const label = hints(
      `${count} ${noun}${count === 1 ? "" : "s"}${visual?.project ? " in this Space" : ""}`,
      hint(noun === "tab" ? k?.pan : k?.move, "extend"),
      hint(k?.end, "to end"),
      hint(k?.skip, "skip/restore"),
      count && pulls != null ? hint(k?.merge, "merge") : "",
      count ? hint(k?.close, pulls != null ? "close PRs" : "close") : "",
      hint(k?.cancel, "cancel"),
    );
    return { badge: "VISUAL LINE", color: VISUAL_ACCENT, label, marker };
  }
  return {
    badge: mode.toUpperCase(),
    color: outline?.[mode],
    label: flash?.text ?? where(state, world, spaceHint, k),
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
  if (from == null) return { last: last === Infinity ? 0 : last, flash: null };
  const sequence = sequenceOf(state);
  if (events.length)
    return { last, flash: { text: events.map((e) => e.text).join(" · "), until: world.now + FLASH_MS, sequence } };
  const f = world.flash;
  return { last, flash: f && world.now < f.until && f.sequence === sequence ? f : null };
}

// The hints box this copy should have open: the lead's, while whistle runs in WHISTLE with hints
// to show and the block's `hints` isn't false. Docked on the bar, or at the corner.
function box(published: Published, state: State | null, world: UiWorld): OverlaySpec | null {
  if (!state || state.inert || state.mode !== "whistle" || !leads(world) || world.props?.hints === false) return null;
  const h = hintsOf(published.hints);
  if (!h) return null;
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
    ...(b.at ? { at: b.at } : {}),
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
  const { last, flash } = flashed(published, state, world);
  const spec = box(published, state, world);
  const sent = spec ? JSON.stringify(spec) : null;
  const effects: UiEffect[] = [];
  // Any copy that handled events keeps where it got to, for the next new copy.
  if (last !== (world.shared?.[SEEN] ?? 0)) effects.push({ seen: last });
  // Only the lead closes a box: another copy's close would close the lead's (the shell finds
  // the box open under the name, whichever copy opened it).
  if (spec && sent !== world.box) effects.push({ openOverlay: HINTS, spec });
  else if (!spec && world.box !== null && leads(world)) effects.push({ closeOverlay: HINTS });
  return {
    model: {
      bar: isCorner(world.props)
        ? null
        : bar(
            state,
            configOf(published.config),
            flash,
            world,
            published.whistle?.resize,
            published.whistle?.visual,
            published.whistle?.spaceHint,
            published.whistle?.navigation,
          ),
      last,
      flash,
      box: sent,
    },
    effects,
  };
}

// Every copy receives settings commands; only the lead opens the dialog. With
// sticky Normal the native dialog borrows keyboard input without leaving Normal.
export function command(c: string, published: Published, world: UiWorld): UiEffect[] {
  if (c !== "settings" || !leads(world)) return [];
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
export const keepCommand = (mod: string, keys: string[]) => `whistle.keep-mapping:${JSON.stringify({ mod, keys })}`;
