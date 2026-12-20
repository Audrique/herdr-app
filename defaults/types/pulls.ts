export interface Pull {
  number: number;
  title: string;
  author?: { login: string };
  isDraft: boolean;
  headRefName: string;
  baseRefName: string;
  headRepository?: { nameWithOwner?: string };
  url: string;
}

export interface Detail extends Pull {
  state: string;
  body?: string;
  headRefOid: string;
  baseRefOid: string;
  changedFiles: number;
  additions: number;
  deletions: number;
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
  line: number;
  side: "LEFT" | "RIGHT";
}
export interface Draft {
  id: string;
  body: string;
  anchor?: Anchor | null;
}
export interface Tracking {
  reason?: "Branch" | "Reported" | "Pinned" | "Hidden";
  drafts?: Draft[];
}
