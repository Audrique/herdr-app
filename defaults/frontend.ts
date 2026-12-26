// Private data exchanged by the shipped views. Keep the public host API in
// herdr.d.ts and the generated gpui-kit declarations as the source of truth.
import type { JsonObject } from "./shared/json.js";
import type { TerminalSelectionState, Program, Status, knownAgents } from "herdr";
import type { Color, Point, ClickEvent, Context } from "gpui-kit";
import type { desktopKeys, navigationKeys, welcomeKeys } from "./addons/nix-whistle/guide.js";
import type { Published, KeynavEntry, Subscriptions, World } from "./types/whistle.js";
import type { VisualSelection } from "./shared/visual-lines.js";
import type { Project } from "./shared/projects.js";

export type Theme = Record<string, Color>;

export interface LayoutNode {
  id: string;
  type: string;
  options?: Record<
    string,
    {
      kind: string;
      label: string;
      description?: string;
      default: boolean | string;
      choices: Array<{ value: string; label: string }>;
    }
  >;
  name?: string;
  title?: string;
  active?: string;
  min?: number;
  max?: number;
  hidden?: boolean;
  traffic_lights?: Array<number>;
  font_size?: number;
  background?: Color | { image: string; fit: string };
  children?: Array<LayoutNode>;
  size?: { px?: number; weight?: number };
  content?: {
    mod?: string;
    tab?: string;
    props?: JsonObject & { part?: string; selectionField?: string };
    pane?: {
      header?: { position?: string; height?: number };
      border?: { width: number; color?: Color };
      focus?: { width: number; color: Color };
      selection_outline?: { type?: Color; whistle?: Color; whistle_anchor?: string; resize?: Color };
    };
  };
}

export interface WhistleState {
  v: number;
  mode: "whistle" | "type";
  sticky?: boolean;
  shortcuts?: boolean;
  shortcutLabel?: string;
  utilityShortcuts?: Record<string, string>;
  desktop?: ReturnType<typeof desktopKeys>;
  welcome?: ReturnType<typeof welcomeKeys>;
  spaceHint?: string;
  navigation?: ReturnType<typeof navigationKeys>;
  enabled: boolean;
  field: string | null;
  utilityInput?: string | null;
  resize?: string | null;
  visual?: VisualSelection<"session" | "agent" | "tab" | "pane">;
  paneOutlines?: Record<string, Color>;
  inert?: { problem: string; fix: string } | null;
  sequence?: { keys: Array<string>; group: string | null } | null;
  pane?: string | null;
  onTerminal: boolean;
}

export interface Shared {
  layout: string;
  whistle: WhistleState;
  "whistle.hints": Published["hints"];
  "whistle.events": Published["events"];
  "whistle.config": Published["config"];
  "whistle-ui.seen": number;
  [key: `nix-whistle-ui.overlay:${string}`]: string;
  [key: `keynav.field:${string}`]: KeynavEntry;
  [key: `keynav.request:${string}`]: KeynavEntry;
  "whistle.subscribers": Subscriptions;
  "whistle.copies": Record<string, string>;
  "whistle.mappings": World["modMappings"];
  "nix-whistle.spaces": Array<string>;
  "prs.session-colors": Record<string, "ansi2" | "muted" | "ansi1" | "ansi5">;
  "nix-whistle.pr-view": {
    page: string;
    lines: number;
    pulls?: number;
    action?: "merge" | "extend" | "create" | "batches" | "methods" | "confirm" | "progress" | "result";
    hunks?: boolean;
    row?: "back" | "heading" | "thread" | "tabs" | "file";
  };
  keynav: { v: number; active: string | null };
  "nix-whistle.projects": Array<Project>;
  "nix-whistle.project": string;
  "nix-whistle.space-groups": Array<{ path: string | null; sessions: Array<string> }>;
  "nix-whistle.folded-projects": Array<string>;
  "nix-whistle.selected-agent": string;
  "nix-whistle.selected-agent-row": string;
  "nix-whistle.selected-utility": string;
  "nix-whistle.agent-rows": boolean;
  "nix-whistle.visible-agents": Array<string>;
  "nix-whistle.space-hover": string;
  "nix-whistle.tab-hover": string;
  "agents.sort": string;
  "new-menu.agents": Record<string, Awaited<ReturnType<typeof knownAgents>>>;
  "sidebar.width": number;
  "herd.enabled": boolean;
  "herd.discoveryDismissed": boolean;
}

export interface Terminal extends TerminalSelectionState {
  address: string;
  name: string;
  state: string;
  parent?: string | null;
  labels?: Record<string, string>;
  program: Program;
  template: string;
  status: Status | "error";
}

export interface Preferences {
  zoom: number;
  sounds?: { enabled?: boolean };
  font_size: number;
  font_family: string;
  font_weight: number;
  font_weight_bold: number;
  ui_font_family: string;
  wsl?: string | null;
  terminal_line_height: number;
  terminal_cell_width: number;
  terminal_scroll_speed: number;
}

// The generated ElementBounds declaration extends a qualified import,
// which TypeScript doesn't treat as a base interface.
declare module "gpui-shell" {
  interface ElementBounds {
    x: Point["x"];
    y: Point["y"];
  }
}

declare module "herdr" {
  // Top-aligned popups also accept a vertical offset (src/window.rs).
  function openOverlay(spec: Omit<OverlaySpec, "at"> & { at: "top"; offset: number }): string;
  function theme(): Theme;
  function settings(): Preferences;
  function layout(): LayoutNode;
  function terminals(): Array<Terminal>;
  function shared<K extends keyof Shared>(key: K): Shared[K] | null;
}

export type Click = (event: ClickEvent, cx: Context) => void;
