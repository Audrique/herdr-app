import { expect, test } from "bun:test";

// Exercise the exact local modules embedded in each project dialog. Don't run
// real helpers (in particular, never approve hooks in a developer checkout).
async function load(file: string, names: string[], host: Record<string, unknown>) {
  const source = await Bun.file(new URL(`../defaults/shared/${file}.js`, import.meta.url)).text();
  const body = source.replace(/^import [^;]+;/gm, "").replace(/^export /gm, "");
  return new Function(...Object.keys(host), `${body}\nreturn {${names.join(",")}};`)(...Object.values(host));
}

test("popup jumps are local to Normal, visible rows and the current set of controls", async () => {
  const { DialogKeys, listIndex, neighbor } = await load("dialog-keys", ["DialogKeys", "listIndex", "neighbor"], {
    shared: (key: string) => (key === "layout" ? "main" : { sticky: true, enabled: true }),
  });
  const rows = [["name"], ["folder"], ["cancel", "save"]];
  const cx = { focus_handle: () => ({ focus() {} }), stop_propagation() {}, notify() {} };
  function dialog() {
    const keys = new DialogKeys(cx, "folder");
    const root = {
      track_focus() {
        return this;
      },
      when() {
        return this;
      },
      on_key_down: (fn: Function) => fn,
    };
    const press = keys.bind(root, (key: string) => {
      keys.field = neighbor(rows, keys.field, key);
    });
    return (key: string, extra = {}) => {
      press({ key, ...extra }, cx);
      return keys.field;
    };
  }
  const a = dialog(),
    b = dialog();
  expect(a("g")).toBe("folder");
  expect(a("g", { is_held: true })).toBe("folder");
  expect(b("g")).toBe("folder");
  expect(a("g")).toBe("name");
  expect(b("j")).toBe("save");
  expect(b("g")).toBe("save");
  expect(b("0")).toBe("cancel");
  expect(b("4", { key_char: "$", modifiers: { shift: true } })).toBe("save");
  expect(a("g", { key_char: "G", modifiers: { shift: true } })).toBe("save");
  expect(listIndex(1, "last", 3)).toBe(2);
  expect(listIndex(1, "first", 3)).toBe(0);
  expect(listIndex(0, "last", 0)).toBe(0);
});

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

test("beforeSession is an explicit script, not a coerced value or a shared sidebar secret", async () => {
  const space = { name: "Web", folder: "~/web", beforeSession: "printf 'hello'\nmake assets" };
  for (const beforeSession of [true, null, [], {}, "  ", "pwd\0echo"]) {
    expect(() => projects.validate([{ ...space, beforeSession }])).toThrow("beforeSession");
  }
  let disk = "";
  const published: unknown[] = [];
  const { saveProjects } = await load("projects", ["saveProjects"], {
    appHome: () => "/app",
    home: () => "/home/test",
    writeTextFile: (_path: string, value: string) => {
      disk = value;
    },
    setShared: (_key: string, value: unknown) => published.push(value),
  });
  await saveProjects([space], null);
  expect(JSON.parse(disk)).toEqual([space]);
  expect(published).toEqual([[{ name: "Web", folder: "~/web" }]]);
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
