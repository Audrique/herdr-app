import { listIndex, neighbor } from "../../../defaults/shared/input/selection.ts";
import { installedFunctions, mountInstalled } from "../fixtures/mount";
import { element } from "../fixtures/elements";
import type { Element } from "../fixtures/elements";
import type { World } from "../../../defaults/addons/nix-whistle/model.ts";
import { baseWorld } from "../fixtures/whistle";
import type { groupSessions as groupLocations } from "../../../defaults/mods/sheet-side/spaces/groups.ts";
import { rejects } from "node:assert/strict";
import type {
  validate,
  startupTabs,
  saveProjects as savePlans,
  STANDALONE,
} from "../../../defaults/shared/projects/configuration.ts";
import type { createWorktree as create } from "../../../defaults/shared/projects/worktree.ts";
import { parseJson } from "../../../defaults/shared/json.ts";
import { expect, test } from "bun:test";
import { start } from "../../../defaults/addons/nix-whistle/model";
import { step } from "../../../defaults/addons/nix-whistle/router.ts";

interface Projects {
  validate: typeof validate;
  startupTabs: typeof startupTabs;
  saveProjects: typeof savePlans;
  STANDALONE: typeof STANDALONE;
}
type Worktrees = { createWorktree: typeof create };

const path = "addons/nix-space-create/";
test("popup jumps are local to Normal, visible rows and the current set of controls", () => {
  const rows = [["name"], ["folder"], ["cancel", "save"]];
  const cx = { focus_handle: () => ({ focus() {} }), stop_propagation() {}, notify() {} };
  function dialog() {
    type Keys = { field: string; bind(root: Element, onKey: (key: string) => void): Element };
    const keys = mountInstalled<Keys>(
      path + "shared/input/dialog-keys.js",
      {
        shared: (key: string) => (key === "layout" ? "main" : { sticky: true, enabled: true }),
      },
      { name: "DialogKeys", methods: ["bind"], args: [cx, "folder"] },
    );
    const press = keys
      .bind(element(), (key) => {
        keys.field = neighbor(rows, keys.field, key);
      })
      .handler("on_key_down");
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

const projects = installedFunctions<Projects>(
  "mods/sheet-side/shared/projects/configuration.js",
  { home: () => "/home/test" },
  "validate",
  "startupTabs",
);
const { groupSessions } = installedFunctions<{ groupSessions: typeof groupLocations }>(
  "mods/sheet-side/spaces/groups.js",
  {
    home: () => "/home/test",
    shared: (key: string) => (key === "nix-whistle.folded-projects" ? ["/home/test/app"] : null),
  },
  "groupSessions",
);

test("bad project settings cannot coerce an agent, executable or model", () => {
  for (const extra of [
    { startup: ["agent"] },
    { agent: ["codex"] },
    { startup: "agent", agent: "codex", model: ["gpt-5"] },
    { startup: "agent", agent: "codex", tabs: [{ panes: [["codex"]] }], model: true },
    { tabs: [{ panes: [[42]] }] },
  ]) {
    expect(() => projects.validate([{ name: "a", folder: "/a", ...extra }])).toThrow();
  }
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
  const [app, nested, other] = groupSessions(spaces, rows);
  expect(app.folded).toBe(true);
  expect(app.sessions).toEqual([rows[0]]);
  expect(nested.sessions).toEqual([rows[1]]);
  expect(other.sessions).toEqual(rows.slice(2));
  expect(() => projects.validate([...spaces, { name: "Alias", folder: "/home/test/app/sub/.." }])).toThrow("already");
});

test("Standalone is always last and keeps folderless shells even under a saved root", () => {
  const empty = { name: "Standalone", path: null, folded: false, sessions: [] };
  expect(groupSessions([], [])).toEqual([empty]);
  const root = [{ name: "Root", folder: "/" }];
  expect(groupSessions(root, []).at(-1)).toEqual(empty);
  const shell = { w: { id: "chat", folder: "" } };
  const saved = { w: { id: "local", folder: "/home/test" } };
  const [group, standalone] = groupSessions(root, [shell, saved]);
  expect(group.sessions).toEqual([saved]);
  expect(standalone).toEqual({ ...empty, sessions: [shell] });
});

test("Standalone + opens a named session independently of the fold in both sidebar widths", async () => {
  const state = new Map<string, unknown>([["nix-whistle.folded-projects", ["/app"]]]);
  const overlays: Array<unknown> = [];
  const STANDALONE = projects.STANDALONE;
  const { groupSessions, projectHeader } = installedFunctions<{
    groupSessions: typeof groupLocations;
    projectHeader(
      group: ReturnType<typeof groupLocations>[number],
      theme: object,
      narrow: boolean,
      selected: boolean,
    ): Element;
  }>(
    "mods/sheet-side/spaces/groups.js",
    {
      shared: (key: string) => state.get(key),
      setShared: (key: string, value: unknown) => state.set(key, value),
      h_flex: element,
      div: element,
      svg: element,
      openOverlay: (overlay: unknown) => overlays.push(overlay),
    },
    "groupSessions",
    "projectHeader",
  );
  for (const narrow of [false, true]) {
    for (const folded of [false, true]) {
      const group = groupSessions([], [])[0];
      expect(group.folded).toBe(folded);
      const header = projectHeader(group, {}, narrow, false);
      let stopped = false;
      header.get("new-standalone-session").handler("on_click")(
        {},
        {
          stop_propagation: () => {
            stopped = true;
          },
        },
      );
      expect(stopped).toBe(true);
      expect(overlays.pop()).toMatchObject({
        mod: "nix-space-session",
        props: { action: "New session", target: STANDALONE },
      });
      expect(groupSessions([], [])[0].folded).toBe(folded);
      header.get("standalone-sessions").handler("on_click")({}, {});
      expect(state.get("nix-whistle.project")).toBe(STANDALONE);
      expect(state.get("nix-whistle.folded-projects")).toEqual(folded ? ["/app"] : ["/app", STANDALONE]);
    }
  }
});

test("Standalone navigation accepts creation and folds but never edits or selects a synthetic Space", async () => {
  const key = projects.STANDALONE;
  const world: World = {
    ...baseWorld,
    focused: { space: "chat", tab: "t", pane: "p", terminal: null, shown: "t1" },
    panes: [{ pane: "p", tab: "t", terminal: null, zoomed: false }],
    spaces: [{ id: "chat", tabs: [{ id: "t" }] }],
    spaceRows: ["chat"],
    spaceGroups: [
      { path: "/app", sessions: [] },
      { path: null, sessions: ["chat"] },
    ],
    project: key,
    foldedProjects: ["/app"],
  };
  const press = (key: string, extra: Partial<World> = {}) =>
    step({ ...start(), mode: "whistle", field: "spaces" }, { key }, { ...world, ...extra }).effects;
  const selected = { setShared: "nix-whistle.project", value: key } as const;
  expect(press("k", { project: null })).toContainEqual(selected);
  expect(
    press("j", {
      project: "/app",
      spaces: [],
      spaceRows: [],
      spaceGroups: [
        { path: "/app", sessions: [] },
        { path: null, sessions: [] },
      ],
    }),
  ).toContainEqual(selected);
  for (const extra of [{}, { project: null }, { project: "/app", spaceHover: key }]) {
    const overlay = press("n", extra).find((effect) => "overlay" in effect)?.overlay;
    expect(overlay).toMatchObject({ mod: "nix-space-session", props: { action: "New session", target: key } });
  }
  for (const action of ["e", "r", "x"]) {
    expect(press(action).filter((effect) => "run" in effect || "overlay" in effect)).toEqual([]);
  }
  expect(press("tab")).toContainEqual({ setShared: "nix-whistle.folded-projects", value: ["/app", key] });
  const folded = { foldedProjects: ["/app", key] };
  expect(press("shift-tab", folded)).toContainEqual({ setShared: "nix-whistle.folded-projects", value: ["/app"] });
  expect(press("G", folded)).toContainEqual(selected);
  expect(press("x", { ...folded, spaceHover: "chat" }).some((effect) => "run" in effect)).toBe(false);
  expect(press("j")).toContainEqual({ run: "space.select", args: { id: "chat" } });
  expect(press("e", { project: null }).find((effect) => "overlay" in effect)?.overlay.props).toEqual({
    action: "Edit session",
    target: "chat",
  });
});

test("startup overrides remain literal argv and reject malformed panes and models", () => {
  const tabs = [{ split: "down" as const, panes: [[], ["echo", "$HOME", "a b"]] }];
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
  const published: Array<unknown> = [];
  const { saveProjects } = installedFunctions<Pick<Projects, "saveProjects">>(
    path + "shared/projects/configuration.js",
    {
      appHome: () => "/app",
      home: () => "/home/test",
      writeTextFile: (_path: string, value: string) => {
        disk = value;
      },
      setShared: (_key: string, value: unknown) => published.push(value),
    },
    "saveProjects",
  );
  await saveProjects([space], null);
  expect(parseJson(disk)).toEqual([space]);
  expect(published).toEqual([[{ name: "Web", folder: "~/web" }]]);
});

test("stale Worktrunk reviews never approve a different hook set, and background setup blocks switch", async () => {
  const calls: Array<string> = [];
  let approved = false;
  const commands = [{ phase: "pre-start", template: "just setup", approved: false }];
  const { createWorktree } = installedFunctions<Worktrees>(
    path + "shared/projects/worktree.js",
    {
      exec: async (bin: string, args: Array<string>) => {
        const command = [bin, ...args].join(" ");
        calls.push(command);
        if (command === "wt config approvals add --yes") {
          approved = true;
        }
        const result = command.startsWith("wt hook show")
          ? [{ type: "post-start" }]
          : { state: approved ? "approved" : "approval_required", commands: commands.map((c) => ({ ...c, approved })) };
        return { code: 0, stdout: JSON.stringify(result) };
      },
    },
    "createWorktree",
  );
  const run = (review: typeof commands) =>
    createWorktree("/project", "next", "main", { cwd: "/project", commands: review });
  expect(await run([{ phase: "pre-start", template: "old setup", approved: false }])).toEqual({
    cwd: "/project",
    commands,
  });
  expect(approved).toBe(false);
  await rejects(run(commands), /background hooks/);
  expect(calls.filter((s) => s.startsWith("wt config approvals list"))).toHaveLength(3);
  expect(calls.some((s) => s.startsWith("wt switch"))).toBe(false);
});

test("a malformed hook list cannot authorize a checkout", async () => {
  for (const hooks of [[{}], [{ type: 42 }], null, [null]]) {
    const calls: Array<string> = [];
    const { createWorktree } = installedFunctions<Worktrees>(
      path + "shared/projects/worktree.js",
      {
        exec: async (bin: string, args: Array<string>) => {
          calls.push([bin, ...args].join(" "));
          const reply = args[0] === "config" ? { state: "no_commands", commands: [] } : hooks;
          return { code: 0, stdout: JSON.stringify(reply), stderr: "" };
        },
      },
      "createWorktree",
    );
    await rejects(createWorktree("/repo", "feature", "main"), /background hooks/);
    expect(calls).toHaveLength(2);
  }
});

test("malformed or inconsistent approvals cannot run hooks", async () => {
  const cmd = { phase: "pre-start", template: "true", approved: false };
  for (const result of [
    { state: "approved", commands: [cmd] },
    { state: "approval_required", commands: [{}] },
    { state: "no_commands", commands: [cmd] },
    { state: "approval_required", commands: [] },
    { state: "approved", commands: [{ ...cmd, approved: "yes" }] },
  ]) {
    const calls: Array<Array<string>> = [];
    const { createWorktree } = installedFunctions<Worktrees>(
      path + "shared/projects/worktree.js",
      {
        exec: async (_bin: string, args: Array<string>) => {
          calls.push(args);
          return { code: 0, stdout: JSON.stringify(result), stderr: "" };
        },
      },
      "createWorktree",
    );
    await rejects(createWorktree("/repo", "feature", "main"), /Worktrunk/);
    expect(calls).toEqual([["config", "approvals", "list", "--format", "json"]]);
  }
});
