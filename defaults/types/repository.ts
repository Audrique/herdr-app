import type { Task } from "gpui-kit";
import type { ExecResult, FolderWatch } from "herdr";

// Files and Changes share a single git status scan for a checkout.
export interface Scan {
  task: Task;
  started?: number;
  status?: ExecResult;
  error?: unknown;
  pollAt?: number;
  watchAt?: number;
}

export interface ScanRequest {
  after: number;
  visiting: boolean;
  urgent?: boolean;
  allowInactive: boolean;
}

export interface Watch {
  root: string;
  pending?: FolderWatch | null;
}

export interface Visit {
  key: string;
  on: string | null;
  dirtyAt: number;
  watch?: Watch | null;
  catchUp?: boolean;
  pollAt?: number;
  watchAt?: number;
  lastStatus?: number;
}
