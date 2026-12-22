// Private data exchanged between the managed Whistle anchor and its pure router.
// All runtime imports must stay local to each installed mod.
import type * as host from "herdr";
import type { ClientFile, ClientKeys } from "../addons/nix-whistle/bindings.js";
import type { LayoutNode, WhistleState, Shared } from "../frontend.js";

export type Args = Record<string, unknown> & { name?: string; block?: string; pane?: string };
export interface Run {
  run: string;
  args?: Args;
  after?: string | null;
}
export type Effect =
  | Run
  | { focusAnchor: true }
  | { setShared: string; value: unknown }
  | { write: string; expected: string | null; text: string }
  | { typeKey: string; terminal: string }
  | { notify: Parameters<typeof host.notify>[0] }
  | { overlay: host.OverlaySpec };
export interface Step {
  model: Model;
  effects: Effect[];
  handled?: boolean;
}
export interface Input {
  command?: string;
  key?: string;
  tick?: boolean;
  terminalSelected?: boolean;
  wrote?: string;
  ran?: string;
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
  map?: Record<string, unknown>;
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
  keys: Record<string, string[]>;
  own: Record<string, string>;
  nav: Nav;
  disabledActions: string[];
}
export interface Problem {
  source: string;
  detail: string;
}
export interface Conflict {
  seq: string[];
  mods: string[];
  own?: string;
}
export interface Override {
  seq: string[];
  over: string[];
  source: string;
}
export interface Notice {
  kind: string;
  text: string;
  [detail: string]: unknown;
}
export interface WhistleEvent extends Notice {
  seq: number;
  groups: string[];
}
export interface Filter {
  groups?: string[];
  kinds?: string[];
}
export type Subscriptions = Record<string, Filter>;
export interface Inert {
  problem: string;
  fix: string;
  reason: string;
}
export interface KeynavEntry {
  v?: number;
  label?: string;
  keys?: Record<string, string>;
  active?: string | null;
  after?: string;
  at?: number;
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
  sessions: string[];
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
  items?: string[];
  index?: number;
}

export interface Model {
  mode: "type" | "whistle";
  resize: { kind: string; id: string; px: number; tab?: string } | null;
  visual?: WhistleState["visual"];
  field: string | null;
  utilityInput?: string | null;
  recent: string[];
  pane: string | null;
  holdUntil: number;
  told: string | null;
  files: { defaults: ConfigFile | null; user: ConfigFile | null; bindings: ClientFile | null };
  config: Config | null;
  problems: Problem[];
  conflicts: Conflict[];
  overrides: Override[];
  mods: { name: string; on: boolean }[];
  sequence: string[] | null;
  menuTarget?: Target | null;
  waitFor: { block: string; until: number } | null;
  published: string | null;
  publicSent: Record<string, string | null>;
  events: WhistleEvent[];
  eventSeq: number;
  keynavActive?: string | null;
  fieldProblems?: Problem[];
  requestAt?: number;
  inertRaised?: string | null;
}
export type Commands = ReturnType<typeof host.commands> | null;
export interface ShortcutGroup {
  title: string;
  here?: boolean;
  rows: { shortcut: string; label: string }[];
}
export interface World {
  prView?: Shared["nix-whistle.pr-view"] | null;
  layout: LayoutNode;
  focused: ReturnType<typeof host.focused>;
  panes: host.PaneInfo[];
  shared: Keynav;
  now: number;
  anchorFocused: boolean;
  keys: ReturnType<typeof host.keys> | null;
  desktop?: WhistleState["desktop"];
  keysText?: string | null;
  herdr?: string | null;
  folder: string;
  copies: Record<string, string>;
  platform: string | null;
  configFiles: {
    defaults?: string | null;
    user?: string | null;
    bindings?: string | null;
    bindingsSource?: string;
    bindingsProblem?: string;
    nativeStrokes?: string[];
  };
  commands: Commands;
  modMappings: Record<string, { v: number; map: Record<string, unknown> }>;
  props?: Record<string, unknown>;
  state: WhistleState | null;
  subscribers: Subscriptions | null;
  inputMode: ReturnType<typeof host.whistleInputMode>;
  sticky: boolean;
  paneNavigation?: ReturnType<typeof host.whistlePaneNavigation>;
  spaces?: host.SpaceInfo[];
  spaceRows?: string[] | null;
  agentRows?: boolean | null;
  visibleAgents?: string[] | null;
  selectedAgent?: string | null;
  selectedAgentRow?: string | null;
  selectedUtility?: string | null;
  spaceGroups?: SpaceGroup[] | null;
  project?: string | null;
  foldedProjects?: string[];
  spaceHover?: string | null;
  tabHover?: string | null;
}

export type Hints = NonNullable<ReturnType<typeof import("../addons/nix-whistle/facts.js").hints>>;
export type HintItem = Hints["items"][number];
export type PublicConfig = ReturnType<typeof import("../addons/nix-whistle/facts.js").config>;
export type EventFilter = Filter | ((event: WhistleEvent) => boolean);
export interface Published {
  whistle: WhistleState | null;
  hints: (Hints & { v: number }) | null;
  config: (PublicConfig & { v: number }) | null;
  events: { v: number; events: WhistleEvent[] } | null;
}
export interface Flash {
  text: string;
  until: number;
  sequence: string;
}
export interface Kept {
  last: number | null;
  flash: Flash | null;
  box?: string | null;
}
export interface UiWorld extends Kept, Pick<World, "folder" | "layout" | "focused" | "panes" | "now" | "props"> {
  shared: {
    keynav: KeynavEntry | null;
    "whistle-ui.seen": number | null;
    "nix-whistle.pr-view"?: Shared["nix-whistle.pr-view"] | null;
    [key: `keynav.field:${string}`]: KeynavEntry | null;
  };
  size: import("gpui-kit").Size | null;
  viewport: import("gpui-kit").Size | null;
}
export type UiEffect =
  | { run: string }
  | { seen: number }
  | { closeOverlay: string }
  | { openOverlay: string; spec: host.OverlaySpec };
export interface Bar {
  shortcuts?: boolean;
  shortcutLabel?: string;
  badge: string | null;
  color?: import("gpui-kit").Color;
  label: string;
  marker?: string | null;
  problem?: string;
}
