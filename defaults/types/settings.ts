// State that the settings pages share through the Settings view.
import type { Context, Task } from "gpui-kit";
import type { InputState, ScrollHandle } from "gpui-base";

export type Section = "look" | "keyboard" | "machines" | "alerts" | "updates" | "privacy";
export type Font = "font" | "ui_font";

export interface PersonalSettings {
  appearance?: string;
  option_as_alt?: string;
  notifications?: string;
  sounds?: { blocked?: string; done?: string; enabled?: boolean };
  browser_use_chrome?: boolean;
  telemetry?: boolean;
  updates?: string;
  wsl?: string;
  layouts?: Record<string, Record<string, boolean | string>>;
  font?: string;
  ui_font?: string;
  font_size?: number;
  font_weight?: number;
  terminal_line_height?: number;
  terminal_cell_width?: number;
  terminal_scroll_speed?: number;
}

export type Edit = (settings: PersonalSettings) => void;
export type SaveError = { title: string; body?: string };

export interface Machine {
  name: string;
  key: string;
  version?: string;
  state: string;
  why?: string;
  via?: string;
  session?: string;
  target: string;
  host?: string;
  logout_linger_user?: string;
  shadows_network?: string;
  temporary?: boolean;
  network?: boolean;
  keeps_running_after_logout?: boolean;
}

export interface Member {
  key: string;
  name: string;
  admin: boolean;
  inbound: string;
  outbound: string;
  expires_at?: number;
  core_id?: string;
  fingerprint?: string;
  blocked?: boolean;
  is_self?: boolean;
}

export type HerdStatus =
  | (HerdDetails & { error?: never })
  | (Partial<HerdDetails> & { error: Error & { kind: string } });

interface HerdDetails {
  joined?: boolean;
  admin?: boolean;
  equivocated?: boolean;
  sync_state: string;
  relay_state: string;
  members: Member[];
  relays?: string[];
  mode?: string;
  own_name?: string;
}

export interface SettingsState {
  person: PersonalSettings;
  stack: Pick<Member, "key" | "name">[];
  section: Section | null;
  picking: Font | "wsl" | null;
  active?: boolean;
  showData?: boolean;
  settingsRevision?: number;
  settingsErrors?: Record<string, string>;
  readError?: string | null;
  broken?: boolean;
  pendingSave?: Promise<SaveError | null> | null;
  filter: string;
  previews: Record<string, string>;
  previewsOf: string;
  layoutTitles: Record<string, string>;
  fontInput: InputState;
  fontAt: number;
  fontScroll: ScrollHandle;
  fontKey?: (key: string, cx: Context) => void;
  machineList: Machine[] | null;
  machineBusy: Record<string, string>;
  machineResults: Record<string, { message: string; ok: boolean }>;
  machineError?: string | null;
  machineNotice?: string;
  machineLoad?: Promise<void> | null;
  machinePoll?: Task | null;
  machineEdit?: { machine: string; name: string; action: string } | null;
  wslAt: number;
  wslDistros: string[];
  wslListError?: string | null;
  renameInput: InputState;
  copyReset?: Task | null;
  copied?: string | null;
  herd?: HerdStatus | null;
  herdBusy?: boolean;
  herdErrors?: Record<string, string>;
  herdConfirm?: string | null;
  updateCheck?: Task | null;
  asked?: number | null;
}
