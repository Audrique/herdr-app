// Private data exchanged by the shipped views. Keep the public host API in
// herdr.d.ts and the generated gpui-kit declarations as the source of truth.
import type { TerminalSelectionState } from "herdr";
import type { Color, Point } from "gpui-kit";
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
    props?: Record<string, unknown> & { part?: string; selectionField?: string };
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
  desktop?: ReturnType<typeof import("./addons/nix-whistle/guide.js").desktopKeys>;
  welcome?: ReturnType<typeof import("./addons/nix-whistle/guide.js").welcomeKeys>;
  spaceHint?: string;
  navigation?: ReturnType<typeof import("./addons/nix-whistle/guide.js").navigationKeys>;
  enabled: boolean;
  field: string | null;
  utilityInput?: string | null;
  resize?: string | null;
  visual?: import("./shared/visual-lines.js").VisualSelection<"session" | "agent" | "tab" | "pane">;
  paneOutlines?: Record<string, Color>;
  inert?: { problem: string; fix: string } | null;
  sequence?: { keys: Array<string>; group: string | null } | null;
  pane?: string | null;
  onTerminal: boolean;
}

export interface Shared {
  layout: string;
  whistle: WhistleState;
  "whistle.hints": import("./types/whistle.js").Published["hints"];
  "whistle.events": import("./types/whistle.js").Published["events"];
  "whistle.config": import("./types/whistle.js").Published["config"];
  "whistle-ui.seen": number;
  [key: `nix-whistle-ui.overlay:${string}`]: string;
  [key: `keynav.field:${string}`]: import("./types/whistle.js").KeynavEntry;
  [key: `keynav.request:${string}`]: import("./types/whistle.js").KeynavEntry;
  "whistle.subscribers": import("./types/whistle.js").Subscriptions;
  "whistle.copies": Record<string, string>;
  "whistle.mappings": import("./types/whistle.js").World["modMappings"];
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
  "new-menu.agents": Record<string, Awaited<ReturnType<typeof import("herdr").knownAgents>>>;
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
  program: import("herdr").Program;
  template: string;
  status: import("herdr").Status | "error";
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
  interface ElementBounds extends Point {}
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

export type Click = (event: import("gpui-kit").ClickEvent, cx: import("gpui-kit").Context) => void;
