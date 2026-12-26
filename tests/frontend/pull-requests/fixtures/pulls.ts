import { patchRows } from "../../../../defaults/mods/prs/review/patch.ts";
import { urlFor } from "../../../../defaults/shared/projects/checkout.ts";

export const repo = "Owner/Repo";

export function pull(number: number, head: string, base: string, source = repo) {
  return {
    number,
    url: urlFor(repo, number),
    title: "untrusted title",
    isDraft: false,
    state: "OPEN",
    changedFiles: 4,
    additions: 19,
    deletions: 5,
    body: "untrusted body",
    headRepository: { nameWithOwner: source },
    headRefName: head,
    baseRefName: base,
    headRefOid: "123456789",
    baseRefOid: "abcdef012",
  };
}

export function rest(pr: ReturnType<typeof pull>) {
  return {
    number: pr.number,
    html_url: pr.url,
    draft: pr.isDraft,
    changed_files: pr.changedFiles,
    additions: pr.additions,
    deletions: pr.deletions,
    title: pr.title,
    body: pr.body,
    state: "open",
    mergeable: true,
    mergeable_state: "clean",
    head: { ref: pr.headRefName, sha: pr.headRefOid, repo: { full_name: pr.headRepository.nameWithOwner } },
    base: { ref: pr.baseRefName, sha: pr.baseRefOid },
  };
}

export const parent = pull(10, "parent", "master");

export const pr = pull(11, "topic", "parent");

export const child = pull(12, "child", "topic");

export const fork = pull(13, "topic", "parent", "Elsewhere/repo");

export const patch = "@@ -3,3 +4,3 @@\n one\n-old\n+new\n two\n@@ -30 +90 @@\n-old\n\\ No newline at end of file\n+new";

export const file = { filename: "@some path", patch, status: "modified", additions: 2, deletions: 2 };

const firstChange = patchRows(pr, file)[2].anchor;

if (!firstChange) {
  throw new Error("Missing inline anchor in fixture");
}

export const anchor = firstChange;

export const draft = { id: "local", anchor, body: "@not-a-file\n$(not a command) {owner}" };

export function store() {
  const data = new Map<string, string>();
  return {
    getItem: (key: string) => data.get(key) ?? null,
    setItem: (key: string, value: string) => data.set(key, value),
  };
}
