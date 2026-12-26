export type Section = "alerts" | "machines";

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
