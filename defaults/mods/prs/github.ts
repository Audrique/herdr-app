import type {
  Detail,
  FileChange,
  Comment,
  Anchor,
  Draft,
  Check,
  GitHubStack,
  Activity,
  MergePolicy,
} from "../../types/pulls.js";

// Request only card fields so a page stays well below the host output limit
// even when every PR has a long body. GitHub includes drafts in OPEN.
const membership = "stackEntry { position stack { number size baseRefName } }";
const openQuery = `query($owner: String!, $name: String!, $cursor: String) {
  repository(owner: $owner, name: $name) {
    pullRequests(states: [OPEN], first: 100, after: $cursor, orderBy: {field: CREATED_AT, direction: DESC}) {
      nodes {
        number url title author { login } isDraft state updatedAt mergeable mergeStateStatus
        headRepository { nameWithOwner } headRefName headRefOid baseRefName baseRefOid
        changedFiles additions deletions
        ${membership}
      }
      pageInfo { hasNextPage endCursor }
    }
  }
}`;
interface OpenCard extends Detail {
  stackEntry?: { position: number; stack: { number: number; size: number; baseRefName: string } } | null;
}
interface OpenResponse {
  data: {
    repository: {
      pullRequests: {
        nodes: OpenCard[];
        pageInfo: { hasNextPage: boolean; endCursor: string | null };
      };
    };
  };
}

// Explicit null means GitHub verified that a PR isn't in a stack. Keep
// undefined distinct so older or incomplete replies still get a REST read.
function card({ stackEntry, ...pr }: OpenCard): Detail {
  if (stackEntry === null) pr.stack = null;
  else if (stackEntry) {
    const { position, stack } = stackEntry;
    if (
      Number.isSafeInteger(position) &&
      position > 0 &&
      Number.isSafeInteger(stack?.number) &&
      stack.number > 0 &&
      Number.isSafeInteger(stack.size) &&
      stack.size >= position &&
      typeof stack.baseRefName === "string" &&
      stack.baseRefName
    )
      pr.stack = { number: stack.number, size: stack.size, position, base: { ref: stack.baseRefName } };
  }
  return pr;
}

interface PullResponse {
  number: number;
  html_url: string;
  title: string;
  body?: string;
  user?: { login: string };
  draft: boolean;
  merged: boolean;
  mergeable?: boolean | null;
  mergeable_state?: string;
  state: string;
  head: { ref: string; sha: string; repo?: { full_name?: string } };
  base: { ref: string; sha: string };
  changed_files: number;
  additions: number;
  deletions: number;
  updated_at: string;
  stack?: GitHubStack | null;
}

// Keep repository discovery local. Never run gh against an arbitrary host from
// a checkout, or let its default repository change a review's destination.
export function origin(url: string) {
  const match =
    /^(?:https:\/\/github\.com\/|(?:ssh:\/\/)?git@github\.com[:/])([a-z0-9-]+\/[a-z0-9_.-]+?)(?:\.git)?\/?$/i.exec(
      url.trim(),
    );
  if (!match || /\/\.{1,2}$/.test(match[1])) throw new Error("Expected a github.com origin (SSH or HTTPS).");
  return match[1];
}

export const urlFor = (repo: string, number: number) => `https://github.com/${repo}/pull/${number}`;
const activityFields = `
  mergeable mergeStateStatus reviewDecision
  reviews(last: 100) { totalCount nodes { author { login } state body } }
  commits(last: 1) { nodes { commit {
    oid
    statusCheckRollup {
      state
      contexts(first: 100) {
        totalCount
        nodes {
          ... on CheckRun { name status conclusion }
          ... on StatusContext { context state }
        }
      }
    }
  } } }`;

interface PullSnapshot extends Omit<Activity, "reviews" | "statusCheckRollup"> {
  id: string;
  reviews?: { totalCount: number; nodes: Activity["reviews"] };
  commits?: {
    nodes: {
      commit: {
        oid: string;
        statusCheckRollup?: { state: string; contexts: { totalCount: number; nodes: Check[] } } | null;
      };
    }[];
  };
}

export function linkNumber(value: string, repo: string) {
  const input = value.trim();
  const match = /^(?:#?([1-9]\d*)|https:\/\/github\.com\/[^/]+\/[^/]+\/pull\/([1-9]\d*))$/i.exec(input);
  const number = Number(match?.[1] ?? match?.[2]);
  if (!Number.isSafeInteger(number) || (match![2] && input.toLowerCase() !== urlFor(repo, number).toLowerCase()))
    throw new Error(`Enter a PR number or a pull request URL for ${repo}.`);
  return number;
}

function check<P extends { number: number; url: string }>(pr: P, repo: string, number: number) {
  if (
    !Number.isSafeInteger(number) ||
    number < 1 ||
    pr?.number !== number ||
    typeof pr.url !== "string" ||
    pr.url.toLowerCase() !== urlFor(repo, number).toLowerCase()
  )
    throw new Error("GitHub returned a different PR. Check origin.");
  return pr;
}

export async function discover(exec: typeof import("herdr").exec, cwd: string) {
  const remote = await exec("git", ["remote", "get-url", "origin"], { cwd });
  if (remote.code) throw new Error("Open a Git checkout with a GitHub origin.");
  return origin(remote.stdout);
}

export async function discoverCheckout(exec: typeof import("herdr").exec, cwd: string) {
  const repo = await discover(exec, cwd);
  const branch = await exec("git", ["branch", "--show-current"], { cwd });
  return { repo, branch: branch.code ? null : branch.stdout.trim() };
}

export function canConfigureCleanup(policy: MergePolicy) {
  return !policy.archived && policy.permissions?.admin === true && typeof policy.delete_branch_on_merge === "boolean";
}

// gh is run outside the checkout with explicit endpoints. All strings (including
// bodies starting with @) are raw fields, never shell commands or file references.
export function github(exec: typeof import("herdr").exec, repo: string) {
  async function gh<T>(args: string[]): Promise<T> {
    const result = await exec("gh", args);
    if (result.code !== 0) throw new Error(result.stderr.trim().slice(0, 300) || "GitHub request failed.");
    return JSON.parse(result.stdout);
  }
  const api = <T>(path: string, ...args: string[]) =>
    gh<T>(["api", "--hostname", "github.com", path ? `repos/${repo}/${path}` : `repos/${repo}`, ...args]);
  // Use one REST version for stack membership, creation and merge checks.
  const pullApi = <T>(path: string, ...args: string[]) =>
    api<T>(path, "-H", "X-GitHub-Api-Version: 2026-03-10", ...args);
  function verifyRepository(data: MergePolicy) {
    if (
      !Number.isSafeInteger(data?.id) ||
      data.id < 1 ||
      data.full_name?.toLowerCase() !== repo.toLowerCase() ||
      !data.default_branch ||
      typeof data.archived !== "boolean"
    )
      throw new Error("Cannot verify repository settings. Check the GitHub origin and refresh.");
    return data;
  }
  async function policy() {
    return verifyRepository(await pullApi<MergePolicy>(""));
  }
  // This is a separate, explicitly confirmed change to GitHub's repository
  // policy. We never delete refs ourselves, even after a successful merge.
  async function setCleanup(expected: MergePolicy) {
    if (!canConfigureCleanup(verifyRepository(expected)))
      throw new Error("You need repository admin access to configure remote branch cleanup.");
    const current = await policy();
    if (
      !canConfigureCleanup(current) ||
      current.id !== expected.id ||
      current.delete_branch_on_merge !== expected.delete_branch_on_merge
    )
      throw new Error("Repository settings or access changed. Reopen Merge and review them again.");
    const enabled = !expected.delete_branch_on_merge;
    const changed = verifyRepository(
      await pullApi<MergePolicy>("", "--method", "PATCH", "-F", `delete_branch_on_merge=${enabled}`),
    );
    if (changed.id !== current.id || changed.delete_branch_on_merge !== enabled)
      throw new Error("GitHub did not confirm the requested branch cleanup setting.");
    return changed;
  }
  async function queue(branch: string) {
    const [owner, name] = repo.split("/");
    const query = `query($owner: String!, $name: String!, $branch: String!) {
      repository(owner: $owner, name: $name) {
        nameWithOwner mergeQueue(branch: $branch) { id }
      }
    }`;
    const result = await gh<{ data: { repository: { nameWithOwner: string; mergeQueue: { id: string } | null } } }>([
      "api",
      "--hostname",
      "github.com",
      "graphql",
      "-f",
      `query=${query}`,
      "-f",
      `owner=${owner}`,
      "-f",
      `name=${name}`,
      "-f",
      `branch=${branch}`,
    ]);
    const repository = result.data.repository;
    if (repository?.nameWithOwner?.toLowerCase() !== repo.toLowerCase() || repository.mergeQueue === undefined)
      throw new Error("Cannot verify merge queue.");
    return repository.mergeQueue !== null;
  }
  async function openPulls() {
    const [owner, name] = repo.split("/");
    const pulls = new Map<number, Detail>();
    let cursor: string | null = null;
    let query = openQuery;
    for (;;) {
      const args = [
        "api",
        "--hostname",
        "github.com",
        "graphql",
        "-f",
        `query=${query}`,
        "-f",
        `owner=${owner}`,
        "-f",
        `name=${name}`,
      ];
      if (cursor) args.push("-f", `cursor=${cursor}`);
      let response: OpenResponse;
      try {
        response = await gh<OpenResponse>(args);
      } catch (error) {
        // Only retry a missing stack field on the first page. Auth,
        // connection and rate-limit failures belong to the normal error UI.
        if (
          cursor ||
          query !== openQuery ||
          !/Field 'stackEntry' doesn't exist on type 'PullRequest'/i.test(String(error))
        )
          throw error;
        query = openQuery.replace(membership, "");
        continue;
      }
      const { nodes, pageInfo } = response.data.repository.pullRequests;
      for (const pr of nodes) {
        if (pr.state === "OPEN") pulls.set(pr.number, check(card(pr), repo, pr.number));
      }
      if (!pageInfo.hasNextPage) return [...pulls.values()];
      if (!pageInfo.endCursor || pageInfo.endCursor === cursor) throw new Error("Missing GitHub page cursor.");
      cursor = pageInfo.endCursor;
    }
  }
  // REST also supplies native stack membership and merged state.
  async function pull(number: number) {
    if (!Number.isSafeInteger(number) || number < 1) throw new Error("Invalid PR number.");
    const data = await pullApi<PullResponse>(`pulls/${number}`);
    const pr = check({ number: data?.number, url: data?.html_url }, repo, number);
    const mergeable: Detail["mergeable"] =
      data.mergeable === true ? "MERGEABLE" : data.mergeable === false ? "CONFLICTING" : "UNKNOWN";
    return {
      ...pr,
      title: data.title,
      body: data.body,
      author: data.user,
      isDraft: data.draft,
      state: data.merged ? "MERGED" : data.state.toUpperCase(),
      mergeable,
      mergeStateStatus: data.mergeable_state?.toUpperCase(),
      headRepository: { nameWithOwner: data.head.repo?.full_name },
      headRefName: data.head.ref,
      headRefOid: data.head.sha,
      baseRefName: data.base.ref,
      baseRefOid: data.base.sha,
      changedFiles: data.changed_files,
      additions: data.additions,
      deletions: data.deletions,
      updatedAt: data.updated_at,
      stack: data.stack,
    };
  }
  // Some gh versions cannot export baseRefOid from pr view. Ask GitHub
  // for both sides in one snapshot, including the node ID used by reviews.
  // Keep the write preflight independent of optional check permissions.
  async function verify(pr: Detail, activity = false) {
    if (!Number.isSafeInteger(pr.number) || pr.number < 1) throw new Error("Invalid PR number.");
    const [owner, name] = repo.split("/");
    const query = `query HerdrPull($owner: String!, $name: String!, $number: Int!) {
      repository(owner: $owner, name: $name) {
        pullRequest(number: $number) {
          number url id headRefOid baseRefOid
          ${activity ? activityFields : ""}
        }
      }
    }`;
    const result = await gh<{ data: { repository: { pullRequest: PullSnapshot } } }>([
      "api",
      "--hostname",
      "github.com",
      "graphql",
      "-f",
      `query=${query}`,
      "-f",
      `owner=${owner}`,
      "-f",
      `name=${name}`,
      "-F",
      `number=${pr.number}`,
    ]);
    const live = check(result.data.repository.pullRequest, repo, pr.number);
    if (!pr.headRefOid || !pr.baseRefOid || live.headRefOid !== pr.headRefOid || live.baseRefOid !== pr.baseRefOid)
      throw new Error("The diff changed. Refresh and review it again.");
    return live;
  }
  return {
    repo,
    pullApi,
    policy,
    setCleanup,
    queue,
    openPulls,
    pull,
    async activity(pr: Detail): Promise<Activity> {
      // Check rollups may require additional permissions. Keep other
      // review tools usable if this optional request fails.
      const { commits, reviews, ...live } = await verify(pr, true);
      const head = commits?.nodes[0]?.commit;
      if (head && head.oid !== live.headRefOid) throw new Error("The diff changed. Refresh to see checks.");
      const rollup = head?.statusCheckRollup;
      return {
        ...live,
        reviews: reviews?.nodes ?? [],
        reviewCount: reviews?.totalCount,
        statusCheckRollup: rollup?.contexts.nodes ?? [],
        checkCount: rollup?.contexts.totalCount,
        checkState: rollup?.state,
      };
    },
    async files(pr: Detail, page: number) {
      const files = await api<FileChange[]>(`pulls/${pr.number}/files?per_page=100&page=${page}`);
      // A file response doesn't identify its revision. Bracket it with the
      // selected PR snapshot and a fresh read before attaching line numbers.
      await verify(pr);
      return files;
    },
    async conversation(pr: Detail) {
      const general = await api<Comment[]>(`issues/${pr.number}/comments?per_page=100`);
      const inline = await api<Comment[]>(`pulls/${pr.number}/comments?per_page=100`);
      return threads(general, inline);
    },
    async post(pr: Detail, draft: Draft) {
      const { anchor, body } = draft;
      if (!body.trim()) throw new Error("Empty comment.");
      if (anchor) validateAnchor(anchor, pr);
      await verify(pr);
      const args = ["--method", "POST", "-f", `body=${body}`];
      if (!anchor) return api(`issues/${pr.number}/comments`, ...args);
      return api(
        `pulls/${pr.number}/comments`,
        ...args,
        "-f",
        `commit_id=${anchor.head}`,
        "-f",
        `path=${anchor.path}`,
        "-f",
        `side=${anchor.side}`,
        "-F",
        `line=${anchor.line}`,
        ...(anchor.startLine === undefined
          ? []
          : ["-F", `start_line=${anchor.startLine}`, "-f", `start_side=${anchor.side}`]),
      );
    },
    async postReview(pr: Detail, drafts: Draft[], recheck: () => void) {
      if (!drafts.length || drafts.some((draft) => !draft.body.trim())) throw new Error("Empty review comment.");
      const general: string[] = [],
        threads: string[] = [],
        fields: string[] = [];
      const variables = ["$pr: ID!", "$head: GitObjectID!"];
      for (const { body, anchor } of drafts) {
        if (!anchor) {
          general.push(body);
          continue;
        }
        validateAnchor(anchor, pr);
        const { path, line, side, startLine } = anchor;
        // gh groups raw and typed flags separately, so a REST array mixing
        // string fields with numeric lines can pair a body with the wrong line.
        // Keep all user strings in raw variables, never in the query.
        const n = threads.length;
        variables.push(`$path${n}: String!`, `$note${n}: String!`);
        fields.push("-f", `path${n}=${path}`, "-f", `note${n}=${body}`);
        const start = startLine === undefined ? "" : `, startLine: ${startLine}, startSide: ${side}`;
        threads.push(`{path: $path${n}, body: $note${n}, line: ${line}, side: ${side}${start}}`);
      }
      if (general.length) {
        variables.push("$body: String!");
        fields.push("-f", `body=${general.join("\n\n")}`);
      }
      const query = `mutation(${variables.join(", ")}) {
        addPullRequestReview(input: {
          pullRequestId: $pr, commitOID: $head, event: COMMENT
          ${general.length ? "body: $body" : ""}
          ${threads.length ? `threads: [${threads.join(", ")}]` : ""}
        }) { pullRequestReview { id state } }
      }`;
      const { id } = await verify(pr);
      if (!id) throw new Error("Missing GitHub PR identifier.");
      recheck();
      const result = await gh<{
        errors?: unknown[];
        data?: { addPullRequestReview?: { pullRequestReview?: { id: string; state: string } } };
      }>([
        "api",
        "--hostname",
        "github.com",
        "graphql",
        "-f",
        `query=${query}`,
        "-f",
        `pr=${id}`,
        "-f",
        `head=${pr.headRefOid}`,
        ...fields,
      ]);
      const published = result.data?.addPullRequestReview?.pullRequestReview;
      if (result.errors?.length || !published?.id || published.state !== "COMMENTED")
        throw new Error("Could not confirm the published review.");
    },
  };
}

export function matches(anchor: Anchor, pr: Detail) {
  return anchor.head === pr.headRefOid && anchor.base === pr.baseRefOid;
}

function validateAnchor(anchor: Anchor, pr: Detail) {
  if (!matches(anchor, pr)) throw new Error("Draft belongs to an older diff.");
  const { path, line, side, startLine } = anchor;
  if (
    !path ||
    !Number.isSafeInteger(line) ||
    line < 1 ||
    (side !== "LEFT" && side !== "RIGHT") ||
    (startLine !== undefined && (!Number.isSafeInteger(startLine) || startLine < 1 || startLine >= line))
  )
    throw new Error("Invalid comment range.");
}

// REST patches start with a hunk, not file headers. Context uses the new
// side; deleted lines must use the old side, including in later hunks.
export function patchRows(pr: Detail, file: FileChange) {
  let left: number | undefined, right: number;
  return (file.patch || "").split("\n").map((text) => {
    const hunk = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/.exec(text);
    if (hunk) {
      left = Number(hunk[1]);
      right = Number(hunk[2]);
    }
    if (left === undefined || !/^[ +-]/.test(text)) return { text };
    const removed = text[0] === "-";
    const anchor: Anchor = {
      path: file.filename,
      side: removed ? "LEFT" : "RIGHT",
      line: removed ? left : right!,
      head: pr.headRefOid,
      base: pr.baseRefOid,
    };
    const oldLine = text[0] === "+" ? null : left++;
    const newLine = removed ? null : right!++;
    return { text, anchor, oldLine, newLine };
  });
}

// Replies retain the root's location. Orphans on a truncated page are
// readable but never borrow the coordinates of another thread.
export function threads(general: Comment[], inline: Comment[]) {
  const groups = new Map<number, Comment[]>();
  for (const comment of inline) {
    const id = comment.in_reply_to_id ?? comment.id;
    if (!groups.has(id)) groups.set(id, []);
    groups.get(id)!.push(comment);
  }
  return [...general.map((c) => [c]), ...groups.values()].sort((a, b) =>
    a[0].created_at.localeCompare(b[0].created_at),
  );
}

export function lineThreads(groups: Comment[][], anchor: Anchor) {
  return groups.filter(
    ([c]) =>
      !c.in_reply_to_id &&
      c.commit_id === anchor.head &&
      c.path === anchor.path &&
      c.side === anchor.side &&
      c.line === anchor.line,
  );
}

export function checkStatus(check: Check) {
  const state = check.conclusion || check.state || check.status;
  if (state === "SUCCESS") return "Passed";
  if (["SKIPPED", "NEUTRAL"].includes(state!)) return "Skipped";
  if (["FAILURE", "ERROR", "TIMED_OUT", "ACTION_REQUIRED", "CANCELLED", "STARTUP_FAILURE", "STALE"].includes(state!))
    return "Failed";
  return "Pending";
}

// Conflict detection, branch rules and checks are independent. In
// particular, mergeable=true can still mean a blocked or failing PR.
export function mergeStatus(pr: Detail, activity?: Activity | null) {
  const status = (
    label: string,
    reason: string,
    color: "muted" | "ansi1" | "ansi2" | "ansi3" | "ansi5",
    methods: "all" | "queue" | "none" = "none",
  ) => ({ label, reason, color, methods });
  if (pr.state === "MERGED") return status("Merged", "Already merged", "ansi5");
  if (pr.state === "CLOSED") return status("Closed", "Closed without merging", "ansi1");
  const state = pr.mergeStateStatus;
  if (pr.isDraft || state === "DRAFT") return status("Draft", "Mark this PR ready for review on GitHub.", "muted");
  if (pr.mergeable === "CONFLICTING" || state === "DIRTY")
    return status("Conflicts", "Resolve merge conflicts and refresh.", "ansi1");
  if (pr.mergeable !== "MERGEABLE")
    return status("Checking", "GitHub has not confirmed mergeability. Refresh to check again.", "muted");
  if (state === "BEHIND")
    return status("Behind", "Update the branch or use the merge queue if available.", "ansi3", "queue");
  if (state === "BLOCKED")
    return status(
      "Blocked",
      "Branch rules block direct merging. Check reviews, checks and queue requirements.",
      "ansi3",
      "queue",
    );
  if (activity?.reviewDecision === "CHANGES_REQUESTED")
    return status("Changes requested", "A reviewer requested changes.", "ansi3", "all");
  if (activity?.reviewDecision === "REVIEW_REQUIRED")
    return status("Review required", "GitHub requires a review.", "ansi3", "queue");
  const checks = activity?.statusCheckRollup?.map(checkStatus);
  if (checks?.includes("Failed") || activity?.checkState === "ERROR" || activity?.checkState === "FAILURE")
    return status("Checks failed", "Review failed checks before merging.", "ansi1", "all");
  if (checks?.includes("Pending") || activity?.checkState === "PENDING" || activity?.checkState === "EXPECTED")
    return status("Checks pending", "Some checks are still running.", "ansi3", "all");
  if (state === "UNSTABLE") return status("Check status", "Some checks are pending or failing.", "ansi3", "all");
  if (state === "HAS_HOOKS") return status("Hooks", "Server hooks can still prevent merging.", "ansi3", "all");
  if (state === "CLEAN")
    return status("Mergeable", "No conflicts or reported blockers. GitHub enforces permissions.", "ansi2", "all");
  return status("No conflicts", "GitHub has not confirmed all merge requirements.", "muted", "all");
}
