import type { Detail, MergePolicy, Stack } from "../../types/pulls.js";
import type { github } from "./github.js";
import { mergeStatus } from "./github.js";

type Client = ReturnType<typeof github>;
export const mergeMethods = {
  merge: "Create a merge commit",
  squash: "Squash and merge",
  rebase: "Rebase and merge",
  queue: "Add to merge queue",
};
export interface MergeOptions {
  policy: MergePolicy;
  queue: boolean | null;
}

export async function mergeOptions(client: Client, target: Detail): Promise<MergeOptions> {
  const [policy, queue] = await Promise.all([
    client.policy(),
    client.queue(target.stack?.base.ref ?? target.baseRefName).catch(() => null),
  ]);
  return { policy, queue };
}

export function methodsFor({ policy, queue }: MergeOptions, queueOnly = false) {
  if (policy.archived || policy.permissions?.push === false) return [];
  const methods: (keyof typeof mergeMethods)[] = [];
  if (!queue && !queueOnly) {
    if (policy.allow_merge_commit !== false) methods.push("merge");
    if (policy.allow_squash_merge !== false) methods.push("squash");
    if (policy.allow_rebase_merge !== false) methods.push("rebase");
  }
  if (queue) methods.push("queue");
  return methods;
}

export function branchCleanup(policy: MergePolicy, layers: Detail[]) {
  const active = layers.filter((pr) => pr.state === "OPEN");
  if (active.some((pr) => pr.headRepository?.nameWithOwner?.toLowerCase() !== policy.full_name.toLowerCase()))
    return "For forks, cleanup depends on the source repository and write access there.";
  if (active.some((pr) => pr.headRefName === policy.default_branch))
    return "GitHub keeps the default branch. Other branches follow repository rules.";
  if (policy.delete_branch_on_merge === true)
    return "GitHub auto-deletes eligible remote branches after merge. Protected branches may remain.";
  if (policy.delete_branch_on_merge === false) return "GitHub keeps remote branches after merge.";
  return "Remote branch cleanup setting unavailable.";
}

export type PullAction =
  | { kind: "merge"; layers: Detail[]; method: keyof typeof mergeMethods; options: MergeOptions }
  | { kind: "append"; stack: number; layers: Detail[] }
  | { kind: "create"; layers: Detail[] };

// GitHub also merges every open lower layer of a native stack. Require the
// complete prefix in this session so none can be included without review.
// A suggested stack has no such behavior. Its PRs target individual branches.
export function mergeLayers(pr: Detail, stack?: Stack) {
  const native = pr.stack;
  if (!native || native.position === 1) return [pr];
  if (!stack || stack.number !== native.number) return [];
  const lower = stack.layers.filter((layer) => layer.position < native.position).reverse();
  if (lower.length !== native.position - 1) return [];
  return [...lower.map((layer) => layer.pr), pr];
}

type MergeResult = { status: string; details: { uuid?: string; message?: string } };

async function mergeAsync(
  client: Client,
  pr: Detail,
  method: keyof typeof mergeMethods,
  sleep: (ms: number) => Promise<void>,
) {
  const path = `pulls/${pr.number}/merge-async`;
  const options =
    method === "queue"
      ? ["-f", "merge_action=merge_queue"]
      : ["-f", "merge_action=direct_merge", "-f", `merge_method=${method}`];
  let result = await client.pullApi<MergeResult>(path, "--method", "PUT", "-f", `sha=${pr.headRefOid}`, ...options);
  // A 202 accepts work but doesn't establish that branch protection passed.
  // Never resend the PUT, even if polling times out.
  if (result.status === "pending") {
    const uuid = result.details.uuid;
    if (!uuid || !/^[a-f0-9-]{36}$/i.test(uuid)) throw new Error("Missing GitHub merge request ID.");
    for (let attempt = 0; attempt < 5 && result.status === "pending"; attempt++) {
      await sleep(1000);
      result = await client.pullApi<MergeResult>(`${path}/${uuid}`);
    }
  }
  if (result.status === "merged") return `Merged through #${pr.number}.`;
  if (result.status === "enqueued") return `#${pr.number} is in the merge queue.`;
  if (result.status === "pending") return `Merge pending for #${pr.number}. Check GitHub for the result.`;
  throw new Error(result.details.message || "GitHub could not merge this pull request.");
}

export async function publishAction(client: Client, action: PullAction, sleep: (ms: number) => Promise<void>) {
  const { layers } = action;
  const target = layers.at(-1);
  if (!target || (action.kind === "merge" && layers.length !== (target.stack?.position ?? 1)))
    throw new Error("Review all lower layers before merging.");
  if (action.kind === "merge") {
    const current = await mergeOptions(client, target);
    const { policy } = action.options;
    if (
      policy.id !== current.policy.id ||
      policy.default_branch !== current.policy.default_branch ||
      policy.delete_branch_on_merge !== current.policy.delete_branch_on_merge ||
      !methodsFor(action.options).includes(action.method) ||
      !methodsFor(current).includes(action.method)
    )
      throw new Error("GitHub merge settings changed. Review the available methods again.");
  }
  // Check the current tip last when appending, or the target last when
  // merging. Never use an Overview or list cache for this preflight.
  const checks = action.kind === "append" ? [...layers.slice(1), layers[0]] : layers;
  for (const pr of checks) {
    const live = await client.pull(pr.number);
    if (
      pr.url !== live.url ||
      !pr.headRefOid ||
      !pr.baseRefOid ||
      live.headRefOid !== pr.headRefOid ||
      live.baseRefOid !== pr.baseRefOid ||
      live.headRefName !== pr.headRefName ||
      live.baseRefName !== pr.baseRefName ||
      live.headRepository.nameWithOwner !== pr.headRepository?.nameWithOwner ||
      live.stack?.number !== pr.stack?.number ||
      live.stack?.position !== pr.stack?.position ||
      live.stack?.size !== pr.stack?.size ||
      live.stack?.base.ref !== pr.stack?.base.ref ||
      live.state !== pr.state ||
      live.isDraft !== pr.isDraft
    )
      throw new Error(`#${pr.number} changed. Refresh and review it again.`);
    if (action.kind === "merge" && live.state === "OPEN") {
      const status = mergeStatus(live);
      if (status.methods === "none" || (status.methods === "queue" && action.method !== "queue"))
        throw new Error(`#${pr.number} · ${status.label}. ${status.reason}`);
      if (live.mergeStateStatus !== pr.mergeStateStatus || live.mergeable !== pr.mergeable)
        throw new Error(`#${pr.number} merge status changed. Refresh and review it again.`);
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
    )
      throw new Error("Review the open PRs and their branch order again.");
    if (
      append &&
      (!Number.isSafeInteger(action.stack) ||
        action.stack < 1 ||
        tip.stack?.number !== action.stack ||
        tip.stack.position !== tip.stack.size)
    )
      throw new Error("The current stack tip changed. Refresh and review it again.");
    const stack = await client.pullApi<{ number: number; pull_requests?: { number: number }[] }>(
      append ? `stacks/${action.stack}/add` : "stacks",
      "--method",
      "POST",
      ...additions.flatMap((pr) => ["-F", `pull_requests[]=${pr.number}`]),
    );
    if (!Number.isSafeInteger(stack.number) || stack.number < 1) throw new Error("Missing GitHub stack number.");
    if (append) {
      const offset = tip.stack!.position - 1;
      if (
        stack.number !== action.stack ||
        stack.pull_requests?.length !== offset + layers.length ||
        layers.some((layer, i) => stack.pull_requests?.[offset + i]?.number !== layer.number)
      )
        throw new Error("GitHub did not confirm the expected stack order.");
      return `Added ${additions.length} PR${additions.length === 1 ? "" : "s"} to GitHub stack #${stack.number}.`;
    }
    if (
      stack.pull_requests &&
      (stack.pull_requests.length !== layers.length ||
        layers.some((layer, i) => stack.pull_requests?.[i]?.number !== layer.number))
    )
      throw new Error("GitHub did not confirm the expected stack order.");
    return `Created GitHub stack #${stack.number}.`;
  }
  const pr = target;
  if (
    pr.state !== "OPEN" ||
    layers.some((layer) => layer.state !== "MERGED" && (layer.state !== "OPEN" || layer.isDraft))
  )
    throw new Error("Every unmerged layer must be open and ready for review.");
  if (pr.stack || action.method === "queue") return mergeAsync(client, pr, action.method, sleep);
  const result = await client.pullApi<{ merged: boolean; message?: string }>(
    `pulls/${pr.number}/merge`,
    "--method",
    "PUT",
    "-f",
    `sha=${pr.headRefOid}`,
    "-f",
    `merge_method=${action.method}`,
  );
  if (!result.merged) throw new Error(result.message || "GitHub could not merge this pull request.");
  return `Merged #${pr.number} into ${pr.baseRefName}.`;
}
