import { lstatSync, readFileSync } from "node:fs";
import { resolve } from "node:path";

interface Hit {
  path: string;
  line: number;
  previous?: string;
}

// Advisory only. A matching run can be a repeated decision or just a pair of
// similarly styled controls. Only a reader can tell whether they share an owner.
export function repeatedBlocks(files: Iterable<[string, string]>, size = 10) {
  const groups = new Map<string, Array<Hit>>();
  for (const [path, content] of files) {
    const rows = content
      .split("\n")
      .map((text, index) => ({ text: text.trim(), line: index + 1 }))
      .filter(({ text }) => !text.startsWith("//") && /[a-zA-Z_]/.test(text));
    for (let i = 0; i + size <= rows.length; i++) {
      const key = rows
        .slice(i, i + size)
        .map((row) => row.text)
        .join("\n");
      const hit = { path, line: rows[i].line, previous: rows[i - 1]?.text };
      const group = groups.get(key);
      if (group) {
        group.push(hit);
      } else {
        groups.set(key, [hit]);
      }
    }
  }
  const matches: Array<Array<string>> = [];
  for (const hits of groups.values()) {
    const [first] = hits;
    // Windows inside a longer match all have the same predecessor.
    if (hits.length > 1 && (!first.previous || hits.some((hit) => hit.previous !== first.previous))) {
      matches.push(hits.map((hit) => `${hit.path}:${hit.line}`));
    }
  }
  return matches;
}

function* sources(): IterableIterator<[string, string]> {
  const cwd = resolve(import.meta.dir, "../..");
  const files = Bun.spawnSync(
    [
      "git",
      "ls-files",
      "-z",
      "--deduplicate",
      "--cached",
      "--others",
      "--exclude-standard",
      "--",
      "src/*.rs",
      "crates/*.rs",
      "defaults/*.ts",
      "defaults/*.mts",
    ],
    { cwd },
  );
  if (!files.success) {
    throw new Error(files.stderr.toString());
  }
  for (const path of files.stdout.toString().split("\0")) {
    const file = resolve(cwd, path);
    if (path && lstatSync(file, { throwIfNoEntry: false })?.isFile()) {
      yield [path, readFileSync(file, "utf8")];
    }
  }
}

if (import.meta.main) {
  const prefixes = Bun.argv.slice(2);
  for (const group of repeatedBlocks(sources())) {
    if (!prefixes.length || group.some((location) => prefixes.some((path) => location.startsWith(path)))) {
      console.log(group.join("  "));
    }
  }
}
