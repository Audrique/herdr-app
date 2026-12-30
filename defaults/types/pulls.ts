import type { Context } from "gpui-kit";

export interface Pull {
  number: number;
  title: string;
  author?: { login: string };
  isDraft: boolean;
  headRefName: string;
  baseRefName: string;
  headRepository?: { nameWithOwner?: string } | null;
  url: string;
}

export interface Detail extends Pull {
  stackBehind?: boolean;
  mergeable?: "MERGEABLE" | "CONFLICTING" | "UNKNOWN";
  mergeStateStatus?: string;
  createdAt?: string;
  updatedAt?: string;
  stack?: GitHubStack | null;
  state: string;
  body?: string;
  headRefOid: string;
  baseRefOid: string;
  changedFiles: number;
  comments?: number;
  additions: number;
  deletions: number;
}

export interface MergeMessage {
  title: string;
  body: string;
}

/** GitHub repository settings. Some fields are omitted for read-only users. */
export interface MergePolicy {
  id: number;
  full_name: string;
  default_branch: string;
  archived: boolean;
  permissions?: { push?: boolean };
  allow_merge_commit?: boolean;
  allow_squash_merge?: boolean;
  allow_rebase_merge?: boolean;
}

export interface FileChange {
  filename: string;
  previous_filename?: string;
  status: string;
  patch?: string;
  additions: number;
  deletions: number;
}
export interface Comment {
  id: number;
  in_reply_to_id?: number;
  commit_id?: string;
  side?: string;
  user?: { login: string };
  created_at: string;
  path?: string;
  line?: number;
  body: string;
}
export interface Anchor {
  head: string;
  base: string;
  path: string;
  /** Inclusive first line of a same-side range. Absent for single lines. */
  startLine?: number;
  line: number;
  side: "LEFT" | "RIGHT";
}
export interface Draft {
  id: string;
  body: string;
  anchor?: Anchor | null;
}
export interface Tracking {
  reason?: "Branch" | "Checkout" | "Reported" | "Pinned" | "Hidden";
  drafts?: Array<Draft>;
}

export interface GitHubStack {
  number: number;
  size: number;
  position: number;
  base: { ref: string };
}
export interface Layer {
  pr: Detail;
  position: number;
}
export interface Stack {
  key: string;
  number: number | null;
  size: number;
  /** Proposed layers above a real GitHub stack, included in preview size. */
  proposed?: number;
  base: string;
  layers: Array<Layer & { above: boolean; below: boolean }>;
}
/** Stable GitHub node identity is independent of page and display order. */
export interface Post {
  id: string;
  author?: { login: string };
  createdAt: string;
  review?: string;
  body: string;
}

export interface Timeline {
  items: Array<Post>;
  before?: string;
}

export interface Check {
  id?: string;
  name?: string;
  context?: string;
  conclusion?: string;
  state?: string;
  status?: string;
}
export interface Activity {
  firstParentOid?: string;
  mergeable?: Detail["mergeable"];
  mergeStateStatus?: string;
  number: number;
  url: string;
  headRefOid: string;
  baseRefOid: string;
  reviewDecision?: string;
  statusCheckRollup?: Array<Check>;
  checkCount?: number;
  checkState?: string;
}
export interface PullRow {
  activity?: Activity | null;
  post?: Post;
  markdown?: string;
  commitField?: keyof MergeMessage;
  owner?: string;
  mapLabel?: string;
  thread?: string;
  primary?: boolean;
  preferred?: boolean;
  map?: boolean;
  mapHeader?: { ready: boolean; message: string };
  mergeCount?: number;
  proposed?: boolean;
  count?: number;
  id?: string;
  title?: string;
  subtitle?: string | null;
  tag?: string | null;
  action?: ((cx: Context) => void) | null;
  text?: string;
  heading?: string;
  pr?: Detail;
  number?: number;
  file?: FileChange;
  status?: "Passed" | "Skipped" | "Failed" | "Pending";
  compact?: boolean;
  summary?: string;
  reply?: boolean;
  code?: string;
  anchor?: Anchor;
  line?: Anchor;
  threads?: Array<Array<Comment>>;
  additions?: number;
  deletions?: number;
  oldLine?: number | null;
  newLine?: number | null;
  tabs?: boolean;
  banner?: Stack;
  collapsed?: boolean;
  current?: boolean;
  position?: number;
  above?: boolean;
  below?: boolean;
  trunk?: string;
}
