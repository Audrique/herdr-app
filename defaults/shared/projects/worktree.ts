import { exec } from "herdr";
import { isArray, isObject, parseJson } from "../json.js";
import type { Json } from "../json.js";

interface Command {
  name?: string | null;
  phase: string;
  approved: boolean;
  template: Json;
}

export interface Review {
  cwd: string;
  commands: Array<Command>;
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

function checkoutLabel(tree: Json, branch: string, base: string) {
  const path = isObject(tree) && typeof tree.path === "string" && tree.path ? tree.path : branch;
  const from = isObject(tree) && typeof tree.base_branch === "string" && tree.base_branch ? tree.base_branch : base;
  return `${path} (base ${from})`;
}

async function wt(cwd: string, args: Array<string>, checkout?: { branch: string; base: string }) {
  const { code, stdout, stderr } = await exec("wt", args, { cwd, timeout: 600_000 });
  const result = stdout.trim();
  if (code === 0) {
    return result;
  }
  // A failed pre-start can leave the checkout behind and still return JSON.
  let detail = "";
  if (checkout) {
    let tree: Json = null;
    try {
      tree = parseJson(result);
    } catch {
      // Keep wt's own diagnostic and identify the requested branch.
    }
    detail = checkoutLabel(tree, checkout.branch, checkout.base) + ": ";
  }
  throw new Error(detail + (stderr.trim().split("\n↳")[0] || `wt ${args[0]} failed (${code})`));
}

async function wtJson(cwd: string, args: Array<string>, checkout?: { branch: string; base: string }) {
  const result = await wt(cwd, [...args, "--format", "json"], checkout);
  try {
    return parseJson(result);
  } catch (error) {
    const detail = checkout ? ` Check ${checkout.branch} from ${checkout.base} in ${cwd}.` : "";
    throw new Error(`Invalid wt ${args[0]} JSON.${detail}`, { cause: error });
  }
}

function command(value: unknown): value is Command {
  return (
    isObject(value) &&
    typeof value.phase === "string" &&
    value.phase.length > 0 &&
    (value.name === undefined || value.name === null || typeof value.name === "string") &&
    typeof value.approved === "boolean" &&
    value.template !== undefined &&
    value.template !== null
  );
}

async function pendingCommands(cwd: string): Promise<Array<Command>> {
  const result = await wtJson(cwd, ["config", "approvals", "list"]);
  if (isObject(result) && isArray(result.commands)) {
    const commands: Array<Command> = [];
    for (const entry of result.commands) {
      if (!command(entry)) {
        throw new Error(`Invalid Worktrunk command in ${cwd}`);
      }
      commands.push(entry);
    }
    if (result.state === "no_commands" && commands.length === 0) {
      return [];
    }
    if (result.state === "approved" && commands.every((c) => c.approved)) {
      return [];
    }
    if (result.state === "approval_required" && commands.some((c) => !c.approved)) {
      return commands;
    }
  }
  throw new Error(`Cannot verify Worktrunk approvals in ${cwd}`);
}

export async function prepareWorktree(cwd: string, review?: Review | null): Promise<Review | undefined> {
  const commands = await pendingCommands(cwd);
  if (!commands.length) {
    return;
  }
  // add approves the whole project, including aliases. Recheck the exact set shown.
  if (review?.cwd !== cwd || JSON.stringify(review.commands) !== JSON.stringify(commands)) {
    return { cwd, commands };
  }
  await wt(cwd, ["config", "approvals", "add", "--yes"]);
  if ((await pendingCommands(cwd)).length) {
    throw new Error(`Cannot verify Worktrunk approvals in ${cwd}`);
  }
}

export async function createWorktree(cwd: string, branch: string, base: string | undefined, review?: Review | null) {
  const pending = await prepareWorktree(cwd, review);
  if (pending) {
    return pending;
  }
  // switch waits for pre-* hooks only. Never hand off a checkout with setup still running.
  const hooks = await wtJson(cwd, ["hook", "show"]);
  if (
    !isArray(hooks) ||
    hooks.some(
      (h) =>
        !isObject(h) || typeof h.type !== "string" || !h.type || h.type === "post-start" || h.type === "post-switch",
    )
  ) {
    throw new Error(
      "Cannot verify background hooks. Use pre-start for blocking setup or create the worktree manually.",
    );
  }
  base ??= await wt(cwd, ["config", "state", "default-branch", "get"]);
  for (const ref of [branch, base]) {
    const check = await exec("git", ["check-ref-format", "--branch", ref], { cwd });
    if (ref === "@" || check.code !== 0 || check.stdout.trim() !== ref) {
      throw new Error(`Invalid branch name: ${ref}`);
    }
  }
  if ((await exec("git", ["show-ref", "--verify", "--quiet", `refs/heads/${base}`], { cwd })).code !== 0) {
    throw new Error(`No local base branch ${base}. Set base in spaces.json.`);
  }

  const tree = await wtJson(cwd, ["switch", "--create", branch, "--base", base, "--no-cd"], { branch, base });
  const detail = checkoutLabel(tree, branch, base);
  if (
    !isObject(tree) ||
    tree.created_branch !== true ||
    tree.branch !== branch ||
    tree.base_branch !== base ||
    typeof tree.path !== "string" ||
    !tree.path.startsWith("/")
  ) {
    throw new Error(`Unexpected wt result for ${branch} from ${base}. Check ${detail}.`);
  }
  const { path } = tree;
  const head = await exec("git", ["symbolic-ref", "HEAD"], { cwd: path });
  if (head.code !== 0 || head.stdout.trim() !== `refs/heads/${branch}`) {
    throw new Error(`Check branch ${branch} at ${detail}`);
  }
  return path;
}
