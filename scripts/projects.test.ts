import { listMotion, listIndex, neighbor, ListSelection } from "../defaults/shared/selection.ts";
import { frontend } from "./frontend";
import { expect, test } from "bun:test";
import { start, step } from "../defaults/addons/nix-whistle/step.ts";

// Exercise the exact local modules embedded in each project dialog. Don't run
// real helpers (in particular, never approve hooks in a developer checkout).
async function load(file: string, names: Array<string>, host: Record<string, unknown>) {
  const source = frontend(`shared/${file}.ts`);
  const body = source.replaceAll(/^import [^;]+;/gm, "").replaceAll(/^export /gm, "");
  return new Function(...Object.keys(host), `${body}\nreturn {${names.join(",")}};`)(...Object.values(host));
}

test("popup jumps are local to Normal, visible rows and the current set of controls", async () => {
  const { DialogKeys } = await load("dialog-keys", ["DialogKeys"], {
    listMotion,
    listIndex,
    neighbor,
    ListSelection,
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

const projects = await load("projects", ["validate", "startupTabs", "groupSessions", "STANDALONE"], {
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

test("Standalone is always last and keeps folderless shells even under a saved root", () => {
  const empty = { name: "Standalone", path: null, folded: false, sessions: [] };
  expect(projects.groupSessions([], [])).toEqual([empty]);
  const root = [{ name: "Root", folder: "/" }];
  expect(projects.groupSessions(root, []).at(-1)).toEqual(empty);
  const shell = { w: { id: "chat", folder: "" } };
  const saved = { w: { id: "local", folder: "/home/test" } };
  const [group, standalone] = projects.groupSessions(root, [shell, saved]);
  expect(group.sessions).toEqual([saved]);
  expect(standalone).toEqual({ ...empty, sessions: [shell] });
});

test("Standalone + opens a named session independently of the fold in both sidebar widths", async () => {
  const state = new Map<string, unknown>([["nix-whistle.folded-projects", ["/app"]]]);
  type Click = (event: unknown, cx: unknown) => void;
  const clicks = new Map<string, Click>();
  const overlays: Array<unknown> = [];
  // Only collect handlers on the real header and button. Let styles chain as in GPUI.
  const node = () => {
    let id = "";
    return new Proxy(
      {},
      {
        get: (_target, method, el) => (value: unknown, apply: (el: unknown) => unknown) => {
          if (method === "id") {
            id = String(value);
          }
          if (method === "on_click") {
            clicks.set(id, value as Click);
          }
          return method === "when" && value ? apply(el) : el;
        },
      },
    );
  };
  const { groupSessions, projectHeader, STANDALONE } = await load(
    "projects",
    ["groupSessions", "projectHeader", "STANDALONE"],
    {
      shared: (key: string) => state.get(key),
      setShared: (key: string, value: unknown) => state.set(key, value),
      h_flex: node,
      div: node,
      svg: node,
      openOverlay: (overlay: unknown) => overlays.push(overlay),
    },
  );
  for (const narrow of [false, true]) {
    for (const folded of [false, true]) {
      clicks.clear();
      const group = groupSessions([], [])[0];
      expect(group.folded).toBe(folded);
      projectHeader(group, {}, narrow, false);
      let stopped = false;
      clicks.get("new-standalone-session")?.(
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
      clicks.get("standalone-sessions")?.({}, {});
      expect(state.get("nix-whistle.project")).toBe(STANDALONE);
      expect(state.get("nix-whistle.folded-projects")).toEqual(folded ? ["/app"] : ["/app", STANDALONE]);
    }
  }
});

test("Standalone navigation accepts creation and folds but never edits or selects a synthetic Space", async () => {
  const read = (file: string) => Bun.file(new URL(`../defaults/${file}`, import.meta.url)).text();
  const key = projects.STANDALONE;
  const world = {
    sticky: true,
    inputMode: "whistle",
    now: 1,
    platform: "linux",
    folder: "nix-whistle",
    herdr: "0.1.20",
    layout: JSON.parse(await read("layouts/main.json")),
    configFiles: { defaults: await read("addons/nix-whistle/mappings.json"), user: null },
    shared: {},
    focused: { space: "chat", tab: "t", pane: "p" },
    panes: [{ pane: "p" }],
    spaces: [{ id: "chat", tabs: [{ id: "t" }] }],
    spaceRows: ["chat"],
    spaceGroups: [
      { path: "/app", sessions: [] },
      { path: null, sessions: ["chat"] },
    ],
    project: key,
    foldedProjects: ["/app"],
  };
  const press = (key: string, extra = {}) =>
    step({ ...start(), mode: "whistle", field: "spaces" }, { key }, { ...world, ...extra }).effects;
  const selected = { setShared: "nix-whistle.project", value: key };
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
    const overlay = press("n", extra).find((effect) => effect.overlay)?.overlay;
    expect(overlay).toMatchObject({ mod: "nix-space-session", props: { action: "New session", target: key } });
  }
  for (const action of ["e", "r", "x"]) {
    expect(press(action).filter((effect) => effect.run || effect.overlay)).toEqual([]);
  }
  expect(press("tab")).toContainEqual({ setShared: "nix-whistle.folded-projects", value: ["/app", key] });
  const folded = { foldedProjects: ["/app", key] };
  expect(press("shift-tab", folded)).toContainEqual({ setShared: "nix-whistle.folded-projects", value: ["/app"] });
  expect(press("G", folded)).toContainEqual(selected);
  expect(press("x", { ...folded, spaceHover: "chat" }).some((effect) => effect.run)).toBe(false);
  expect(press("j")).toContainEqual({ run: "space.select", args: { id: "chat" } });
  expect(press("e", { project: null }).find((effect) => effect.overlay)?.overlay.props).toEqual({
    action: "Edit session",
    target: "chat",
  });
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
  const published: Array<unknown> = [];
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
  const calls: Array<string> = [];
  let approved = false;
  const commands = ["just setup"];
  const { createWorktree, ApprovalRequired } = await load("worktree", ["createWorktree", "ApprovalRequired"], {
    exec: async (bin: string, args: Array<string>) => {
      const command = [bin, ...args].join(" ");
      calls.push(command);
      if (command === "wt config approvals add --yes") {
        approved = true;
      }
      const result = command.startsWith("wt hook show")
        ? [{ type: "post-start" }]
        : { state: approved ? "approved" : "approval_required", commands };
      return { code: 0, stdout: JSON.stringify(result) };
    },
  });
  const run = (review: Array<string>) =>
    createWorktree("/project", "next", "main", { cwd: "/project", commands: review });
  await expect(run(["old setup"])).rejects.toBeInstanceOf(ApprovalRequired);
  expect(approved).toBe(false);
  await expect(run(commands)).rejects.toThrow("background hooks");
  expect(calls.filter((s) => s.startsWith("wt config approvals list"))).toHaveLength(3);
  expect(calls.some((s) => s.startsWith("wt switch"))).toBe(false);
});
