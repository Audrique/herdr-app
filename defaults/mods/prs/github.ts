import type { ExecResult } from "herdr";
import type { Json } from "../../shared/json.js";
import type { Detail, FileChange, Comment, Anchor, Draft, Check, Activity } from "../../types/pulls.js";
import { parseJson } from "./json.js";
import {
  activityOf,
  checkedQueue,
  commentsOf,
  confirmReview,
  detail,
  filesOf,
  object,
  openPage,
  policyOf,
  snapshot,
} from "./responses.js";
import { urlFor } from "./checkout.js";

type Execute = (command: string, args: Array<string>) => Promise<ExecResult>;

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

export function linkNumber(value: string, repo: string) {
  const input = value.trim();
  const match = /^(?:#?([1-9]\d*)|https:\/\/github\.com\/[^/]+\/[^/]+\/pull\/([1-9]\d*))$/i.exec(input);
  const number = Number(match?.[1] ?? match?.[2]);
  if (!Number.isSafeInteger(number) || (match?.[2] && input.toLowerCase() !== urlFor(repo, number).toLowerCase())) {
    throw new Error(`Enter a PR number or a pull request URL for ${repo}.`);
  }
  return number;
}

// gh is run outside the checkout with explicit endpoints. All strings (including
// bodies starting with @) are raw fields, never shell commands or file references.
export function github(exec: Execute, repo: string) {
  async function gh(args: Array<string>) {
    const result = await exec("gh", args);
    if (result.code !== 0) {
      throw new Error(result.stderr.trim().slice(0, 300) || "GitHub request failed.");
    }
    return parseJson(result.stdout);
  }
  const api = (path: string, ...args: Array<string>) =>
    gh(["api", "--hostname", "github.com", path ? `repos/${repo}/${path}` : `repos/${repo}`, ...args]);
  // Use one REST version for stack membership, creation and merge checks.
  const pullApi = async (path: string, ...args: Array<string>) =>
    object(await api(path, "-H", "X-GitHub-Api-Version: 2026-03-10", ...args));

  async function policy() {
    return policyOf(await pullApi(""), repo);
  }

  async function queue(branch: string) {
    const [owner, name] = repo.split("/");
    const query = `query($owner: String!, $name: String!, $branch: String!) {
      repository(owner: $owner, name: $name) {
        nameWithOwner mergeQueue(branch: $branch) { id }
      }
    }`;
    const result = await gh([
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
    return checkedQueue(result, repo);
  }

  async function openPulls() {
    const [owner, name] = repo.split("/");
    const pulls = new Map<number, Detail>();
    const seen = new Set<string>();
    let cursor: string | undefined;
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
      if (cursor) {
        args.push("-f", `cursor=${cursor}`);
      }
      let response: Json;
      try {
        response = await gh(args);
      } catch (error) {
        // Only retry a missing stack field on the first page. Auth,
        // connection and rate-limit failures belong to the normal error UI.
        if (
          cursor ||
          query !== openQuery ||
          !/Field 'stackEntry' doesn't exist on type 'PullRequest'/i.test(String(error))
        ) {
          throw error;
        }
        query = openQuery.replace(membership, "");
        continue;
      }
      const page = openPage(response, repo);
      for (const pr of page.pulls) {
        pulls.set(pr.number, pr);
      }
      if (!page.next) {
        return [...pulls.values()];
      }
      if (seen.has(page.next)) {
        throw new Error("Missing GitHub page cursor.");
      }
      seen.add(page.next);
      cursor = page.next;
    }
  }
  // REST also supplies native stack membership and merged state.
  async function pull(number: number) {
    if (!Number.isSafeInteger(number) || number < 1) {
      throw new Error("Invalid PR number.");
    }
    return detail(await pullApi(`pulls/${number}`), repo, number);
  }

  // Verify both sides just before publication, without requiring permission
  // to read optional status checks.
  async function verify(pr: Detail, activity = false) {
    if (!Number.isSafeInteger(pr.number) || pr.number < 1) {
      throw new Error("Invalid PR number.");
    }
    const [owner, name] = repo.split("/");
    const query = `query HerdrPull($owner: String!, $name: String!, $number: Int!) {
      repository(owner: $owner, name: $name) {
        pullRequest(number: $number) {
          number url id headRefOid baseRefOid
          ${activity ? activityFields : ""}
        }
      }
    }`;
    const result = await gh([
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
    return snapshot(result, repo, pr);
  }
  return {
    repo,
    pullApi,
    policy,
    queue,
    openPulls,
    pull,
    async activity(pr: Detail): Promise<Activity> {
      // Check rollups may require additional permissions. Keep other
      // review tools usable if this optional request fails.
      return activityOf(await verify(pr, true));
    },
    async files(pr: Detail, page: number) {
      const files = filesOf(await api(`pulls/${pr.number}/files?per_page=100&page=${page}`));
      // A file response doesn't identify its revision. Bracket it with the
      // selected PR snapshot and a fresh read before attaching line numbers.
      await verify(pr);
      return files;
    },
    async conversation(pr: Detail) {
      const general = commentsOf(await api(`issues/${pr.number}/comments?per_page=100`));
      const inline = commentsOf(await api(`pulls/${pr.number}/comments?per_page=100`));
      return threads(general, inline);
    },
    async post(pr: Detail, draft: Draft) {
      const { anchor, body } = draft;
      if (!body.trim()) {
        throw new Error("Empty comment.");
      }
      if (anchor) {
        validateAnchor(anchor, pr);
      }
      await verify(pr);
      const args = ["--method", "POST", "-f", `body=${body}`];
      if (!anchor) {
        return api(`issues/${pr.number}/comments`, ...args);
      }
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
    async postReview(pr: Detail, drafts: Array<Draft>, recheck: () => void) {
      if (!drafts.length || drafts.some((draft) => !draft.body.trim())) {
        throw new Error("Empty review comment.");
      }
      const general: Array<string> = [],
        threads: Array<string> = [],
        fields: Array<string> = [];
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
      if (!id) {
        throw new Error("Missing GitHub PR identifier.");
      }
      recheck();
      const result = await gh([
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
      confirmReview(result);
    },
  };
}

export function matches(anchor: Anchor, pr: Detail) {
  return anchor.head === pr.headRefOid && anchor.base === pr.baseRefOid;
}

function validateAnchor(anchor: Anchor, pr: Detail) {
  if (!matches(anchor, pr)) {
    throw new Error("Draft belongs to an older diff.");
  }
  const { path, line, side, startLine } = anchor;
  if (
    !path ||
    !Number.isSafeInteger(line) ||
    line < 1 ||
    (side !== "LEFT" && side !== "RIGHT") ||
    (startLine !== undefined && (!Number.isSafeInteger(startLine) || startLine < 1 || startLine >= line))
  ) {
    throw new Error("Invalid comment range.");
  }
}

// REST patches start with a hunk, not file headers. Context uses the new
// side; deleted lines must use the old side, including in later hunks.
export function patchRows(pr: Detail, file: FileChange) {
  let hunkLines: { left: number; right: number } | undefined;
  return (file.patch || "").split("\n").map((text) => {
    const hunk = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/.exec(text);
    if (hunk) {
      hunkLines = { left: Number(hunk[1]), right: Number(hunk[2]) };
    }
    if (!hunkLines || !/^[ +-]/.test(text)) {
      return { text };
    }
    const removed = text[0] === "-";
    const anchor: Anchor = {
      path: file.filename,
      side: removed ? "LEFT" : "RIGHT",
      line: removed ? hunkLines.left : hunkLines.right,
      head: pr.headRefOid,
      base: pr.baseRefOid,
    };
    const oldLine = text[0] === "+" ? null : hunkLines.left++;
    const newLine = removed ? null : hunkLines.right++;
    return { text, anchor, oldLine, newLine };
  });
}

// Replies retain the root's location. Orphans on a truncated page are
// readable but never borrow the coordinates of another thread.
export function threads(general: Array<Comment>, inline: Array<Comment>) {
  const groups = new Map<number, Array<Comment>>();
  for (const comment of inline) {
    const id = comment.in_reply_to_id ?? comment.id;
    const replies = groups.get(id);
    if (replies) {
      replies.push(comment);
    } else {
      groups.set(id, [comment]);
    }
  }
  return [...general.map((c) => [c]), ...groups.values()].sort((a, b) =>
    a[0].created_at.localeCompare(b[0].created_at),
  );
}

export function lineThreads(groups: Array<Array<Comment>>, anchor: Anchor) {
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
  const state = check.conclusion || check.state || check.status || "";
  if (state === "SUCCESS") {
    return "Passed";
  }
  if (["SKIPPED", "NEUTRAL"].includes(state)) {
    return "Skipped";
  }
  if (["FAILURE", "ERROR", "TIMED_OUT", "ACTION_REQUIRED", "CANCELLED", "STARTUP_FAILURE", "STALE"].includes(state)) {
    return "Failed";
  }
  return "Pending";
}

const status = (
  label: string,
  reason: string,
  color: "muted" | "ansi1" | "ansi2" | "ansi3" | "ansi5",
  methods: "all" | "queue" | "none" = "none",
) => ({ label, reason, color, methods });

// Conflict detection, branch rules and checks are independent. In
// particular, mergeable=true can still mean a blocked or failing PR.
export function mergeStatus(pr: Detail, activity?: Activity | null) {
  if (pr.state === "MERGED") {
    return status("Merged", "Already merged", "ansi5");
  }
  if (pr.state === "CLOSED") {
    return status("Closed", "Closed without merging", "ansi1");
  }
  const state = pr.mergeStateStatus;
  if (pr.isDraft || state === "DRAFT") {
    return status("Draft", "Mark this PR ready for review on GitHub.", "muted");
  }
  if (pr.mergeable === "CONFLICTING" || state === "DIRTY") {
    return status("Conflicts", "Resolve merge conflicts and refresh.", "ansi1");
  }
  if (pr.mergeable !== "MERGEABLE") {
    return status("Checking", "GitHub has not confirmed mergeability. Refresh to check again.", "muted");
  }
  if (state === "BEHIND") {
    return status("Behind", "Update the branch or use the merge queue if available.", "ansi3", "queue");
  }
  if (state === "BLOCKED") {
    return status(
      "Blocked",
      "Branch rules block direct merging. Check reviews, checks and queue requirements.",
      "ansi3",
      "queue",
    );
  }
  if (activity?.reviewDecision === "CHANGES_REQUESTED") {
    return status("Changes requested", "A reviewer requested changes.", "ansi3", "all");
  }
  if (activity?.reviewDecision === "REVIEW_REQUIRED") {
    return status("Review required", "GitHub requires a review.", "ansi3", "queue");
  }
  const checks = activity?.statusCheckRollup?.map(checkStatus);
  if (checks?.includes("Failed") || activity?.checkState === "ERROR" || activity?.checkState === "FAILURE") {
    return status("Checks failed", "Review failed checks before merging.", "ansi1", "all");
  }
  if (checks?.includes("Pending") || activity?.checkState === "PENDING" || activity?.checkState === "EXPECTED") {
    return status("Checks pending", "Some checks are still running.", "ansi3", "all");
  }
  if (state === "UNSTABLE") {
    return status("Check status", "Some checks are pending or failing.", "ansi3", "all");
  }
  if (state === "HAS_HOOKS") {
    return status("Hooks", "Server hooks can still prevent merging.", "ansi3", "all");
  }
  if (state === "CLEAN") {
    return status("Mergeable", "No conflicts or reported blockers. GitHub enforces permissions.", "ansi2", "all");
  }
  return status("No conflicts", "GitHub has not confirmed all merge requirements.", "muted", "all");
}
