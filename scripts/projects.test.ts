import { expect, test } from "bun:test";

// Exercise the exact local modules embedded in each project dialog. Don't run
// real helpers (in particular, never approve hooks in a developer checkout).
async function load(file: string, names: string[], host: Record<string, unknown>) {
  const source = await Bun.file(new URL(`../defaults/shared/${file}.js`, import.meta.url)).text();
  const body = source.replace(/^import [^;]+;/gm, "").replace(/^export /gm, "");
  return new Function(...Object.keys(host), `${body}\nreturn {${names.join(",")}};`)(...Object.values(host));
}

const projects = await load("projects", ["validate", "startupTabs", "groupSessions"], {
  home: () => "/home/test",
  shared: (key: string) => (key === "nix-whistle.folded-projects" ? ["/home/test/app"] : null),
});

test("explicit project follows an external checkout; otherwise the deepest local folder wins", () => {
  const spaces = [
    { name: "App", folder: "~/app" },
    { name: "Nested", folder: "~/app/sub" },
  ];
  const rows = [
    { w: { folder: "/tmp/worktree", project: "/home/test/app" } },
    { w: { folder: "/home/test/app/sub/src" } },
    { w: { folder: "/home/test/application" } },
    { w: { folder: "/home/test/app", machine: "remote" } },
  ];
  const [app, nested, other] = projects.groupSessions(spaces, rows);
  expect(app.folded).toBe(true);
  expect(app.sessions).toEqual([rows[0]]);
  expect(nested.sessions).toEqual([rows[1]]);
  expect(other.sessions).toEqual(rows.slice(2));
  expect(() => projects.validate([...spaces, { name: "Alias", folder: "/home/test/app/sub/.." }])).toThrow("already");
});

test("startup overrides remain literal argv and reject malformed panes and models", () => {
  const tabs = [{ split: "down", panes: [[], ["echo", "$HOME", "a b"]] }];
  expect(projects.startupTabs({ tabs, startup: "agent" })).toEqual(tabs);
  expect(projects.startupTabs({ startup: "agent+nvim", agent: "codex", model: "gpt-5" })).toEqual([
    {
      panes: [
        ["codex", "--no-daemon", "--model", "gpt-5"],
        ["nvim", "."],
      ],
    },
  ]);
  expect(() => projects.startupTabs({ tabs: [{ panes: [["ls", "bad\0arg"]] }] })).toThrow("argv");
  expect(() => projects.startupTabs({ startup: "agent", model: "--flag" })).toThrow("model");
});

test("stale Worktrunk reviews never approve a different hook set, and background setup blocks switch", async () => {
  const calls: string[] = [];
  let approved = false;
  const commands = ["just setup"];
  const { createWorktree, ApprovalRequired } = await load("worktree", ["createWorktree", "ApprovalRequired"], {
    exec: async (bin: string, args: string[]) => {
      const command = [bin, ...args].join(" ");
      calls.push(command);
      if (command === "wt config approvals add --yes") approved = true;
      const result = command.startsWith("wt hook show")
        ? [{ type: "post-start" }]
        : { state: approved ? "approved" : "approval_required", commands };
      return { code: 0, stdout: JSON.stringify(result) };
    },
  });
  const run = (review: string[]) => createWorktree("/project", "next", "main", { cwd: "/project", commands: review });
  await expect(run(["old setup"])).rejects.toBeInstanceOf(ApprovalRequired);
  expect(approved).toBe(false);
  await expect(run(commands)).rejects.toThrow("background hooks");
  expect(calls.filter((s) => s.startsWith("wt config approvals list"))).toHaveLength(3);
  expect(calls.some((s) => s.startsWith("wt switch"))).toBe(false);
});
