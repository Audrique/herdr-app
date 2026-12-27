import type { exec as execute } from "herdr";

// Keep repository discovery local. Never run gh against an arbitrary host from
// a checkout, or let its default repository change a review's destination.
export function origin(url: string) {
  const match =
    /^(?:https:\/\/github\.com\/|(?:ssh:\/\/)?git@github\.com[:/])([a-z0-9-]+\/[a-z0-9_.-]+?)(?:\.git)?\/?$/i.exec(
      url.trim(),
    );
  if (!match || /\/\.{1,2}$/.test(match[1])) {
    throw new Error("Expected a github.com origin (SSH or HTTPS).");
  }
  return match[1];
}

export const urlFor = (repo: string, number: number) => `https://github.com/${repo}/pull/${number}`;

export async function discover(exec: typeof execute, cwd: string) {
  const remote = await exec("git", ["remote", "get-url", "origin"], { cwd });
  if (remote.code) {
    throw new Error("Open a Git checkout with a GitHub origin.");
  }
  return origin(remote.stdout);
}

export async function discoverCheckout(exec: typeof execute, cwd: string) {
  const repo = await discover(exec, cwd);
  const branch = await exec("git", ["branch", "--show-current"], { cwd });
  return { repo, branch: branch.code ? null : branch.stdout.trim() };
}
