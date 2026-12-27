// Private data exchanged by the two utility panels and the background runner.
import type { ExecResult, notify } from "herdr";

export interface RuleFiles {
  appHome(): string;
  readTextFile(path: string): Promise<string | null>;
  writeTextFile(path: string, text: string, expected: string | null): Promise<void | null>;
}

export interface ArchiveHost {
  appHome(): string;
  exec(program: string, args: Array<string>, options?: { cwd?: string }): Promise<ExecResult>;
}

export interface Host extends RuleFiles, ArchiveHost {
  shared(key: "layout"): string | null;
  machines(): Array<{ name: string | null; layout: string }>;
  spaces(): Array<{ id: string; machine?: string | null }>;
  terminals(): Array<LocalTerminal>;
  notify(notice: Parameters<typeof notify>[0]): void;
  hc(args: Array<string>): Promise<ExecResult>;
}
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
