import type { exec } from "herdr";
import type { Detail, MergePolicy } from "../../../types/pulls.js";
import type { github } from "./client.js";
import { checkPull, completePrefix } from "./mutations.js";

type Run = typeof exec;
const oid = /^[0-9a-f]{40}$/;
const branch = (name: string) => `refs/heads/${name}`;

export function behind(pr: Detail) {
  return pr.state === "OPEN" && (pr.mergeStateStatus === "BEHIND" || pr.stackBehind);
}

// A cascading rebase always covers the complete native stack. It never
// rewrites the trunk, the repository default, a fork or a merged branch.
export function rebaseAllowed(layers: Array<Detail>, policy: MergePolicy) {
  const tip = layers.at(-1);
  const stack = tip?.stack;
  if (
    !tip ||
    !stack ||
    stack.size !== layers.length ||
    !completePrefix(layers, tip) ||
    policy.archived ||
    policy.permissions?.push !== true
  ) {
    return false;
  }
  const names = new Set([stack.base.ref, policy.default_branch, "main", "master"]);
  return layers.every((pr, index) => {
    const parent = layers[index - 1];
    if (
      pr.state !== "OPEN" ||
      pr.mergeable === "CONFLICTING" ||
      pr.headRepository?.nameWithOwner?.toLowerCase() !== policy.full_name.toLowerCase() ||
      names.has(pr.headRefName) ||
      pr.baseRefName !== (parent?.headRefName ?? stack.base.ref) ||
      (parent && pr.baseRefOid !== parent.headRefOid)
    ) {
      return false;
    }
    names.add(pr.headRefName);
    return true;
  });
}

// Keep even inherited Git settings from redirecting the scratch repository,
// running checkout hooks or using a different remote for the push.
const isolated = [
  ...[
    "DIR",
    "WORK_TREE",
    "COMMON_DIR",
    "INDEX_FILE",
    "OBJECT_DIRECTORY",
    "ALTERNATE_OBJECT_DIRECTORIES",
    "CONFIG_PARAMETERS",
    "CONFIG",
    "TEMPLATE_DIR",
    "NAMESPACE",
    "SHALLOW_FILE",
  ].flatMap((key) => ["-u", "GIT_" + key]),
  "GIT_CONFIG_COUNT=0",
  "GIT_CONFIG_NOSYSTEM=1",
  "GIT_CONFIG_GLOBAL=/dev/null",
  "GIT_TERMINAL_PROMPT=0",
  "git",
  "-c",
  "core.hooksPath=/dev/null",
  "-c",
  "credential.helper=!gh auth git-credential",
];

export async function rebaseStack(
  client: ReturnType<typeof github>,
  layers: Array<Detail>,
  policy: MergePolicy,
  run: Run,
  cleanup: Run,
  progress: (label: string) => void,
  beforeWrite: () => Promise<void>,
) {
  const repo = policy.full_name;
  if (
    !rebaseAllowed(layers, policy) ||
    !/^[a-z0-9-]+\/[a-z0-9_.-]+$/i.test(repo) ||
    layers.some((pr) => !oid.test(pr.headRefOid) || !oid.test(pr.baseRefOid))
  ) {
    throw new Error("Cannot verify all stack branches.");
  }
  const identity = await run("git", ["var", "GIT_COMMITTER_IDENT"]);
  const author = /^([^<>\r\n]+) <([^<>\r\n]+)> /.exec(identity.stdout);
  if (identity.code || !author) {
    throw new Error("Set your Git name and email before rebasing.");
  }
  const temp = await run("mktemp", ["-d", "/tmp/herdr-rebase.XXXXXXXXXX"]);
  const cwd = temp.stdout.trim();
  if (temp.code || !/^\/tmp\/herdr-rebase\.[a-zA-Z0-9]{10}$/.test(cwd)) {
    throw new Error("Could not create an isolated checkout.");
  }
  const git = async (...args: Array<string>) => {
    const result = await run(
      "env",
      [...isolated, "-c", "user.name=" + author[1], "-c", "user.email=" + author[2], ...args],
      { cwd, timeout: 300_000 },
    );
    if (result.code !== 0) {
      throw new Error(result.stderr.trim().slice(0, 250) || "Git command failed.");
    }
    return result.stdout.trim();
  };
  try {
    await git("init", "--quiet", "--template=");
    await git("remote", "add", "origin", `https://github.com/${repo}.git`);
    const branches = [layers[0].baseRefName, ...layers.map((pr) => pr.headRefName)];
    for (const name of branches) {
      await git("check-ref-format", branch(name));
    }
    await git(
      "fetch",
      "--quiet",
      "--no-tags",
      "--no-recurse-submodules",
      "--filter=blob:none",
      "origin",
      ...branches.map((name, i) => `${branch(name)}:refs/herdr/${i}`),
    );
    const pinned = [layers[0].baseRefOid, ...layers.map((pr) => pr.headRefOid)];
    const fetched = await git("rev-parse", ...branches.map((_, i) => `refs/herdr/${i}`));
    if (fetched !== pinned.join("\n")) {
      throw new Error("Branch changed. Review the stack again.");
    }

    let base = pinned[0];
    let previousFork = "";
    const leases: Array<string> = [];
    const updates: Array<string> = [];
    const changed: Array<number> = [];
    for (const [index, pr] of layers.entries()) {
      progress(`Rebasing #${pr.number} · ${index + 1}/${layers.length}`);
      const head = pr.headRefOid;
      const fork = await git("merge-base", "--all", pr.baseRefOid, head);
      if (!oid.test(fork) || fork === head || (await git("rev-list", "--merges", "-1", `${fork}..${head}`))) {
        throw new Error(`#${pr.number} · Expected a linear branch with its own commits.`);
      }
      // After a parent was amended, a merge base alone can include
      // discarded parent commits in the child's range. Only infer an
      // older boundary within the parent after verifying both histories.
      if (
        index &&
        fork !== pr.baseRefOid &&
        (fork === previousFork ||
          (await git("merge-base", "--all", previousFork, fork)) !== previousFork ||
          !(await client.noRewrites(layers[index - 1])) ||
          !(await client.noRewrites(pr)))
      ) {
        throw new Error(`#${pr.number} · Cannot verify the previous parent revision.`);
      }
      previousFork = fork;
      if (fork === base) {
        base = head;
        continue;
      }
      // Replay only this layer onto its already-rebased parent. Keep empty
      // commits and refuse ambiguous histories instead of silently flattening.
      try {
        await git("checkout", "--quiet", "--detach", head);
        await git("rebase", "--quiet", "--empty=keep", "--reapply-cherry-picks", "--onto", base, fork);
      } catch (error) {
        const conflict = await git("diff", "--name-only", "--diff-filter=U");
        if (conflict) {
          throw new Error(`#${pr.number} · Conflict in ${conflict.split("\n")[0]}`, { cause: error });
        }
        throw error;
      }
      base = await git("rev-parse", "--verify", "HEAD");
      if (!oid.test(base)) {
        throw new Error(`#${pr.number} · Missing rebased revision.`);
      }
      const ref = branch(pr.headRefName);
      leases.push(`--force-with-lease=${ref}:${head}`);
      changed.push(pr.number);
      updates.push(`${base}:${ref}`);
    }
    if (!updates.length) {
      return { note: "Already up to date", changed };
    }

    progress("Checking branches…");
    const current = await client.policy();
    if (current.id !== policy.id || !rebaseAllowed(layers, current)) {
      throw new Error("Repository settings changed.");
    }
    for (const pr of layers) {
      checkPull(pr, await client.pull(pr.number));
    }
    await beforeWrite();
    progress("Pushing stack…");
    // All updates must pass their original per-ref leases in the same
    // transaction. No retry, partial push or update to the base branch.
    await git("push", "--atomic", "--porcelain", ...leases, "origin", ...updates);
    return { note: `Rebased ${updates.length} PR${updates.length === 1 ? "" : "s"}`, changed };
  } finally {
    // Cleanup must run even after the originating session has closed.
    await cleanup("rm", ["-rf", "--", cwd]).catch(() => undefined);
  }
}
