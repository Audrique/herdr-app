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
      choices: { value: string; label: string }[];
    }
  >;
  name?: string;
  title?: string;
  active?: string;
  min?: number;
  max?: number;
  hidden?: boolean;
  traffic_lights?: number[];
  font_size?: number;
  background?: Color | { image: string; fit: string };
  cloned_from?: { name: string };
  children?: LayoutNode[];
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
  enabled: boolean;
  field: string | null;
  utilityInput?: string | null;
  resize?: string | null;
  inert?: { problem: string; fix: string } | null;
  sequence?: { keys: string[]; group: string | null } | null;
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
  "nix-whistle.spaces": string[];
  keynav: { v: number; active: string | null };
  "nix-whistle.projects": Project[];
  "nix-whistle.project": string;
  "nix-whistle.space-groups": { path: string | null; sessions: string[] }[];
  "nix-whistle.folded-projects": string[];
  "nix-whistle.selected-agent": string;
  "nix-whistle.selected-agent-row": string;
  "nix-whistle.selected-utility": string;
  "nix-whistle.agent-rows": boolean;
  "nix-whistle.space-hover": string;
  "nix-whistle.tab-hover": string;
  "workspace.panels": string[];
  "agents.sort": string;
  "new-menu.agents": Record<string, Awaited<ReturnType<typeof import("herdr").knownAgents>>>;
  "space.colors": Record<string, string>;
  "sidebar.width": number;
  "herd.enabled": boolean;
  "herd.discoveryDismissed": boolean;
  "win98.start": string;
  "win98.menus": { id: string; parents: string[] }[];
  "win98.menu.owner": string;
  "win98.clippy": "on" | "off";
  "win98.welcome": "on" | "off";
  "win98.run": string[];
  "win98.desktop": Color | "clouds";
  "win98.apps": Record<string, "open" | "min">;
  "win98.mines": Partial<import("./mods/win98/mines.js").Options>;
  "win98.mines.req": { cmd: string; t: number };
  "win98.sol.req": { cmd: string; t: number };
  "win98.mute": boolean;
  "win98.scale": number;
  "win98.sol.draw": number;
  "win98.sol.scoring": boolean;
  "win98.sol.deck": number;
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
  theme_dark: string;
  theme_light: string;
  dark: boolean;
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
  function themes(): { name: string; light: boolean; colors: Theme }[];
  function settings(): Preferences;
  function layout(): LayoutNode;
  function terminals(): Terminal[];
  function shared<K extends keyof Shared>(key: K): Shared[K] | null;

  // Registered in the frame module only (src/mods.rs).
  function unavailableLayoutOptions(): Record<string, { active: string; blocked?: Record<string, string[]> }>;
}

export type Click = (event: import("gpui-kit").ClickEvent, cx: import("gpui-kit").Context) => void;
export type ReleaseNote = NonNullable<ReturnType<typeof import("herdr").updates>["notes"]>[number];
