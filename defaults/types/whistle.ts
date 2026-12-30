// Values exchanged between independently installed views.
import type { Color } from "gpui-kit";
import type { desktopActions } from "../shared/whistle/keys.js";
import type { VisualSelection } from "../shared/input/visual-lines.js";
import type { Json, JsonObject } from "../shared/json.js";

export type ReviewKeys = Record<
  | "move"
  | "pan"
  | "type"
  | "pick"
  | "cancel"
  | "regions"
  | "stackAction"
  | "refresh"
  | "visual"
  | "skip"
  | "close"
  | "previous"
  | "next"
  | "before"
  | "after"
  | "files"
  | "review"
  | "merge"
  | "comment"
  | "back",
  string
>;

export interface WhistleState {
  v: number;
  mode: "whistle" | "type";
  sticky?: boolean;
  shortcuts?: boolean;
  shortcutLabel?: string;
  utilityShortcuts?: Record<string, string>;
  desktop?: Record<keyof typeof desktopActions, string> & {
    dialog: Record<string, Array<string>>;
    browser: Record<string, Array<string>>;
    cancel: string;
    submit: string;
    entryKeys: Array<string>;
  };
  welcome?: Record<"move" | "pan" | "pick" | "type" | "picker" | "fold" | "expand", string>;
  spaceHint?: string;
  navigation?: ReviewKeys &
    Record<"resize" | "resizePane" | "resizeSidebar" | "panes" | "left" | "right" | "end" | "create" | "edit", string>;
  enabled: boolean;
  field: string | null;
  fieldLabel?: string;
  utilityInput?: string | null;
  fullscreen?: { kind: "pane"; id: string; tab: string } | { kind: "utility"; id: string; space: string | null };
  fullscreenKey?: string;
  resize?: string | null;
  visual?: VisualSelection<"session" | "agent" | "tab" | "pane">;
  paneOutlines?: Record<string, Color>;
  inert?: { problem: string; fix: string } | null;
  sequence?: { keys: Array<string>; group: string | null } | null;
  pane?: string | null;
  onTerminal: boolean;
}

export interface KeynavEntry {
  v?: number;
  label?: string;
  keys?: Record<string, string>;
  active?: string | null;
  after?: string;
  at?: number;
}
export interface ShortcutGroup {
  title: string;
  here?: boolean;
  rows: Array<{ shortcut: string; label: string }>;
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
export interface Problem {
  source: string;
  detail: string;
}

export type ModMappings = Record<string, { v: number; map: JsonObject }>;
export interface HintItem {
  key: string;
  label: string;
  group: boolean;
}
interface Hints {
  keys: string;
  title?: string;
  items: Array<HintItem>;
  exit: string | null;
}
export interface PublicConfig {
  problems: Array<Problem>;
  mods: Array<{ name: string; on: boolean; problems: Array<string> }>;
  conflicts: Array<{
    keys: string;
    seq: Array<string>;
    mods: Array<string>;
    own: string | null;
    text: string;
    keep: Array<{ mod: string; value: Json | undefined }>;
  }>;
  overrides: Array<{ keys: string; seq: Array<string>; by: string; over: Array<string>; text: string }>;
}
export type EventFilter = Filter | ((event: WhistleEvent) => boolean);
export interface Published {
  whistle: WhistleState | null;
  hints: (Hints & { v: number }) | null;
  config: (PublicConfig & { v: number }) | null;
  events: { v: number; events: Array<WhistleEvent> } | null;
}
export interface Bar {
  shortcuts?: boolean;
  shortcutLabel?: string;
  badge: string | null;
  color?: Color;
  label: string;
  marker?: string | null;
  problem?: string;
}
