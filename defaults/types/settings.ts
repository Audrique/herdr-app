// State that the settings pages share through the Settings view.
import type { Task } from "gpui-kit";
import type { InputState } from "gpui-base";

export type Section = "alerts" | "machines";

// The editor changes only these fields and preserves other declarative settings.
export interface PersonalSettings {
  notifications?: string;
  sounds?: { blocked?: string; done?: string; enabled?: boolean };
  wsl?: string;
}

export type Edit = (settings: PersonalSettings) => void;
export type SaveError = { title: string; body?: string };

export interface Machine {
  name: string;
  key?: string;
  version?: string;
  state: string;
  why?: string;
  via?: boolean;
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
  | (Partial<HerdDetails> & { error: { message: string; kind: string } });

interface HerdDetails {
  joined?: boolean;
  admin?: boolean;
  equivocated?: boolean;
  sync_state: string;
  relay_state: string;
  members: Array<Member>;
  relays?: Array<string>;
  mode?: string;
  own_name?: string;
}

export interface SettingsState {
  person: PersonalSettings;
  stack: Array<Pick<Member, "key" | "name">>;
  section: Section | null;
  picking: "wsl" | null;
  active?: boolean;
  settingsRevision?: number;
  settingsErrors?: Record<string, string>;
  readError?: string | null;
  broken?: boolean;
  pendingSave?: Promise<SaveError | null> | null;
  machineList: Array<Machine> | null;
  machineBusy: Record<string, string>;
  machineResults: Record<string, { message: string; ok: boolean }>;
  machineError?: string | null;
  machineNotice?: string;
  machineLoad?: Promise<void> | null;
  machinePoll?: Task | null;
  machineEdit?: { machine: string; name: string; action: string } | null;
  wslAt: number;
  wslDistros: Array<string>;
  wslListError?: string | null;
  renameInput: InputState;
  copyReset?: Task | null;
  copied?: string | null;
  herd?: HerdStatus | null;
  herdBusy?: boolean;
  herdErrors?: Record<string, string>;
  herdConfirm?: string | null;
}
