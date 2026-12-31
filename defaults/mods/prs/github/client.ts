import type { ExecResult } from "herdr";
import type { Json, JsonObject } from "../shared/json.js";
import type { Detail, Comment, Anchor, Draft, Check, Activity } from "../../../types/pulls.js";
import { parseJson } from "../shared/json.js";
import type { ReadScope } from "./responses.js";
import {
  activityOf,
  checkedMergeRules,
  commentsOf,
  confirmReview,
  confirmComment,
  detail,
  filesOf,
  messagesOf,
  object,
  openPage,
  policyOf,
  readScope,
  sameScope,
  snapshot,
  stackPreviewOf,
  timelineOf,
} from "./responses.js";
import { FILES_PER_BATCH } from "./files.js";
import { mergeResponse, readOutcomes, validReceipt } from "./receipts.js";
import { urlFor } from "../shared/projects/checkout.js";

type Execute = (command: string, args: Array<string>) => Promise<ExecResult>;

// Request only card fields so a page stays well below the host output limit
// even when every PR has a long body. GitHub includes drafts in OPEN.
const membership = "stackEntry { position stack { number size baseRefName } }";
const cardFields = `
  number url title author { login } isDraft state updatedAt
  headRepository { nameWithOwner } headRefName headRefOid baseRefName baseRefOid
  changedFiles additions deletions`;
const openQuery = `query($owner: String!, $name: String!, $cursor: String) {
  viewer { id }
  repository(owner: $owner, name: $name) {
    id nameWithOwner
    pullRequests(states: [OPEN], first: 100, after: $cursor, orderBy: {field: CREATED_AT, direction: DESC}) {
      nodes {
        ${cardFields} mergeable mergeStateStatus
        ${membership}
      }
      pageInfo { hasNextPage endCursor }
    }
  }
}`;
const activityFields = `
  mergeable mergeStateStatus reviewDecision
  firstChange: commits(first: 1) { nodes { commit { parents(first: 1) { nodes { oid } } } } }
  commits(last: 1) { nodes { commit {
    oid
    statusCheckRollup {
      state
      contexts(first: 100) {
        totalCount
        nodes {
          ... on CheckRun { id name status conclusion }
          ... on StatusContext { id context state }
        }
      }
    }
  } } }`;

// Use GitHub's actual title and description for each method. Repository
// templates, the number of commits and the viewer can all affect them.
const messageFields = `
  mergeTitle: viewerMergeHeadlineText(mergeType: MERGE)
  mergeBody: viewerMergeBodyText(mergeType: MERGE)
  squashTitle: viewerMergeHeadlineText(mergeType: SQUASH)
  squashBody: viewerMergeBodyText(mergeType: SQUASH)`;

const rewriteFields = `
  timelineItems(last: 1, itemTypes: [HEAD_REF_FORCE_PUSHED_EVENT, HEAD_REF_DELETED_EVENT,
    HEAD_REF_RESTORED_EVENT, BASE_REF_CHANGED_EVENT, BASE_REF_FORCE_PUSHED_EVENT, BASE_REF_DELETED_EVENT]) {
    totalCount
  }`;

// GitHub orders submitted reviews and issue comments together. Fetching
// each type separately cannot describe the gap between two history pages.
const timelineFields = `
  timelineItems(last: 30, before: $before, itemTypes: [ISSUE_COMMENT, PULL_REQUEST_REVIEW]) {
    pageInfo { hasPreviousPage startCursor }
    nodes {
      __typename
      ... on IssueComment { id author { login } createdAt body }
      ... on PullRequestReview { id author { login } submittedAt state body }
    }
  }`;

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
  async function request(endpoint: string, ...args: Array<string>) {
    const result = await exec("gh", ["api", "--hostname", "github.com", endpoint, ...args]);
    if (result.code !== 0) {
      throw new Error(result.stderr.trim().slice(0, 300) || "GitHub request failed.");
    }
    return parseJson(result.stdout);
  }
  const [owner, name] = repo.split("/");
  const repository = ["-f", `owner=${owner}`, "-f", `name=${name}`];
  const graphql = (query: string, ...fields: Array<string>) => request("graphql", "-f", `query=${query}`, ...fields);
  const api = (path: string, ...args: Array<string>) =>
    request(path ? `repos/${repo}/${path}` : `repos/${repo}`, ...args);
  // Use one REST version for stack membership, creation and merge checks.
  const version = ["-H", "X-GitHub-Api-Version: 2026-03-10"];
  const pullApi = async (path: string, ...args: Array<string>) => object(await api(path, ...version, ...args));

  function submitMerge(path: string, ...args: Array<string>): Promise<JsonObject> {
    // Local guards run synchronously before dispatch. Once dispatched,
    // even a process timeout may follow acceptance on GitHub.
    const pending = exec("gh", [
      "api",
      "--hostname",
      "github.com",
      `repos/${repo}/${path}`,
      ...version,
      "--include",
      "--method",
      "PUT",
      ...args,
    ]);
    return pending.then(mergeResponse, () => ({}));
  }

  async function outcomes(pulls: ReadonlyArray<Detail>, viewer: string) {
    const fields = pulls.map(({ number }) => {
      if (!Number.isSafeInteger(number) || number < 1) {
        throw new Error("Invalid PR number.");
      }
      return `p${number}: pullRequest(number: ${number}) { number url headRefOid state isInMergeQueue }`;
    });
    const query = `query HerdrMergeResult($owner: String!, $name: String!) {
      viewer { id }
      repository(owner: $owner, name: $name) {
        nameWithOwner
        ${fields.join("\n")}
      }
    }`;
    return readOutcomes(await graphql(query, ...repository), repo, pulls, viewer);
  }

  async function policy() {
    return policyOf(await pullApi(""), repo);
  }

  async function mergeRules(branch: string) {
    const query = `query($owner: String!, $name: String!, $branch: String!, $ref: String!) {
      viewer { id }
      repository(owner: $owner, name: $name) {
        id nameWithOwner viewerDefaultMergeMethod
        mergeCommitAllowed squashMergeAllowed rebaseMergeAllowed
        mergeQueue(branch: $branch) { id }
        ref(qualifiedName: $ref) {
          refUpdateRule { requiresLinearHistory }
          rules(first: 100) {
            nodes { type parameters { ... on PullRequestParameters { allowedMergeMethods } } }
            pageInfo { hasNextPage }
          }
        }
      }
    }`;
    const result = await graphql(query, "-f", `ref=refs/heads/${branch}`, ...repository, "-f", `branch=${branch}`);
    return checkedMergeRules(result, repo);
  }

  async function scope() {
    const query = `query HerdrReadScope($owner: String!, $name: String!) {
      viewer { id }
      repository(owner: $owner, name: $name) { id nameWithOwner }
    }`;
    return readScope(await graphql(query, ...repository), repo);
  }

  // Keep the command line small even with many checks. Only validated
  // positive PR numbers become GraphQL aliases and integer literals.
  async function stackPreview(layers: ReadonlyArray<Detail>, expected: ReadScope) {
    const fields = layers.map(({ number }) => {
      if (!Number.isSafeInteger(number) || number < 1) {
        throw new Error("Invalid PR number.");
      }
      return `p${number}: pullRequest(number: ${number}) { ...Layer }`;
    });
    const query = `query HerdrStackPreview($owner: String!, $name: String!) {
      viewer { id }
      repository(owner: $owner, name: $name) {
        id nameWithOwner
        ${fields.join("\n")}
      }
    }
    fragment Layer on PullRequest { id ${cardFields} ${membership} ${activityFields} }`;
    return stackPreviewOf(await graphql(query, ...repository), repo, layers, expected);
  }

  async function openPulls(onScope?: (scope?: ReadScope) => void) {
    let identity: ReadScope | undefined;
    const pulls = new Map<number, Detail>();
    const seen = new Set<string>();
    let cursor: string | undefined;
    let query = openQuery;
    for (;;) {
      const cursorArgs = cursor ? ["-f", `cursor=${cursor}`] : [];
      let response: Json;
      try {
        response = await graphql(query, ...repository, ...cursorArgs);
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
      const current = readScope(response, repo);
      if (cursor && (identity || current) && !sameScope(identity, current)) {
        throw new Error("GitHub account or repository changed during pagination.");
      }
      identity = current;
      for (const pr of page.pulls) {
        pulls.set(pr.number, pr);
      }
      if (!page.next) {
        onScope?.(identity);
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
  async function pull(number: unknown) {
    if (typeof number !== "number" || !Number.isSafeInteger(number) || number < 1) {
      throw new Error("Invalid PR number.");
    }
    return detail(await pullApi(`pulls/${number}`), repo, number);
  }

  // Verify both sides just before publication, without requiring permission
  // to read optional status checks.
  async function verify(pr: Detail, read?: "checks" | "messages" | "rewrites" | { before?: string }) {
    if (!Number.isSafeInteger(pr.number) || pr.number < 1) {
      throw new Error("Invalid PR number.");
    }
    const timeline = typeof read === "object";
    const fields = timeline
      ? timelineFields
      : read
        ? { checks: activityFields, messages: messageFields, rewrites: rewriteFields }[read]
        : "";
    const query = `query HerdrPull($owner: String!, $name: String!, $number: Int!${timeline ? ", $before: String" : ""}) {
      repository(owner: $owner, name: $name) {
        pullRequest(number: $number) {
          number url id headRefOid baseRefOid
          ${fields}
        }
      }
    }`;
    const cursor = timeline && read.before ? ["-f", `before=${read.before}`] : [];
    const result = await graphql(query, ...repository, "-F", `number=${pr.number}`, ...cursor);
    return snapshot(result, repo, pr);
  }
  return {
    repo,
    pullApi,
    submitMerge,
    outcomes,
    async getReceipt(number: number, uuid: string) {
      if (!Number.isSafeInteger(number) || number < 1 || !validReceipt(uuid)) {
        throw new Error("Invalid merge request.");
      }
      return pullApi(`pulls/${number}/merge-async/${uuid}`);
    },
    policy,
    scope,
    stackPreview,
    mergeRules,
    openPulls,
    pull,
    async noRewrites(pr: Detail) {
      const { node } = await verify(pr, "rewrites");
      return object(node.timelineItems).totalCount === 0;
    },
    async mergeMessages(pr: Detail) {
      return messagesOf(await verify(pr, "messages"));
    },
    async activity(pr: Detail): Promise<Activity> {
      // Check rollups may require additional permissions. Keep other
      // review tools usable if this optional request fails.
      return activityOf(await verify(pr, "checks"));
    },
    async timeline(pr: Detail, before?: string) {
      return timelineOf(await verify(pr, { before }));
    },
    async files(pr: Detail, page: number) {
      const files = filesOf(await api(`pulls/${pr.number}/files?per_page=${FILES_PER_BATCH}&page=${page}`));
      // A file response doesn't identify its revision. Bracket it with the
      // selected PR snapshot and a fresh read before attaching line numbers.
      await verify(pr);
      return files;
    },
    async inline(pr: Detail) {
      const comments = commentsOf(await api(`pulls/${pr.number}/comments?per_page=100&sort=created&direction=desc`));
      return threads(comments.reverse());
    },
    async post(pr: Detail, draft: Draft, recheck: () => void, beforeWrite?: () => Promise<void>) {
      const { anchor, body } = draft;
      if (!body.trim()) {
        throw new Error("Empty comment.");
      }
      if (anchor) {
        validateAnchor(anchor, pr);
      }
      await verify(pr);
      if (beforeWrite) {
        await beforeWrite();
      }
      recheck();
      const args = ["--method", "POST", "-f", `body=${body}`];
      if (!anchor) {
        return confirmComment(await api(`issues/${pr.number}/comments`, ...args));
      }
      confirmComment(
        await api(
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
        ),
      );
    },
    async postReview(pr: Detail, drafts: Array<Draft>, recheck: () => void, beforeWrite?: () => Promise<void>) {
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
      if (beforeWrite) {
        await beforeWrite();
      }
      recheck();
      const result = await graphql(query, "-f", `pr=${id}`, "-f", `head=${pr.headRefOid}`, ...fields);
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

// Replies retain the root's location. Orphans on a truncated page are
// readable but never borrow the coordinates of another thread.
export function threads(inline: Array<Comment>) {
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
  return Array.from(groups.values());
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

// A revision-checked activity query can finish after REST has returned
// an unknown merge state. Use the same snapshot in every merge menu.
export function withMergeState(pr: Detail, activity?: Activity | null) {
  // A branch can be CLEAN without strict branch protection, even though
  // its first change no longer sits on the current parent in the stack.
  if (pr.stack && activity?.firstParentOid && activity.firstParentOid !== pr.baseRefOid) {
    pr = { ...pr, stackBehind: true };
  }
  if (
    !activity?.mergeable ||
    activity.mergeable === "UNKNOWN" ||
    (pr.mergeable === activity.mergeable &&
      (!activity.mergeStateStatus || pr.mergeStateStatus === activity.mergeStateStatus))
  ) {
    return pr;
  }
  return { ...pr, mergeable: activity.mergeable, mergeStateStatus: activity.mergeStateStatus ?? pr.mergeStateStatus };
}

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
  if (state === "BEHIND" || pr.stackBehind) {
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
