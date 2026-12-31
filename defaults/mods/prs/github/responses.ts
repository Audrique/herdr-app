import { isObject, isArray } from "../shared/json.js";
import type { JsonObject, Json } from "../shared/json.js";
import type {
  Timeline,
  Post,
  Activity,
  Check,
  Comment,
  Detail,
  FileChange,
  GitHubStack,
  MergePolicy,
  MergeMessage,
} from "../../../types/pulls.js";
import { urlFor } from "../shared/projects/checkout.js";

type Field = Json | undefined;

export function object(value: Field) {
  if (!isObject(value)) {
    throw new Error("Invalid GitHub response.");
  }
  return value;
}

function array(value: Field) {
  if (!isArray(value)) {
    throw new Error("Missing GitHub results.");
  }
  return value;
}

const text = (value: Field) => (typeof value === "string" ? value : undefined);
function flag(value: Field) {
  if (value !== undefined && typeof value !== "boolean") {
    throw new Error("Cannot verify repository settings.");
  }
  return value;
}
const positive = (value: Field): value is number =>
  typeof value === "number" && Number.isSafeInteger(value) && value > 0;
const count = (value: Field) => (typeof value === "number" && Number.isSafeInteger(value) && value >= 0 ? value : 0);
const field = (value: Field, key: string) => (isObject(value) ? text(value[key]) : undefined);
function required(value: Field, name: string) {
  if (typeof value !== "string" || !value) {
    throw new Error(`Missing GitHub ${name}.`);
  }
  return value;
}

function identity(repo: string, number: Field, url: Field, expected?: number) {
  if (
    !positive(number) ||
    (expected !== undefined && number !== expected) ||
    typeof url !== "string" ||
    url.toLowerCase() !== urlFor(repo, number).toLowerCase()
  ) {
    throw new Error("GitHub returned a different PR. Check origin.");
  }
  return { number, url };
}

export function repository(response: Json) {
  const { data, errors } = object(response);
  if (errors && (!isArray(errors) || errors.length)) {
    throw new Error("GitHub could not complete the query.");
  }
  return object(object(data).repository);
}

export interface ReadScope {
  viewer: string;
  repository: string;
}

export function readScope(response: Json, repo: string): ReadScope | undefined {
  const project = repository(response);
  const viewer = field(object(object(response).data).viewer, "id");
  const id = text(project.id);
  if (viewer && id && text(project.nameWithOwner)?.toLowerCase() === repo.toLowerCase()) {
    return { viewer, repository: id };
  }
}

export function sameScope(a?: ReadScope, b?: ReadScope) {
  return !!a && !!b && a.viewer === b.viewer && a.repository === b.repository;
}

function author(value: Field) {
  const login = field(value, "login");
  return login ? { login } : undefined;
}

function stack(value: Field, number?: number): GitHubStack | null | undefined {
  // Null is confirmed absence. An incomplete list entry still needs a REST
  // read. Never treat a malformed detail response as an independent PR.
  if (value === null || value === undefined) {
    return value;
  }
  const position = isObject(value) ? value.position : undefined;
  const item = number === undefined && isObject(value) ? value.stack : value;
  if (isObject(item) && positive(position) && positive(item.number) && positive(item.size) && item.size >= position) {
    const ref = number === undefined ? text(item.baseRefName) : field(item.base, "ref");
    if (ref) {
      return { number: item.number, size: item.size, position, base: { ref } };
    }
  }
  if (number !== undefined) {
    throw new Error(`#${number} stack membership changed or is incomplete. Refresh and review it again.`);
  }
  return;
}

function mergeFields(pr: JsonObject) {
  const mergeable: Detail["mergeable"] =
    pr.mergeable === "MERGEABLE" || pr.mergeable === "CONFLICTING" || pr.mergeable === "UNKNOWN"
      ? pr.mergeable
      : undefined;
  return { mergeable, mergeStateStatus: text(pr.mergeStateStatus) };
}

function card(pr: JsonObject, repo: string): Detail {
  if (typeof pr.isDraft !== "boolean") {
    throw new Error("Cannot verify draft status.");
  }
  return {
    ...identity(repo, pr.number, pr.url),
    title: required(pr.title, "PR title"),
    author: author(pr.author),
    isDraft: pr.isDraft,
    state: "OPEN",
    ...mergeFields(pr),
    headRepository: { nameWithOwner: field(pr.headRepository, "nameWithOwner") },
    headRefName: required(pr.headRefName, "head branch"),
    headRefOid: required(pr.headRefOid, "head revision"),
    baseRefName: required(pr.baseRefName, "base branch"),
    baseRefOid: required(pr.baseRefOid, "base revision"),
    changedFiles: count(pr.changedFiles),
    additions: count(pr.additions),
    deletions: count(pr.deletions),
    updatedAt: text(pr.updatedAt),
    stack: stack(pr.stackEntry),
  };
}

export function openPage(response: Json, repo: string) {
  const { nodes, pageInfo } = object(repository(response).pullRequests);
  const info = object(pageInfo);
  if (typeof info.hasNextPage !== "boolean" || (info.hasNextPage && !text(info.endCursor))) {
    throw new Error("Missing GitHub page cursor.");
  }
  const pulls = array(nodes).flatMap((node) => {
    const pr = object(node);
    return pr.state === "OPEN" ? [card(pr, repo)] : [];
  });
  return { pulls, next: info.hasNextPage ? text(info.endCursor) : undefined };
}

export function detail(data: JsonObject, repo: string, number: number): Detail {
  const pr = identity(repo, data.number, data.html_url, number);
  if (typeof data.draft !== "boolean") {
    throw new Error(`Cannot verify draft status for #${number}.`);
  }
  const head = object(data.head);
  const base = object(data.base);
  return {
    ...pr,
    title: required(data.title, "PR title"),
    body: text(data.body),
    author: author(data.user),
    isDraft: data.draft,
    state: data.merged === true ? "MERGED" : required(data.state, "PR state").toUpperCase(),
    mergeable: data.mergeable === true ? "MERGEABLE" : data.mergeable === false ? "CONFLICTING" : "UNKNOWN",
    mergeStateStatus: text(data.mergeable_state)?.toUpperCase(),
    headRepository: { nameWithOwner: field(head.repo, "full_name") },
    headRefName: required(head.ref, "head branch"),
    headRefOid: required(head.sha, "head revision"),
    baseRefName: required(base.ref, "base branch"),
    baseRefOid: required(base.sha, "base revision"),
    changedFiles: count(data.changed_files),
    comments: typeof data.comments === "number" ? count(data.comments) + count(data.review_comments) : undefined,
    additions: count(data.additions),
    deletions: count(data.deletions),
    createdAt: text(data.created_at),
    updatedAt: text(data.updated_at),
    stack: stack(data.stack, number),
  };
}

export function policyOf(data: JsonObject, repo: string): MergePolicy {
  const { id, full_name, default_branch, archived, permissions } = data;
  if (
    (permissions !== undefined && !isObject(permissions)) ||
    !positive(id) ||
    typeof full_name !== "string" ||
    full_name.toLowerCase() !== repo.toLowerCase() ||
    typeof default_branch !== "string" ||
    !default_branch ||
    typeof archived !== "boolean"
  ) {
    throw new Error("Cannot verify repository settings. Check the GitHub origin and refresh.");
  }
  return {
    id,
    full_name,
    default_branch,
    archived,
    permissions: isObject(permissions) ? { push: flag(permissions.push) } : undefined,
    allow_merge_commit: flag(data.allow_merge_commit),
    allow_squash_merge: flag(data.allow_squash_merge),
    allow_rebase_merge: flag(data.allow_rebase_merge),
  };
}

function check(value: Json): Check {
  const node = object(value);
  return {
    id: text(node.id),
    name: text(node.name),
    context: text(node.context),
    state: text(node.state),
    status: text(node.status),
    conclusion: text(node.conclusion),
  };
}

export function snapshot(response: Json, repo: string, pr: Detail, alias = "pullRequest") {
  const node = object(repository(response)[alias]);
  const id = identity(repo, node.number, node.url, pr.number);
  if (!pr.headRefOid || !pr.baseRefOid || node.headRefOid !== pr.headRefOid || node.baseRefOid !== pr.baseRefOid) {
    throw new Error("The diff changed. Refresh and review it again.");
  }
  return { ...id, headRefOid: pr.headRefOid, baseRefOid: pr.baseRefOid, id: text(node.id), node };
}

export function stackPreviewOf(response: Json, repo: string, layers: ReadonlyArray<Detail>, expected: ReadScope) {
  if (!sameScope(readScope(response, repo), expected)) {
    throw new Error("GitHub account or repository changed. Refresh the list.");
  }
  return layers.map((pr) => {
    const value = snapshot(response, repo, pr, `p${pr.number}`);
    if (value.node.state !== "OPEN") {
      throw new Error(`#${pr.number} is no longer open.`);
    }
    return { live: card(value.node, repo), activity: activityOf(value) };
  });
}

export function messagesOf({ node }: ReturnType<typeof snapshot>) {
  function read(method: "merge" | "squash"): MergeMessage | undefined {
    const title = text(node[`${method}Title`]);
    const body = text(node[`${method}Body`]);
    return title?.trim() && !/[\r\n\0]/.test(title) && body !== undefined && !body.includes("\0")
      ? { title, body }
      : undefined;
  }
  return { merge: read("merge"), squash: read("squash") };
}

export function activityOf({ node, ...live }: ReturnType<typeof snapshot>): Activity {
  const head = isObject(node.commits) ? array(node.commits.nodes)[0] : undefined;
  const commit = head ? object(object(head).commit) : undefined;
  if (commit && commit.oid !== live.headRefOid) {
    throw new Error("The diff changed. Refresh to see checks.");
  }
  const first = isObject(node.firstChange) ? array(node.firstChange.nodes)[0] : undefined;
  const parents = first ? object(object(first).commit).parents : undefined;
  const firstParentOid = isObject(parents) ? field(array(parents.nodes)[0], "oid") : undefined;
  const rollup = isObject(commit?.statusCheckRollup) ? commit.statusCheckRollup : undefined;
  const contexts = rollup ? object(rollup.contexts) : undefined;
  return {
    ...live,
    ...mergeFields(node),
    firstParentOid,
    reviewDecision: text(node.reviewDecision),
    statusCheckRollup: contexts ? array(contexts.nodes).map(check) : [],
    checkCount: contexts ? count(contexts.totalCount) : undefined,
    checkState: text(rollup?.state),
  };
}

function timestamp(value: Field) {
  const date = required(value, "post date");
  if (!Number.isFinite(Date.parse(date))) {
    throw new Error("Invalid GitHub post date.");
  }
  return date;
}

export function timelineOf({ node }: ReturnType<typeof snapshot>): Timeline {
  const feed = object(node.timelineItems);
  const page = object(feed.pageInfo);
  const items = new Map<string, Post>();
  for (const entry of array(feed.nodes)) {
    const post = object(entry);
    const review = post.__typename === "PullRequestReview";
    if (!review && post.__typename !== "IssueComment") {
      throw new Error("Unrecognized GitHub activity.");
    }
    if (review && post.state === "PENDING") {
      continue;
    }
    const id = required(post.id, "post ID");
    items.set(id, {
      id,
      author: author(post.author),
      body: text(post.body) ?? "",
      createdAt: timestamp(review ? post.submittedAt : post.createdAt),
      review: review ? required(post.state, "review state") : undefined,
    });
  }
  if (typeof page.hasPreviousPage !== "boolean") {
    throw new Error("Incomplete GitHub history.");
  }
  return {
    items: Array.from(items.values()),
    before: page.hasPreviousPage ? required(page.startCursor, "history cursor") : undefined,
  };
}

export function filesOf(data: Json): Array<FileChange> {
  return array(data).map((item) => {
    const file = object(item);
    return {
      filename: required(file.filename, "file name"),
      previous_filename: text(file.previous_filename),
      patch: text(file.patch),
      status: text(file.status) ?? "modified",
      additions: count(file.additions),
      deletions: count(file.deletions),
    };
  });
}
export function commentsOf(data: Json): Array<Comment> {
  return array(data).map((item) => {
    const row = object(item);
    if (!positive(row.id)) {
      throw new Error("Missing GitHub comment ID.");
    }
    return {
      id: row.id,
      in_reply_to_id: positive(row.in_reply_to_id) ? row.in_reply_to_id : undefined,
      commit_id: text(row.commit_id),
      side: text(row.side),
      user: author(row.user),
      created_at: timestamp(row.created_at),
      path: text(row.path),
      line: positive(row.line) ? row.line : undefined,
      body: text(row.body) ?? "",
    };
  });
}

export function checkedMergeRules(data: Json, repo: string) {
  const values = repository(data);
  const viewer = required(field(object(object(data).data).viewer, "id"), "viewer");
  if (
    text(values.nameWithOwner)?.toLowerCase() !== repo.toLowerCase() ||
    (values.mergeQueue !== null && !field(values.mergeQueue, "id"))
  ) {
    throw new Error("Cannot verify merge queue.");
  }
  const preference = text(values.viewerDefaultMergeMethod)?.toLowerCase();
  // GitHub intersects repository settings with every active rule on
  // the target ref. An incomplete list cannot establish direct access.
  const ref = isObject(values.ref) ? values.ref : {};
  const rules = isObject(ref.rules) ? ref.rules : {};
  const nodes = isArray(rules.nodes) ? rules.nodes.filter(isObject) : [];
  const complete =
    isArray(rules.nodes) &&
    nodes.length === rules.nodes.length &&
    isObject(rules.pageInfo) &&
    rules.pageInfo.hasNextPage === false;
  const linear =
    (isObject(ref.refUpdateRule) && ref.refUpdateRule.requiresLinearHistory === true) ||
    nodes.some((rule) => rule.type === "REQUIRED_LINEAR_HISTORY");
  const permitted = (method: string) =>
    complete &&
    nodes.every((rule) => {
      if (rule.type !== "PULL_REQUEST") {
        return true;
      }
      const methods = isObject(rule.parameters) && rule.parameters.allowedMergeMethods;
      return methods === null || (isArray(methods) && methods.includes(method));
    });
  return {
    viewer,
    repository: text(values.id),
    queue: values.mergeQueue !== null || nodes.some((rule) => rule.type === "MERGE_QUEUE"),
    preferred: preference === "merge" || preference === "squash" || preference === "rebase" ? preference : undefined,
    merge: !linear && permitted("MERGE") && flag(values.mergeCommitAllowed),
    squash: permitted("SQUASH") && flag(values.squashMergeAllowed),
    rebase: permitted("REBASE") && flag(values.rebaseMergeAllowed),
  } as const;
}

export function confirmComment(response: Json) {
  if (!isObject(response) || !positive(response.id)) {
    throw new Error("Cannot verify that GitHub published the comment.");
  }
}

export function confirmReview(data: Json) {
  const result = object(data);
  const review = isObject(result.data) ? result.data.addPullRequestReview : undefined;
  const published = isObject(review) ? review.pullRequestReview : undefined;
  if (
    (result.errors && (!isArray(result.errors) || result.errors.length)) ||
    !isObject(published) ||
    !text(published.id) ||
    published.state !== "COMMENTED"
  ) {
    throw new Error("Could not confirm the published review.");
  }
}

const supplied = (value: Field) => value !== undefined && value !== null;

export function mergeReport(result: JsonObject) {
  const details = result.details;
  const invalid =
    supplied(details) &&
    (!isObject(details) ||
      (supplied(details.bypass_rules) && details.bypass_rules !== false) ||
      ["uuid", "expected_head_sha", "merge_method", "merge_action"].some(
        (key) => supplied(details[key]) && !text(details[key]),
      ));
  return {
    invalid,
    status: text(result.status),
    uuid: field(result.details, "uuid"),
    head: field(result.details, "expected_head_sha"),
    method: field(result.details, "merge_method"),
    action: field(result.details, "merge_action"),
    message: field(result.details, "message"),
  };
}

export function stackOrder(result: JsonObject) {
  if (!positive(result.number)) {
    throw new Error("Missing GitHub stack number.");
  }
  const members =
    result.pull_requests === undefined ? undefined : array(result.pull_requests).map((value) => object(value).number);
  return { number: result.number, members };
}
