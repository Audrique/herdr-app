// Private data exchanged by the two utility panels and the background runner.
export type Host = typeof import("herdr");
export type Calendar = { start: string; time: string } & (
  | { kind: "days"; every: number }
  | { kind: "weekly"; days: Array<number> }
  | { kind: "once" }
);
export interface Branch {
  kind: "pr";
  space: string;
  repo: string;
  branch: string;
}
export type Trigger = Calendar | Branch;
export type Agent = "codex" | "pi" | "claude" | "custom";
export interface Fields {
  name: string;
  prompt: string;
  cwd: string;
  agent: Agent;
  command: string;
  model: string;
  effort: string;
  stop: string;
  trigger: Trigger;
}
export interface Run {
  id: string;
  started: number;
  reason: string;
}
export interface Entry extends Run {
  status: string;
  address?: string;
}
export interface Rule extends Fields {
  id: string;
  revision: string;
  enabled: boolean;
  since: number;
  last?: number | null;
  active?: Run | null;
  error?: string | null;
  history: Array<Entry>;
}
export interface LocalTerminal {
  address: string;
  name: string;
  state: string;
  labels?: Record<string, string>;
  exit_code?: number;
  reason?: string;
}
