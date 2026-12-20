import type { Detail, FileChange, Anchor, Draft, Pull, Comment } from "../../types/pulls.js";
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
const summary = "number,title,author,isDraft,headRefName,headRepository,baseRefName,url";
const detail = `${summary},body,state,headRefOid,baseRefOid,changedFiles,additions,deletions`;

function check<P extends Pull>(pr: P, repo: string, number: number) {
  if (
    !Number.isSafeInteger(number) ||
    number < 1 ||
    pr.number !== number ||
    pr.url.toLowerCase() !== urlFor(repo, number).toLowerCase()
  )
    throw new Error("GitHub returned a different PR. Check origin.");
  return pr;
}

export async function discover(exec: typeof import("herdr").exec, cwd: string) {
  const remote = await exec("git", ["remote", "get-url", "origin"], { cwd });
  if (remote.code) throw new Error("Open a Git checkout with a GitHub origin.");
  const branch = await exec("git", ["branch", "--show-current"], { cwd });
  return { repo: origin(remote.stdout), branch: branch.code ? null : branch.stdout.trim() };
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
    gh<T>(["api", "--hostname", "github.com", `repos/${repo}/${path}`, ...args]);
  const pull = async (number: number) =>
    check(
      await gh<Detail>(["pr", "view", String(number), "--repo", `github.com/${repo}`, "--json", detail]),
      repo,
      number,
    );
  async function verify(pr: Detail) {
    const live = await pull(pr.number);
    if (live.headRefOid !== pr.headRefOid || live.baseRefOid !== pr.baseRefOid)
      throw new Error("The diff changed. Refresh and review it again.");
  }
  return {
    async list() {
      const items = await gh<Pull[]>([
        "pr",
        "list",
        "--repo",
        `github.com/${repo}`,
        "--limit",
        "100",
        "--json",
        summary,
      ]);
      return items.map((item) => check(item, repo, item.number));
    },
    pull,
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
      return [...general, ...inline].sort((a, b) => a.created_at.localeCompare(b.created_at));
    },
    async post(pr: Detail, draft: Draft) {
      const { anchor, body } = draft;
      if (!body.trim()) throw new Error("Empty comment.");
      if (anchor && !matches(anchor, pr)) throw new Error("Draft belongs to an older diff.");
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
      );
    },
  };
}

export function matches(anchor: Anchor, pr: Detail) {
  return anchor.head === pr.headRefOid && anchor.base === pr.baseRefOid;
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
      line: removed ? left : right,
      head: pr.headRefOid,
      base: pr.baseRefOid,
    };
    if (!removed) right++;
    if (text[0] !== "+") left++;
    return { text, anchor };
  });
}
