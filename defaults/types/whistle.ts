// Private data exchanged between the managed Whistle anchor and its pure router.
// All runtime imports must stay local to each installed mod.
import type { Json, JsonObject } from "../shared/json.js";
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
import type { Size, Color } from "gpui-kit";
import type { hints, config } from "../addons/nix-whistle/facts.js";
import type { ClientFile, ClientKeys } from "../addons/nix-whistle/bindings.js";
import type { LayoutNode, WhistleState, Shared } from "../frontend.js";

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
  | "whistle.copies"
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
        props:
          | { sessions: NonNullable<Model["visual"]>; selection?: never }
          | { selection: NonNullable<Model["visual"]>; sessions?: never };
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
export interface Problem {
  source: string;
  detail: string;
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
export interface Notice {
  kind: string;
  text: string;
  [detail: string]: Json | undefined;
}
export interface WhistleEvent extends Notice {
  seq: number;
  groups: Array<string>;
}
export interface Filter {
  groups?: Array<string>;
  kinds?: Array<string>;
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

export interface Model {
  mode: "type" | "whistle";
  resize: { kind: string; id: string; px: number; tab?: string } | null;
  visual?: WhistleState["visual"];
  field: string | null;
  utilityInput?: string | null;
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
export interface ShortcutGroup {
  title: string;
  here?: boolean;
  rows: Array<{ shortcut: string; label: string }>;
}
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
    nativeStrokes?: Array<string>;
  };
  commands: Commands;
  modMappings: Record<string, { v: number; map: JsonObject }>;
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

export type Hints = NonNullable<ReturnType<typeof hints>>;
export type HintItem = Hints["items"][number];
export type PublicConfig = ReturnType<typeof config>;
export type EventFilter = Filter | ((event: WhistleEvent) => boolean);
export type PublicChange = Extract<Publication, { setShared: "whistle.hints" | "whistle.events" | "whistle.config" }>;
export interface Published {
  whistle: WhistleState | null;
  hints: (Hints & { v: number }) | null;
  config: (PublicConfig & { v: number }) | null;
  events: { v: number; events: Array<WhistleEvent> } | null;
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
  size: Size | null;
  viewport: Size | null;
}
export type UiEffect =
  | { run: string }
  | { seen: number }
  | { closeOverlay: string }
  | { openOverlay: string; spec: OverlaySpec };
export interface Bar {
  shortcuts?: boolean;
  shortcutLabel?: string;
  badge: string | null;
  color?: Color;
  label: string;
  marker?: string | null;
  problem?: string;
}
