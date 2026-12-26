import { exec } from "herdr";

interface Approval {
  state: string;
  commands: Array<{ name?: string; phase: string; approved: boolean; template: unknown }>;
}
interface Worktree {
  path?: string;
  base_branch?: string;
  created_branch?: boolean;
  branch?: string;
}

export async function localBranches(cwd: string) {
  const { code, stdout, stderr } = await exec("git", ["for-each-ref", "--format=%(refname:strip=2)", "refs/heads"], {
    cwd,
  });
  if (code !== 0) {
    throw new Error(stderr.trim() || "Cannot list local branches");
  }
  return stdout.split("\n");
}

export class ApprovalRequired extends Error {
  declare cwd: string;
  declare commands: Approval["commands"];

  constructor(cwd: string, commands: Approval["commands"]) {
    super("Review Worktrunk commands");
    this.cwd = cwd;
    this.commands = commands;
  }
}

function worktrunk(cwd: string, branch?: string, base?: string) {
  return async <T = string>(...args: Array<string>): Promise<T> => {
    const { code, stdout, stderr } = await exec("wt", args, { cwd, timeout: 600_000 });
    let value: string | Worktree = stdout.trim();
    if (args.includes("--format") && value) {
      try {
        value = JSON.parse(value);
      } catch {
        throw new Error(`Invalid wt ${args[0]} JSON. Check ${branch} from ${base ?? "the default branch"} in ${cwd}.`);
      }
    }
    if (code !== 0) {
      // A failed pre-start can leave the checkout behind and still return JSON.
      const detail =
        args[0] === "switch"
          ? `${(value as Worktree)?.path || branch} (base ${(value as Worktree)?.base_branch || base}): `
          : "";
      throw new Error(detail + (stderr.trim().split("\n↳")[0] || `wt ${args[0]} failed (${code})`));
    }
    return value as T;
  };
}

export async function prepareWorktree(cwd: string, review?: ApprovalRequired | null) {
  const wt = worktrunk(cwd);
  const list = () => wt<Approval>("config", "approvals", "list", "--format", "json");
  let approvals = await list();
  if (approvals?.state === "approval_required" && Array.isArray(approvals.commands) && approvals.commands.length) {
    // add approves the whole project, including aliases. Recheck the exact set shown.
    if (review?.cwd !== cwd || JSON.stringify(review.commands) !== JSON.stringify(approvals.commands)) {
      throw new ApprovalRequired(cwd, approvals.commands);
    }
    await wt("config", "approvals", "add", "--yes");
    approvals = await list();
  }
  if (!["approved", "no_commands"].includes(approvals?.state)) {
    throw new Error(`Cannot verify Worktrunk approvals in ${cwd}`);
  }
}

export async function createWorktree(
  cwd: string,
  branch: string,
  base: string | undefined,
  review?: ApprovalRequired | null,
) {
  await prepareWorktree(cwd, review);
  const wt = worktrunk(cwd, branch, base);
  // switch waits for pre-* hooks only. Never hand off a checkout with setup still running.
  const hooks = await wt<Array<{ type: string }>>("hook", "show", "--format", "json");
  if (!Array.isArray(hooks) || hooks.some((h) => ["post-start", "post-switch"].includes(h.type))) {
    throw new Error(
      "Cannot verify background hooks. Use pre-start for blocking setup or create the worktree manually.",
    );
  }
  base ??= await wt<string>("config", "state", "default-branch", "get");
  for (const ref of [branch, base]) {
    const check = await exec("git", ["check-ref-format", "--branch", ref], { cwd });
    if (ref === "@" || check.code !== 0 || check.stdout.trim() !== ref) {
      throw new Error(`Invalid branch name: ${ref}`);
    }
  }
  if ((await exec("git", ["show-ref", "--verify", "--quiet", `refs/heads/${base}`], { cwd })).code !== 0) {
    throw new Error(`No local base branch ${base}. Set base in spaces.json.`);
  }

  const tree = await wt<Worktree>("switch", "--create", branch, "--base", base, "--no-cd", "--format", "json");
  const path = tree?.path;
  const detail = `${path || branch} (base ${tree?.base_branch || base})`;
  if (tree?.created_branch !== true || tree.branch !== branch || tree.base_branch !== base || !path?.startsWith("/")) {
    throw new Error(`Unexpected wt result for ${branch} from ${base}. Check ${detail}.`);
  }
  const head = await exec("git", ["symbolic-ref", "HEAD"], { cwd: path });
  if (head.code !== 0 || head.stdout.trim() !== `refs/heads/${branch}`) {
    throw new Error(`Check branch ${branch} at ${detail}`);
  }
  return path;
}
