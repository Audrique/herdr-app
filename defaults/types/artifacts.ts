// Private protocol between the scheduled task owner and its local file helper.
export type Measure = { label: string; value: number; unit: string; target?: number };
export type Evidence = string | { columns: Array<string>; rows: Array<Array<string>> };
export interface BriefSummary {
  path: string;
  taskId: string;
  task: string;
  id: string;
  time: number;
  title: string;
  conclusion: string;
}
export interface Brief extends BriefSummary {
  context: string;
  change: string;
  evidence: Evidence;
  next: string;
  previous?: string;
  metric?: Measure;
  comparison?: number;
}
export interface ArchivePage {
  root: string;
  items: Array<BriefSummary>;
  total: number;
  pageSize: number;
  offset: number;
  skipped: number;
}
export type RunInfo = { taskId: string; task: string; id: string; started: number };
export type Plan = { root: string; run: RunInfo; previous?: { id: string; path: string } };
export type Request =
  | { action: "list"; taskId?: string; offset: number }
  | { action: "read"; path: string }
  | { action: "prepare"; run: RunInfo };
export type Launch = { prefix: Array<string>; instructions: string };
