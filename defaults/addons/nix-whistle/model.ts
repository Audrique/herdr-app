import type {
  OverlaySpec,
  PaneInfo,
  SpaceInfo,
  focused,
  keys,
  notify,
  whistleInputMode,
  whistlePaneNavigation,
} from "herdr";
import type { JsonObject } from "./shared/json.js";
import type { ClientFile, ClientKeys } from "./bindings/preferences.js";
import type { LayoutNode, Shared } from "../../frontend.js";
import type {
  WhistleState,
  Notice,
  Subscriptions,
  WhistleEvent,
  ModMappings,
  ShortcutGroup,
  Problem,
  KeynavEntry,
} from "../../types/whistle.js";

export type Args = JsonObject & { name?: string; block?: string; pane?: string };
export interface Run {
  run: string;
  args?: Args;
  after?: string | null;
}
type PublishedKey =
  | "whistle"
  | "whistle.hints"
  | "whistle.events"
  | "whistle.config"
  | "whistle.subscribers"
  | "keynav"
  | "nix-whistle.folded-projects";
export type Publication =
  | { [K in PublishedKey]: { setShared: K; value: Shared[K] } }[PublishedKey]
  | { setShared: "nix-whistle.project"; value: string | null };

export type RouterOverlay = Omit<OverlaySpec, "props" | "mod"> &
  (
    | { mod: "help"; props: { whistleGuide: Array<ShortcutGroup>; guideKeys: Array<string>; clientFile: string } }
    | {
        mod: "confirm";
        props: { selection: NonNullable<Model["visual"]> };
      }
    | {
        mod: "nix-space-session" | "nix-space-edit" | "nix-space-remove";
        props: { action: string; target?: string; initial?: string };
      }
  );

export type Effect =
  | Run
  | { focusAnchor: true }
  | Publication
  | { write: string; expected: string | null; text: string }
  | { typeKey: string; terminal: string }
  | { notify: Parameters<typeof notify>[0] }
  | { overlay: RouterOverlay };
export interface Step {
  model: Model;
  effects: Array<Effect>;
  handled?: boolean;
}
export interface Input {
  repeat?: boolean;
  command?: string;
  key?: string;
  tick?: boolean;
  terminalSelected?: boolean;
  wrote?: string;
  ok?: boolean;
  error?: string | null;
}

export type Nav = Record<string, Record<string, string>>;
export interface Mapping extends Run {
  label: string;
  source: string;
  name?: never;
  map?: never;
  bad?: never;
}
export interface Group {
  name?: string;
  map: Bindings;
  bad?: never;
}
export interface Bindings {
  [key: string]: Mapping | Group;
}
export interface UserConfig {
  keys?: unknown;
  map?: JsonObject;
  enabled?: unknown;
  mods?: Record<string, boolean>;
}
export interface ConfigFile {
  text: string;
  json: UserConfig;
}
export interface Config {
  bindings: ClientKeys;
  utilityShortcuts?: Record<string, string>;
  enabled: boolean;
  sig: string;
  map: Bindings;
  keys: Record<string, Array<string>>;
  own: Record<string, string>;
  nav: Nav;
  disabledActions: Array<string>;
}
export interface Conflict {
  seq: Array<string>;
  mods: Array<string>;
  own?: string;
}
export interface Override {
  seq: Array<string>;
  over: Array<string>;
  source: string;
}
export interface Inert {
  problem: string;
  fix: string;
}
export type Keynav = Record<string, KeynavEntry | null>;
export type Field = {
  block: string;
  label?: string;
  stock?: string;
  mod?: string;
  key?: string;
  keys?: Record<string, string>;
  child?: string;
  utility?: boolean;
} & (
  | { kind: "terminal" }
  | { kind: "panel"; child: string }
  | { kind: "stock"; stock: string }
  | { kind: "keynav"; mod: string; key: string }
);
export interface SpaceGroup {
  path: string | null;
  sessions: Array<string>;
  folded?: boolean;
}
export interface Target {
  project?: string | null;
  kind: "workspace" | "pane" | "tab" | "project" | "session" | "agents" | "utilities" | "utility" | "frame" | "stale";
  id?: string | null;
  row?: string | null;
  space?: string;
  firstSession?: string;
  standalone?: boolean;
  hover?: string | null;
  path?: string | null;
  open?: string;
  items?: Array<string>;
  index?: number;
}

type Resize = { kind: "pane" | "sidebar" | "panel"; id: string; px: number; tab?: string; space?: string };
export type Model = Routing & ({ resize: Resize; visual?: never } | { resize: null; visual?: WhistleState["visual"] });
interface Routing {
  mode: "type" | "whistle";
  field: string | null;
  utilityInput?: string | null;
  fullscreen?: WhistleState["fullscreen"];
  recent: Array<string>;
  pane: string | null;
  holdUntil: number;
  told: string | null;
  files: { defaults: ConfigFile | null; user: ConfigFile | null; bindings: ClientFile | null };
  config: Config | null;
  problems: Array<Problem>;
  conflicts: Array<Conflict>;
  overrides: Array<Override>;
  mods: Array<{ name: string; on: boolean }>;
  sequence: Array<string> | null;
  menuTarget?: Target | null;
  waitFor: { block: string; until: number } | null;
  published: { value: WhistleState; signature: string } | null;
  publicSent: Partial<Record<PublicChange["setShared"], string>>;
  events: Array<WhistleEvent>;
  eventSeq: number;
  keynavActive?: string | null;
  fieldProblems?: Array<Problem>;
  requestAt?: number;
  inertRaised?: string | null;
}
export type Commands = Array<{ name: string; args: Array<{ name: string }> }> | null;
export interface World {
  prView?: Shared["nix-whistle.pr-view"] | null;
  layout: LayoutNode;
  focused: Pick<NonNullable<ReturnType<typeof focused>>, "space" | "tab" | "pane" | "terminal" | "shown"> | null;
  panes: Array<Pick<PaneInfo, "pane" | "tab" | "terminal" | "zoomed"> & Partial<Pick<PaneInfo, "title" | "program">>>;
  shared: Keynav;
  now: number;
  anchorFocused: boolean;
  keys: ReturnType<typeof keys> | null;
  desktop?: WhistleState["desktop"];
  keysText?: string | null;
  platform: string | null;
  configFiles: {
    defaults?: string | null;
    user?: string | null;
    bindings?: string | null;
    bindingsSource?: string;
    bindingsProblem?: string;
    nativeStrokes?: Array<string>;
  };
  commands: Commands;
  modMappings: ModMappings;
  props?: JsonObject;
  state: WhistleState | null;
  subscribers: Subscriptions | null;
  inputMode: ReturnType<typeof whistleInputMode>;
  sticky: boolean;
  paneNavigation?: Partial<NonNullable<ReturnType<typeof whistlePaneNavigation>>> | null;
  spaces?: Array<Pick<SpaceInfo, "id"> & { machine?: string | null; tabs: Array<{ id: string; settled?: boolean }> }>;
  spaceRows?: Array<string> | null;
  agentRows?: boolean | null;
  visibleAgents?: Array<string> | null;
  selectedAgent?: string | null;
  selectedAgentRow?: string | null;
  selectedUtility?: string | null;
  spaceGroups?: Array<SpaceGroup> | null;
  project?: string | null;
  foldedProjects?: Array<string>;
  spaceHover?: string | null;
  tabHover?: string | null;
}

export type PublicChange = Extract<Publication, { setShared: "whistle.hints" | "whistle.events" | "whistle.config" }>;

export const start = (): Routing & { resize: null; visual?: never } => ({
  mode: "type",
  resize: null,
  field: null,
  recent: [],
  pane: null,
  holdUntil: 0,
  told: null,
  files: { defaults: null, user: null, bindings: null },
  config: null,
  problems: [],
  conflicts: [],
  overrides: [],
  mods: [],
  sequence: null,
  waitFor: null,
  published: null,
  publicSent: {},
  events: [],
  eventSeq: 0,
});

const EVENTS_KEPT = 32;

// Each kind's groups. A kind is unique across groups; an event may be in several.
const GROUPS: Record<string, Array<string>> = {
  "mode-switched": ["mode"],
  "whistle-enabled": ["whistle"],
  "whistle-disabled": ["whistle"],
  "whistle-inert": ["whistle", "problem"],
  "whistle-active": ["whistle"],
  "sequence-started": ["sequence"],
  "sequence-ended": ["sequence"],
  "key-unmapped": ["sequence", "problem"],
  "field-selected": ["field"],
  "cant-select": ["field", "problem"],
  "command-ran": ["command"],
  "command-failed": ["command", "problem"],
  "verb-failed": ["command", "problem"],
  "conflict-new": ["config", "problem"],
  "mod-problem-new": ["config", "problem"],
  "settings-unread": ["settings", "problem"],
  "settings-broken": ["settings", "problem"],
  "settings-write-failed": ["settings", "problem"],
};

// The model with an event in its feed: { kind, text, ...data } numbered with the next seq, its
// groups added, the oldest dropped past EVENTS_KEPT.
export function raised(model: Model, event: Notice) {
  const seq = (model.eventSeq ?? 0) + 1;
  const { kind, text, ...data } = event;
  const e = { seq, kind, groups: [...(GROUPS[kind] ?? [])], text, ...data };
  return { ...model, eventSeq: seq, events: [...(model.events ?? []), e].slice(-EVENTS_KEPT) };
}
