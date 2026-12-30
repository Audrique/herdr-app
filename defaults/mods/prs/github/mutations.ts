import { MergeRejected, mergeOutcome, validReceipt } from "./receipts.js";
import { mergeReport, stackOrder } from "./responses.js";
import type { Activity, Detail, MergeMessage, MergePolicy, Stack } from "../../../types/pulls.js";
import type { github } from "./client.js";
import { mergeStatus, withMergeState } from "./client.js";

type Client = ReturnType<typeof github>;
export const mergeMethods = {
  merge: "Create a merge commit",
  squash: "Squash and merge",
  rebase: "Rebase and merge",
  queue: "Add to merge queue",
};
export interface MergeOptions {
  policy: MergePolicy;
  viewer: string;
  repository?: string;
  queue: boolean | null;
  preferred?: Exclude<keyof typeof mergeMethods, "queue">;
  messages?: Awaited<ReturnType<Client["mergeMessages"]>>;
}

function applyRules(policy: MergePolicy, branch: Awaited<ReturnType<Client["mergeRules"]>> | null): MergePolicy {
  // A read-only REST response can omit method flags. Never offer a
  // method explicitly disabled by either view of the repository.
  return {
    ...policy,
    allow_merge_commit: policy.allow_merge_commit === false ? false : (branch?.merge ?? policy.allow_merge_commit),
    allow_squash_merge: policy.allow_squash_merge === false ? false : (branch?.squash ?? policy.allow_squash_merge),
    allow_rebase_merge: policy.allow_rebase_merge === false ? false : (branch?.rebase ?? policy.allow_rebase_merge),
  };
}

export async function mergeOptions(client: Client, target: Detail, policySoFar?: MergePolicy): Promise<MergeOptions> {
  const [policy, branch] = await Promise.all([
    policySoFar ?? client.policy(),
    client.mergeRules(target.stack?.base.ref ?? target.baseRefName).catch(() => null),
  ]);
  return {
    policy: applyRules(policy, branch),
    viewer: branch?.viewer ?? "",
    repository: branch?.repository,
    queue: branch?.queue ?? null,
    preferred: branch?.preferred,
  };
}

export function methodsFor({ policy, queue }: MergeOptions, queueOnly = false) {
  if (policy.archived || policy.permissions?.push !== true || queue === null) {
    return [];
  }
  const methods: Array<keyof typeof mergeMethods> = [];
  if (!queue && !queueOnly) {
    if (policy.allow_merge_commit === true) {
      methods.push("merge");
    }
    if (policy.allow_squash_merge === true) {
      methods.push("squash");
    }
    if (policy.allow_rebase_merge === true) {
      methods.push("rebase");
    }
  }
  if (queue) {
    methods.push("queue");
  }
  return methods;
}

export type PullAction =
  | { kind: "restack"; layers: Array<Detail>; policy?: MergePolicy }
  | {
      kind: "merge";
      layers: Array<Detail>;
      method: keyof typeof mergeMethods;
      options: MergeOptions;
      editedMessage?: MergeMessage;
    }
  | { kind: "append"; stack: number; layers: Array<Detail> }
  | { kind: "create"; layers: Array<Detail> };

export function suggestedMessage(action: PullAction) {
  if (
    action.kind === "merge" &&
    (action.method === "squash" || action.method === "merge") &&
    action.layers.filter((layer) => layer.state === "OPEN").length === 1
  ) {
    return action.options.messages?.[action.method];
  }
}

// GitHub also merges every open lower layer of a native stack. Require the
// complete prefix in this session so none can be included without review.
// A suggested stack has no such behavior. Its PRs target individual branches.
export function mergeLayers(pr: Detail, stack?: Stack) {
  const native = pr.stack;
  if (!native || native.position === 1) {
    return [pr];
  }
  if (!stack || stack.number !== native.number) {
    return [];
  }
  const lower = stack.layers.filter((layer) => layer.position < native.position).reverse();
  const layers = [...lower.map((layer) => layer.pr), pr];
  return completePrefix(layers, pr) ? layers : [];
}

// A count alone cannot distinguish the reviewed prefix from a stale or
// duplicated layer. Use GitHub positions, including already-merged layers.
export function completePrefix(layers: Array<Detail>, target: Detail) {
  const native = target.stack;
  if (!native) {
    return layers.length === 1;
  }
  return (
    layers.length === native.position &&
    new Set(layers.map((pr) => pr.number)).size === layers.length &&
    layers.every(
      ({ stack }, i) =>
        stack?.number === native.number &&
        stack.position === i + 1 &&
        stack.size === native.size &&
        stack.base.ref === native.base.ref,
    )
  );
}

async function mergeAsync(
  client: Client,
  pr: Detail,
  method: keyof typeof mergeMethods,
  sleep: (ms: number) => Promise<void>,
  fields: Array<string>,
) {
  const path = `pulls/${pr.number}/merge-async`;
  const options =
    method === "queue"
      ? ["-f", "merge_action=merge_queue"]
      : ["-f", "merge_action=direct_merge", "-f", `merge_method=${method}`];
  const result = mergeReport(await client.submitMerge(path, "-f", `sha=${pr.headRefOid}`, ...options, ...fields));
  if (result.status === "failed" || result.status === "merged" || result.status === "enqueued") {
    return result;
  }
  // An existing request may belong to a different revision or method.
  // Never poll an unrelated request or substitute another PUT.
  const { uuid, action, head } = result;
  const pending = { status: "pending" } as const;
  if (
    result.status !== "pending" ||
    !validReceipt(uuid) ||
    (head && head !== pr.headRefOid) ||
    (action && action !== (method === "queue" ? "merge_queue" : "direct_merge")) ||
    (method !== "queue" && result.method && result.method !== method)
  ) {
    return pending;
  }
  for (let attempt = 0; attempt < 5; attempt++) {
    // Includes interruption of the delay itself, e.g. a window switch.
    const response = await sleep(1000)
      .then(() => client.getReceipt(pr.number, uuid))
      .catch(() => null);
    if (!response) {
      break;
    }
    const report = mergeReport(response);
    if ((report.uuid && report.uuid !== uuid) || (report.head && report.head !== pr.headRefOid)) {
      break;
    }
    if (report.status === "failed" || report.status === "merged" || report.status === "enqueued") {
      return report;
    }
    if (report.status !== "pending") {
      break;
    }
  }
  return result;
}

function checkPolicy(options: MergeOptions, current: MergeOptions, method: keyof typeof mergeMethods) {
  const { policy } = options;
  if (
    !options.viewer ||
    options.viewer !== current.viewer ||
    options.repository !== current.repository ||
    policy.id !== current.policy.id ||
    policy.default_branch !== current.policy.default_branch ||
    options.queue !== current.queue ||
    !methodsFor(options).includes(method) ||
    !methodsFor(current).includes(method)
  ) {
    throw new Error("GitHub merge settings changed. Review the available methods again.");
  }
}

export function checkPull(pr: Detail, live: Detail) {
  if (
    pr.url !== live.url ||
    !pr.headRefOid ||
    !pr.baseRefOid ||
    live.headRefOid !== pr.headRefOid ||
    live.baseRefOid !== pr.baseRefOid ||
    live.headRefName !== pr.headRefName ||
    live.baseRefName !== pr.baseRefName ||
    live.headRepository?.nameWithOwner !== pr.headRepository?.nameWithOwner ||
    live.stack?.number !== pr.stack?.number ||
    live.stack?.position !== pr.stack?.position ||
    live.stack?.size !== pr.stack?.size ||
    live.stack?.base.ref !== pr.stack?.base.ref ||
    live.state !== pr.state ||
    live.isDraft !== pr.isDraft
  ) {
    throw new Error(`#${pr.number} changed. Refresh and review it again.`);
  }
}

function checkMergeStatus(pr: Detail, status: ReturnType<typeof mergeStatus>, method: keyof typeof mergeMethods) {
  if (status.methods === "none" || (status.methods === "queue" && method !== "queue")) {
    throw new Error(`#${pr.number} · ${status.label}. ${status.reason}`);
  }
}

export async function publishAction(
  client: Client,
  action: Exclude<PullAction, { kind: "restack" }>,
  sleep: (ms: number) => Promise<void>,
  beforeWrite: () => Promise<void>,
) {
  const { layers } = action;
  const target = layers.at(-1);
  if (
    !target ||
    (action.kind === "merge" &&
      (!completePrefix(layers, target) ||
        target.state !== "OPEN" ||
        target.isDraft ||
        layers.some((pr) => pr.state !== "MERGED" && (pr.state !== "OPEN" || pr.isDraft))))
  ) {
    throw new Error("Review all lower layers before merging.");
  }
  if (action.kind === "merge") {
    checkPolicy(action.options, await mergeOptions(client, target), action.method);
  }
  // Check the current tip last when appending, or the target last when
  // merging. Never use a Conversation or list cache for this preflight.
  const checks = action.kind === "append" ? [...layers.slice(1), layers[0]] : layers;
  for (const pr of checks) {
    const live = await client.pull(pr.number);
    checkPull(pr, live);
    if (action.kind === "merge" && live.state === "OPEN") {
      checkMergeStatus(live, mergeStatus(live), action.method);
      if (live.mergeStateStatus !== pr.mergeStateStatus || live.mergeable !== pr.mergeable) {
        throw new Error(`#${pr.number} merge status changed. Refresh and review it again.`);
      }
    }
  }
  if (action.kind !== "merge") {
    // For an append, the first layer pins the *existing* tip. It must
    // still be the tip when checked and must never appear in the POST.
    const tip = layers[0];
    const append = action.kind === "append";
    const additions = append ? layers.slice(1) : layers;
    if (
      layers.length < 2 ||
      new Set(layers.map((pr) => pr.number)).size !== layers.length ||
      new Set(layers.map((pr) => pr.headRefName)).size !== layers.length ||
      additions.some((pr) => pr.stack) ||
      layers.some(
        (pr, i) =>
          pr.state !== "OPEN" ||
          pr.headRepository?.nameWithOwner?.toLowerCase() !== client.repo.toLowerCase() ||
          (i > 0 && (pr.baseRefName !== layers[i - 1].headRefName || pr.baseRefOid !== layers[i - 1].headRefOid)),
      )
    ) {
      throw new Error("Review the open PRs and their branch order again.");
    }
    if (
      append &&
      (!Number.isSafeInteger(action.stack) ||
        action.stack < 1 ||
        tip.stack?.number !== action.stack ||
        tip.stack.position !== tip.stack.size)
    ) {
      throw new Error("The current stack tip changed. Refresh and review it again.");
    }
    await beforeWrite();
    const stack = stackOrder(
      await client.pullApi(
        append ? `stacks/${action.stack}/add` : "stacks",
        "--method",
        "POST",
        ...additions.flatMap((pr) => ["-F", `pull_requests[]=${pr.number}`]),
      ),
    );
    if (append && tip.stack) {
      const offset = tip.stack.position - 1;
      if (
        stack.number !== action.stack ||
        stack.members?.length !== offset + layers.length ||
        layers.some((layer, i) => stack.members?.[offset + i] !== layer.number)
      ) {
        throw new Error("GitHub did not confirm the expected stack order.");
      }
      return {
        status: "appended" as const,
        stack: stack.number,
        added: additions.length,
        note: `Added ${additions.length} PR${additions.length === 1 ? "" : "s"} to GitHub stack #${stack.number}.`,
      };
    }
    if (
      stack.members &&
      (stack.members.length !== layers.length || layers.some((layer, i) => stack.members?.[i] !== layer.number))
    ) {
      throw new Error("GitHub did not confirm the expected stack order.");
    }
    return {
      status: "created" as const,
      stack: stack.number,
      added: additions.length,
      note: `Created GitHub stack #${stack.number}.`,
    };
  }
  const pr = target;
  if (
    pr.state !== "OPEN" ||
    layers.some((layer) => layer.state !== "MERGED" && (layer.state !== "OPEN" || layer.isDraft))
  ) {
    throw new Error("Every unmerged layer must be open and ready for review.");
  }
  const fields: Array<string> = [];
  if (action.editedMessage) {
    const { title, body } = action.editedMessage;
    if (!suggestedMessage(action) || !title.trim() || /[\r\n\0]/.test(title) || body.includes("\0")) {
      throw new Error("Review the single pull request and its commit message again.");
    }
    // Raw fields keep leading @, newlines and shell syntax literal.
    fields.push("-f", `commit_title=${title}`, "-f", `commit_message=${body}`);
  }
  await beforeWrite();
  const result =
    pr.stack || action.method === "queue"
      ? await mergeAsync(client, pr, action.method, sleep, fields)
      : await mergeDirect(client, pr, action.method, fields);
  return mergeOutcome(client, layers, action.options.viewer, result);
}

async function mergeDirect(client: Client, pr: Detail, method: keyof typeof mergeMethods, fields: Array<string> = []) {
  const result = await client.submitMerge(
    `pulls/${pr.number}/merge`,
    "-f",
    `sha=${pr.headRefOid}`,
    "-f",
    `merge_method=${method}`,
    ...fields,
  );
  if (result.merged === false) {
    throw new MergeRejected(
      typeof result.message === "string" ? result.message : "GitHub could not merge this pull request.",
    );
  }
  return {
    status: result.merged === true ? "merged" : "pending",
    sha: typeof result.sha === "string" ? result.sha : undefined,
  };
}

export type BatchMethod = keyof typeof mergeMethods | "close";
export interface BatchPlan {
  pulls: Array<Detail>;
  methods: Array<BatchMethod>;
  warnings?: Array<string>;
  options?: MergeOptions;
}

// A list row can be minutes old. Pin both revisions and stack membership
// before using fresh review and check data, just as in Conversation.
export async function selectionStatus(client: Pick<Client, "pull" | "activity">, selected: Detail) {
  const live = await client.pull(selected.number);
  checkPull(selected, live);
  const activity = await client.activity(live).catch(() => null);
  return previewStatus(live, activity);
}

export function previewStatus(live: Detail, activity: Activity | null) {
  const pr = withMergeState(live, activity);
  const status = mergeStatus(pr, activity);
  if (status.methods === "none") {
    throw new Error(`#${pr.number} · ${status.label}. ${status.reason}`);
  }
  return { pr, status };
}

function checkIndependent(pr: Detail) {
  if (pr.state !== "OPEN" || pr.stack) {
    throw new Error(`#${pr.number} is not an independent open PR. Review the stack separately.`);
  }
}

// A batch must have a common method across all of its base branches.
// Queueing does not establish a new base SHA.
export async function planBatch(client: Client, selected: Array<Detail>, merge: boolean): Promise<BatchPlan> {
  if (!selected.length || new Set(selected.map((pr) => pr.number)).size !== selected.length) {
    throw new Error("Select distinct pull requests.");
  }
  const pulls = [];
  const warnings: Array<string> = [];
  let queueOnly = false;
  const bases = new Map<string, Detail>();
  for (const pr of selected) {
    let live: Detail;
    if (merge) {
      const checked = await selectionStatus(client, pr);
      live = checked.pr;
      checkIndependent(live);
      queueOnly ||= checked.status.methods === "queue";
      if (checked.status.color !== "ansi2") {
        warnings.push(`#${live.number} · ${checked.status.label}`);
      }
    } else {
      live = await client.pull(pr.number);
      checkPull(pr, live);
      checkIndependent(live);
    }
    if (bases.has(live.baseRefName) && bases.get(live.baseRefName)?.baseRefOid !== live.baseRefOid) {
      throw new Error("Base changed. Refresh and review the selection again.");
    }
    bases.set(live.baseRefName, live);
    pulls.push(live);
  }
  if (!merge) {
    return { pulls, methods: ["close"] };
  }
  let options: MergeOptions | undefined;
  for (const pr of bases.values()) {
    // Carry forward the intersection. applyRules preserves every false
    // flag, so a later base cannot re-enable a method forbidden earlier.
    const current: MergeOptions = await mergeOptions(client, pr, options?.policy);
    if (options && (options.viewer !== current.viewer || options.queue !== current.queue)) {
      throw new Error("Select PRs with the same merge queue requirements.");
    }
    options = current;
  }
  const methods = options ? methodsFor(options, queueOnly) : [];
  if (!methods.length) {
    throw new Error(
      warnings.concat("No common merge method is available. Review permissions and branch rules.").join(" "),
    );
  }
  return { pulls, options, methods, warnings };
}

export async function publishBatch(
  client: Client,
  plan: BatchPlan,
  method: BatchMethod,
  progress: (index: number) => void,
  sleep: (ms: number) => Promise<void>,
  beforeWrite: () => Promise<void>,
) {
  if (!plan.methods.includes(method)) {
    throw new Error("Review the available actions again.");
  }
  const advanced = new Map<string, string | undefined>();
  for (const [index, pr] of plan.pulls.entries()) {
    progress(index);
    if (method === "close") {
      const live = await client.pull(pr.number);
      checkPull(pr, live);
      checkIndependent(live);
      await beforeWrite();
      const result = await client.pullApi(`pulls/${pr.number}`, "--method", "PATCH", "-f", "state=closed");
      if (result.number !== pr.number || result.state !== "closed" || result.merged !== false) {
        throw new Error(`GitHub did not confirm closing #${pr.number}.`);
      }
      continue;
    }
    const current = await mergeOptions(client, pr);
    if (!plan.options) {
      throw new Error("Cannot verify merge availability.");
    }
    checkPolicy(plan.options, current, method);
    // Only advance a reviewed base to the exact SHA returned by our own PUT.
    const branch = pr.baseRefName;
    const expected = advanced.has(branch) ? advanced.get(branch) : pr.baseRefOid;
    if (!expected) {
      throw new Error(`Missing merge SHA for ${branch}. Refresh and review again.`);
    }
    let live = await client.pull(pr.number);
    for (
      let retry = 0;
      advanced.has(branch) && retry < 5 && (live.mergeable === "UNKNOWN" || live.baseRefOid === pr.baseRefOid);
      retry++
    ) {
      await sleep(1000);
      live = await client.pull(pr.number);
    }
    checkPull({ ...pr, baseRefOid: expected }, live);
    checkIndependent(live);
    checkMergeStatus(live, mergeStatus(live), method);
    const activity = await client.activity(live).catch(() => null);
    const status = mergeStatus(withMergeState(live, activity), activity);
    checkMergeStatus(live, status, method);
    if (!advanced.has(branch) && (live.mergeStateStatus !== pr.mergeStateStatus || live.mergeable !== pr.mergeable)) {
      throw new Error(`#${pr.number} merge status changed. Refresh and review it again.`);
    }
    await beforeWrite();
    if (method === "queue") {
      const result = await mergeAsync(client, live, method, sleep, []);
      // Only an enqueue leaves the reviewed base intact. If it already
      // merged or is still pending, stop without retrying or claiming failure.
      if (result.status === "pending" || result.status === "merged") {
        return result.status;
      }
      if (result.status !== "enqueued") {
        throw new MergeRejected(("message" in result && result.message) || "GitHub could not queue this pull request.");
      }
    } else {
      const result = await mergeDirect(client, live, method);
      if (result.status === "pending") {
        return "pending";
      }
      advanced.set(branch, result.sha);
    }
  }
}
