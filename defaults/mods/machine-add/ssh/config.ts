import { exec, home, readTextFile } from "herdr";

export interface Host {
  alias: string;
  aliases: Array<string>;
  hostname: string | null;
  user: string | null;
}

// An Include's files, as ssh finds them: ~ is home, a relative path is
// under ~/.ssh, and a pattern matches files (through sh; none where there's no sh).
async function includeFiles(value: string) {
  const paths = (value.match(/"[^"]*"|\S+/g) ?? [])
    .map((p) => p.replaceAll(/^"|"$/g, ""))
    .map((p) =>
      p.startsWith("~/")
        ? `${home()}/${p.slice(2)}`
        : p.startsWith("/") || /^[a-z]:[\\/]/i.test(p)
          ? p
          : `${home()}/.ssh/${p}`,
    );
  const files = [];
  for (const p of paths) {
    if (!/[*?[]/.test(p)) {
      files.push(p);
      continue;
    }
    // From a Windows program, Git's sh gets the pattern already expanded, one
    // argument per file, unless a space made it quoted: then sh expands it, and
    // takes a backslash as an escape. So read every argument, never split one
    // at its spaces, and give sh slashes.
    const glob = /^[a-z]:/i.test(p) ? p.replaceAll("\\", "/") : p;
    const r = await exec("sh", [
      "-c",
      String.raw`IFS=; for p in "$@"; do for f in $p; do [ -f "$f" ] && printf "%s\n" "$f"; done; done`,
      "sh",
      glob,
    ]).catch(() => null);
    files.push(...(r?.stdout ?? "").split("\n").filter(Boolean));
  }
  return files;
}

// Host entries people can pick: named ones, not patterns, from the file
// and the files it includes (ssh stops 16 deep).
export async function parseConfig(text: string | null, hosts: Array<Host> = [], depth = 0): Promise<Array<Host>> {
  let cur: Host | null = null;
  for (const raw of (text ?? "").split("\n")) {
    const m = raw.trim().match(/^([^\s#=]+)\s*=?\s*(.*)$/);
    if (!m) {
      continue;
    }
    const [key, value] = [m[1].toLowerCase(), m[2].trim()];
    if (key === "host" || key === "match") {
      const names =
        key === "host"
          ? value
              .split(/\s+/)
              .filter((h) => h && !/[*?!]/.test(h) && !hosts.some((x) => x.alias === h || x.aliases.includes(h)))
          : [];
      cur = names.length ? { alias: names[0], aliases: names.slice(1), hostname: null, user: null } : null;
      if (cur) {
        hosts.push(cur);
      }
    } else if (key === "include" && depth < 16) {
      for (const f of await includeFiles(value)) {
        await parseConfig(await readTextFile(f).catch(() => null), hosts, depth + 1);
      }
    } else if (cur && key === "hostname") {
      cur.hostname = value;
    } else if (cur && key === "user") {
      cur.user = value;
    }
  }
  return hosts;
}
