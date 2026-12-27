import type { SpaceInfo, ExecResult, machines } from "herdr";
import type { Theme } from "../../../defaults/frontend.ts";
import type { Checkout } from "../../../defaults/types/spaces.ts";
import type { CheckoutCache } from "../../../defaults/mods/sheet-side/spaces/checkouts.ts";
import type { SpaceList } from "../../../defaults/mods/sheet-side/spaces/list.ts";
import type SheetSide from "../../../defaults/mods/sheet-side/main.ts";
import { mountInstalled } from "../fixtures/mount";
import type { Windowless } from "../fixtures/mount";
import { Element } from "../fixtures/elements";
import { test, expect, spyOn } from "bun:test";
import { mkdtempSync, mkdirSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
type Space = { id: string; name: string; folder: string; project?: string; machine?: string | null; active?: boolean };

function space(s: Space): SpaceInfo {
  return { index: 1, named: true, tabs: [], branch: null, machine: null, active: false, status: null, ...s };
}
function checkout(repo: string, linked = false): Checkout {
  return { repo, linked, name: "repo", branch: "main", ahead: 0, behind: 0 };
}
const locationKey = (folder: string) => JSON.stringify([null, folder]);
const theme = (): Theme => new Proxy<Theme>({}, { get: () => "#000000" });
type Handler = (event: object, cx: object) => void;
function isHandler(fn: unknown): fn is Handler {
  return typeof fn === "function";
}

function harness(
  replies: Array<unknown> = [],
  storage = new Map<string, string>(),
  initial: Array<Space> = [],
  execGit?: (command: string, args: Array<string>, options: { cwd: string }) => Promise<ExecResult>,
  watch?: (repo: string) => Promise<Array<string>>,
) {
  const snapshot = initial.map(space);
  const availability: ReturnType<typeof machines> = [{ name: null, layout: "ready" }];
  const moves: Array<{ id: string; index: number }> = [];
  const calls: Array<Array<string>> = [];
  const tasks: Array<Promise<unknown>> = [];
  const env: { layout: unknown; visual: unknown } = { layout: null, visual: null };
  const labels: Array<string> = [],
    fills: Array<string> = [],
    tracked: Array<unknown> = [],
    outlines: Array<[string, string]> = [];
  const handlers: Record<string, Handler> = {};
  const element = () =>
    new Element((name, args) => {
      const first = args[0],
        last = args.at(-1);
      if (name.startsWith("on_") && isHandler(last)) {
        handlers[name] = last;
      }
      if (name === "track_scroll") {
        tracked.push(first);
      }
      if (name === "bg" && typeof first === "string") {
        fills.push(first);
      }
      if (name === "child" && typeof first === "string") {
        labels.push(first);
      }
    });
  const globals = {
    View: class {},
    div: element,
    svg: element,
    h_flex: element,
    v_flex: element,
    hc: async (args: Array<string>) => {
      calls.push(args);
      const reply = replies.shift();
      if (reply instanceof Error) {
        throw reply;
      }
      return reply ?? { code: 0, stdout: "{}", stderr: "" };
    },
    localStorage: {
      setItem(key: string, value: string) {
        storage.set(key, value);
      },
      getItem(key: string) {
        return storage.get(key) ?? null;
      },
    },
    spaces: () => snapshot,
    panes: () => [],
    run: (name: string, args: { id: string; index: number }) => {
      expect(name).toBe("space.move");
      moves.push(args);
    },
    shared: (key: string) => (key === "whistle" ? { visual: env.visual } : null),
    machines: () => availability,
    exec: execGit,
    window: () => ({ active: true }),
    watchFolder: watch,
    theme,
    layout: () => env.layout,
    setShared() {},
    checking: () => true,
    home: () => "/home",
    props: () => ({}),
  };
  const cx = {
    timer: { every() {} },
    notify() {},
    spawn(fn: (context: unknown) => Promise<void>) {
      tasks.push(fn(cx));
    },
  };
  type List = Omit<SpaceList, "checkouts"> & { checkouts: Windowless<CheckoutCache, typeof cx> };
  const view = mountInstalled<List, typeof cx>("mods/sheet-side/spaces/list.js", globals, {
    name: "SpaceList",
    args: [cx, true],
    methods: ["ordered", "row", "rows"],
    override(id) {
      if (id === "./shared/input/field-outline.js") {
        return {
          fieldOutline:
            (_field: string, cursor: string, accent: string) =>
            (el: unknown, id: string, _radius: number, secondary?: string) => {
              const color = id === cursor ? accent : secondary;
              if (color) {
                outlines.push([id, color]);
              }
              return el;
            },
        };
      }
    },
  });
  view.folded.add("cloud");
  view.refreshMachines = () => {};
  type Sidebar = Omit<SheetSide, "spaces" | "scroll"> & {
    spaces: typeof view;
    scroll: { calls: Array<number>; scroll_to_item(i: number): void };
  };
  const sidebar = mountInstalled<Sidebar>("mods/sheet-side/main.js", globals, { methods: ["spaceList"] });
  sidebar.spaces = view;
  const render = () => sidebar.spaceList(theme(), Boolean(env.layout));
  return {
    cache: view.checkouts,
    view,
    sidebar,
    render,
    calls,
    tasks,
    cx,
    storage,
    moves,
    handlers,
    snapshot,
    availability,
    env,
    tracked,
    labels,
    fills,
    outlines,
  };
}
const git = (cwd: string, ...args: Array<string>) => {
  const result = Bun.spawnSync(["git", ...args], {
    cwd,
    env: {
      ...process.env,
      GIT_CONFIG_GLOBAL: "/dev/null",
      GIT_CONFIG_NOSYSTEM: "1",
      GIT_AUTHOR_NAME: "Test",
      GIT_AUTHOR_EMAIL: "test@example.com",
      GIT_COMMITTER_NAME: "Test",
      GIT_COMMITTER_EMAIL: "test@example.com",
    },
  });
  if (result.exitCode) {
    throw new Error(result.stderr.toString());
  }
  return result.stdout.toString().trim();
};
const execGit = async (_command: string, args: Array<string>, { cwd }: { cwd: string }) => {
  const result = Bun.spawnSync(["git", ...args], { cwd });
  return { code: result.exitCode, stdout: result.stdout.toString(), stderr: result.stderr.toString() };
};

// This case creates two bare clones and three worktrees with real Git processes.
test("git grouping reads refs for normal, detached, unborn and bare worktrees", async () => {
  // Git answers with real paths, and the temp folder is behind a link on macOS (/var -> /private/var).
  const root = realpathSync(mkdtempSync(join(tmpdir(), "herdr-spaces-")));
  const h = harness([], new Map(), [], execGit);
  h.cache.watch = () => {};
  const check = async (folder: string) => {
    const key = JSON.stringify([null, folder]);
    h.cache.due(0, [{ id: "s", folder }], [], h.availability);
    await h.cache.check(key, h.cx);
    return h.cache.git[key];
  };
  try {
    const repo = join(root, "repo");
    mkdirSync(repo);
    git(repo, "init", "-b", "main");
    expect(await check(repo)).toMatchObject({ branch: "main", ahead: 0, behind: 0, linked: false });
    git(repo, "commit", "--allow-empty", "-m", "base");
    git(repo, "branch", "upstream");
    git(repo, "branch", "--set-upstream-to=upstream");
    git(repo, "commit", "--allow-empty", "-m", "ahead");
    git(repo, "checkout", "upstream");
    git(repo, "commit", "--allow-empty", "-m", "behind");
    git(repo, "checkout", "main");
    git(repo, "tag", "main");
    expect(await check(repo)).toMatchObject({ name: "repo", branch: "main", ahead: 1, behind: 1, linked: false });
    const tree = join(root, "tree");
    git(repo, "worktree", "add", "-b", "topic", tree);
    expect(await check(tree)).toMatchObject({
      branch: "topic",
      ahead: 0,
      behind: 0,
      linked: true,
      repo: JSON.stringify([null, join(repo, ".git")]),
    });
    git(tree, "checkout", "--detach");
    expect(await check(tree)).toMatchObject({ branch: "(detached)", ahead: 0, behind: 0 });
    expect(await check(root)).toBeNull();
    expect(h.cache.unsure.has(JSON.stringify([null, root]))).toBe(false);
    const bare = join(root, "bare.git"),
      bareTree = join(root, "bare-tree");
    git(root, "clone", "--bare", repo, bare);
    expect(await check(bare)).toBeNull();
    git(bare, "worktree", "add", "-b", "bare-topic", bareTree);
    expect(await check(bareTree)).toMatchObject({
      name: "bare",
      branch: "bare-topic",
      linked: true,
      repo: JSON.stringify([null, bare]),
    });
    // A bare repo hidden beside its worktrees (<project>/.bare) is named after its project.
    const project = join(root, "project"),
      hidden = join(project, ".bare"),
      projectTree = join(project, "topic");
    git(root, "clone", "--bare", repo, hidden);
    git(hidden, "worktree", "add", "-b", "project-topic", projectTree);
    expect(await check(projectTree)).toMatchObject({
      name: "project",
      branch: "project-topic",
      linked: true,
      repo: JSON.stringify([null, hidden]),
    });
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}, 30_000);

test.each([
  "--show-toplevel",
  "--git-common-dir",
])("a failed %s keeps worktrees nested until git can answer again", async (failedRead) => {
  let failure: string | null = null;
  const snapshot = [
    { id: "main", name: "main", folder: "/repo" },
    { id: "tree", name: "tree", folder: "/tree" },
  ];
  const h = harness(
    [],
    new Map(),
    snapshot,
    async (_command: string, args: Array<string>, { cwd }: { cwd: string }) => {
      if (cwd === "/repo" && args.includes(failedRead) && failure) {
        return { code: 128, stdout: "", stderr: failure };
      }
      const stdout = args.includes("--show-toplevel")
        ? cwd + "\n"
        : args.includes("--git-common-dir")
          ? "/repo/.git\n"
          : args[0] === "symbolic-ref"
            ? "refs/heads/main\n"
            : "0 0\n";
      return { code: 0, stdout, stderr: "" };
    },
  );
  h.cache.watch = () => {};
  const main = JSON.stringify([null, "/repo"]);
  const tree = JSON.stringify([null, "/tree"]);
  h.cache.due(0, snapshot, [], h.availability);
  await h.cache.check(main, h.cx);
  await h.cache.check(tree, h.cx);
  const nesting = () => h.view.ordered(h.snapshot, h.availability).map((r) => [r.w.id, r.tree]);
  expect(nesting()).toEqual([
    ["main", false],
    ["tree", true],
  ]);
  const cached = h.cache.git[main];

  failure = "fatal: unable to create thread: Too many open files";
  await h.cache.check(main, h.cx);
  expect(nesting()).toEqual([
    ["main", false],
    ["tree", true],
  ]);
  expect(h.cache.git[main]).toBe(cached);
  expect(h.cache.unsure.has(main)).toBe(true);
  expect(h.cache.due(Date.now() + 60_001, snapshot, [], h.availability).has(main)).toBe(true);

  failure = null;
  await h.cache.check(main, h.cx);
  expect(h.cache.unsure.has(main)).toBe(false);
  expect(nesting()).toEqual([
    ["main", false],
    ["tree", true],
  ]);

  failure = "fatal: not a git repository (or any of the parent directories): .git";
  await h.cache.check(main, h.cx);
  expect(h.cache.git[main]).toBeNull();
  expect(h.cache.unsure.has(main)).toBe(false);
  expect(nesting()).toEqual([
    ["main", false],
    ["tree", false],
  ]);
});

test("closing spaces forgets old git state but keeps a shown worktree", () => {
  const h = harness();
  for (let i = 0; i < 75; i++) {
    const folder = "/repo-" + i,
      repo = folder + "/.git";
    h.cache.git[locationKey(folder)] = checkout(locationKey(repo));
    h.cache.checked[locationKey(folder)] = 1;
    h.cache.unsure.add(locationKey(folder));
    h.cache.due(100, [{ id: "current", folder }], [], h.availability);
    expect(Object.keys(h.cache.git)).toEqual([locationKey(folder)]);
    expect([...h.cache.unsure]).toEqual([locationKey(folder)]);
    expect(Object.keys(h.cache.checked)).toEqual([locationKey(folder)]);
  }
  const repo = "/repo-74/.git";
  h.cache.git[locationKey("/worktree")] = checkout(locationKey(repo));
  h.cache.due(100, [{ id: "tree", folder: "/worktree" }], [], h.availability);
  h.cache.due(100, [], [], h.availability);
  expect(h.cache.git).toEqual({});
  expect(h.cache.checked).toEqual({});
  expect(h.cache.unsure.size).toBe(0);
  expect(h.cache.watching.size).toBe(0);
});

test("closing 75 quiet repos cancels each watch, preserving a shown worktree and reopened watch", async () => {
  const pending = new Set<Promise<Array<string>>>();
  let cancelled = 0;
  const h = harness([], new Map(), [], undefined, () => {
    const pendingWatch = Promise.withResolvers<Array<string>>();
    const promise = Object.assign(pendingWatch.promise, {
      cancel() {
        if (pending.delete(promise)) {
          cancelled++;
          pendingWatch.resolve([]);
        }
      },
    });
    pending.add(promise);
    return promise;
  });
  let refreshes = 0;
  h.cache.refreshGit = () => refreshes++;
  for (let i = 0; i < 75; i++) {
    const repo = "/repo-" + i + "/.git",
      folder = "/repo-" + i;
    h.cache.git[locationKey(folder)] = checkout(locationKey(repo));
    h.cache.git[locationKey("/worktree")] = checkout(locationKey(repo));
    h.cache.watch(repo, h.cx);
    h.cache.watch(repo, h.cx);
    expect(pending.size).toBe(1);
    h.cache.due(100, [{ id: "tree", folder: "/worktree" }], [], h.availability);
    expect(pending.size).toBe(1);
    h.cache.due(100, [], [], h.availability);
    expect(pending.size).toBe(0);
  }
  // Reopen before the old cancelled continuation runs.
  const repo = "/repo-74/.git";
  h.cache.git[locationKey("/repo-74")] = checkout(locationKey(repo));
  h.cache.watch(repo, h.cx);
  await Promise.resolve();
  expect(h.cache.watching.has(repo)).toBe(true);
  expect(pending.size).toBe(1);
  h.cache.due(100, [], [], h.availability);
  await Promise.all(h.tasks);
  expect(cancelled).toBe(76);
  expect(refreshes).toBe(0);
  expect(h.cache.watching.size).toBe(0);
});

const machine = { name: "cloud", state: "unreachable", target: "user@host", via: false };

test("Connect removes then pairs the same SSH machine, ignoring repeat clicks", async () => {
  const { view, calls, tasks, cx } = harness();
  view.reconnect(machine, cx);
  view.reconnect(machine, cx);
  await Promise.all(tasks);
  expect(calls).toEqual([
    ["machine", "rm", "cloud", "--json"],
    ["machine", "add", "user@host", "--name", "cloud", "--json"],
  ]);
  expect(view.reconnecting).toEqual({});
  expect(view.folded.has("cloud")).toBe(false);
});

test("Connect preserves a via command and nondefault core session", async () => {
  const { view, calls, tasks, cx } = harness();
  view.reconnect({ ...machine, via: true, target: "ssh -p 2222 host", session: "work" }, cx);
  await Promise.all(tasks);
  expect(calls[1]).toEqual([
    "machine",
    "add",
    "--via",
    "ssh -p 2222 host",
    "--name",
    "cloud",
    "--session",
    "work",
    "--json",
  ]);
});

test("a failed removal never adds, and a failed add remains retryable without another removal", async () => {
  const failure = { code: 1, stdout: "", stderr: '{"error":{"message":"no connection"}}' };
  const removed = harness([failure]);
  removed.view.reconnect(machine, removed.cx);
  await Promise.all(removed.tasks);
  expect(removed.calls).toHaveLength(1);
  expect(removed.view.reconnecting.cloud.error).toBe("no connection");
  expect(removed.view.reconnecting.cloud.removed).toBe(false);

  const added = harness([{ code: 0 }, failure]);
  added.view.reconnect(machine, added.cx);
  await Promise.all(added.tasks);
  expect(added.view.reconnecting.cloud.machine).toMatchObject(machine);
  expect(added.view.reconnecting.cloud.busy).toBe(false);
  added.view.reconnect(machine, added.cx);
  await Promise.all(added.tasks);
  expect(added.calls.map((c) => c[1])).toEqual(["rm", "add", "add"]);
  expect(added.view.reconnecting).toEqual({});
});

test("temporary reconnects remain temporary", async () => {
  const { view, calls, tasks, cx } = harness();
  view.reconnect({ ...machine, temporary: true }, cx);
  await Promise.all(tasks);
  expect(calls[1]).toContain("--temp");
});

test("failed pairing survives a sidebar restart and retries without removal", async () => {
  const failed = harness([{ code: 0 }, { code: 1, stderr: "core too old" }]);
  failed.view.reconnect(machine, failed.cx);
  await Promise.all(failed.tasks);
  const restarted = harness([], failed.storage);
  expect(restarted.view.reconnecting.cloud.machine).toMatchObject(machine);
  expect(restarted.view.reconnecting.cloud.error).toBe("core too old");
  expect(restarted.view.reconnecting.cloud.busy).toBe(false);
  restarted.view.reconnect(machine, restarted.cx);
  await Promise.all(restarted.tasks);
  expect(restarted.calls.map((c) => c[1])).toEqual(["add"]);
  const completed = harness([], failed.storage);
  expect(completed.view.reconnecting).toEqual({});
});

test("unexpected transport failures clear the busy state", async () => {
  const { view, tasks, cx } = harness([new Error("offline")]);
  view.reconnect(machine, cx);
  await Promise.all(tasks);
  expect(view.reconnecting.cloud.busy).toBe(false);
  expect(view.reconnecting.cloud.error).toBe("offline");
});

function orderedHarness(ids: Array<string>) {
  const h = harness(
    [],
    new Map(),
    ids.map((id) => ({ id, name: id, folder: "/" + id })),
  );
  const git = (id: string, repo: string, linked: boolean) => {
    const s = h.snapshot.find((s) => s.id === id);
    if (!s) {
      throw new Error(id);
    }
    h.cache.git[JSON.stringify([s.machine ?? null, s.folder])] = checkout(repo, linked);
  };
  const flush = () => {
    for (const { id, index } of h.moves.splice(0)) {
      const from = h.snapshot.findIndex((s) => s.id === id);
      h.snapshot.splice(index - 1, 0, h.snapshot.splice(from, 1)[0]);
    }
  };
  const rows = () => h.view.ordered(h.snapshot, h.availability);
  const order = () => h.snapshot.map((s) => s.id);
  return { ...h, git, flush, rows, order };
}

test("the sidebar reconciles a full batch once, then the core echo is a no-op", () => {
  const h = orderedHarness(["other", "a", "main", "tail", "b"]);
  h.git("main", "repo", false);
  h.git("a", "repo", true);
  h.git("b", "repo", true);
  expect(h.rows().map((r) => r.w.id)).toEqual(["other", "main", "a", "b", "tail"]);
  expect(h.moves).toEqual([
    { id: "main", index: 2 },
    { id: "b", index: 4 },
  ]);
  h.rows();
  expect(h.moves).toHaveLength(2);
  h.flush();
  h.rows();
  expect(h.moves).toEqual([]);
  expect(h.order()).toEqual(["other", "main", "a", "b", "tail"]);
});

test("the active saved session appears below its sibling before Git discovers the new checkout", () => {
  const h = orderedHarness(["first"]);
  h.snapshot[0].project = "/repo";
  h.snapshot.push(space({ id: "second", name: "second", folder: "/worktree", project: "/repo", active: true }));
  expect(h.rows().map((r) => r.w.id)).toEqual(["first", "second"]);
});

test("unshown spaces are preserved and orphan worktrees stay in model order", () => {
  const h = orderedHarness(["new", "orphan", "a", "main"]);
  h.view.shown.delete("new");
  h.view.born.new = Date.now();
  h.git("orphan", "elsewhere", true);
  h.git("main", "repo", false);
  h.git("a", "repo", true);
  expect(h.rows().map((r) => r.w.id)).toEqual(["orphan", "main", "a"]);
  h.flush();
  expect(h.order()).toEqual(["new", "orphan", "main", "a"]);
});

test("machines and duplicate main-checkout spaces keep their own order", () => {
  const h = orderedHarness(["a", "main", "main2", "remote-a", "remote-main"]);
  for (const s of h.snapshot) {
    if (s.id.startsWith("remote-")) {
      s.machine = "cloud";
    }
  }
  h.git("main", "local-repo", false);
  h.git("main2", "local-repo", false);
  h.git("a", "local-repo", true);
  h.git("remote-main", "remote-repo", false);
  h.git("remote-a", "remote-repo", true);
  h.rows();
  h.flush();
  expect(h.order()).toEqual(["main", "a", "main2", "remote-main", "remote-a"]);
  expect(
    h
      .rows()
      .filter((r) => r.tree)
      .map((r) => r.w.id),
  ).toEqual(["a", "remote-a"]);
  expect(h.moves).toEqual([]);
});

test("dragging a main checkout moves the right id and its children follow", () => {
  const h = orderedHarness(["other", "topic", "main", "last"]);
  h.git("main", "repo", false);
  h.git("topic", "repo", true);
  const first = h.rows();
  h.flush();
  // The row was built before reconciliation: neither its old index nor the
  // dragged row's old index may be used to resolve the drop.
  h.view.pressed = "main";
  h.view.over = "last";
  const last = first.find((r) => r.w.id === "last");
  if (!last) {
    throw new Error("Missing row");
  }
  h.view.row(last, theme(), 0, h.snapshot);
  h.handlers.on_mouse_up({}, h.cx);
  expect(h.moves).toEqual([{ id: "main", index: 4 }]);
  h.flush();
  h.rows();
  h.flush();
  expect(h.order()).toEqual(["other", "last", "main", "topic"]);
  h.rows();
  expect(h.moves).toEqual([]);
});

test("a machine becoming ready retries a previously rejected batch", () => {
  const h = orderedHarness(["topic", "main"]);
  h.git("main", "repo", false);
  h.git("topic", "repo", true);
  h.availability[0].layout = "unavailable";
  h.rows();
  h.moves.splice(0); // The unavailable machine rejected the moves.
  h.rows();
  expect(h.moves).toEqual([]);
  h.availability[0].layout = "ready";
  h.rows();
  expect(h.moves).toEqual([{ id: "main", index: 1 }]);
  h.flush();
  h.rows();
  expect(h.moves).toEqual([]);
});

test("a lost write retries after settling even without an intermediate ordered render", () => {
  const now = spyOn(Date, "now").mockReturnValue(10_000);
  try {
    const h = orderedHarness(["topic", "main"]);
    h.git("main", "repo", false);
    h.git("topic", "repo", true);
    h.rows();
    h.flush();
    // A mirror conflict restores the original same-ID order before rendering.
    h.snapshot.reverse();
    now.mockReturnValue(10_999);
    h.rows();
    expect(h.moves).toEqual([]);
    now.mockReturnValue(11_000);
    let notified = false;
    h.cache.due = () => new Set();
    h.view.checkNew({
      ...h.cx,
      notify() {
        notified = true;
      },
    });
    expect(notified).toBe(true);
    h.rows();
    expect(h.moves).toEqual([{ id: "main", index: 1 }]);
    h.rows();
    expect(h.moves).toHaveLength(1);
    h.flush();
    h.rows();
    now.mockReturnValue(12_000);
    h.rows();
    expect(h.moves).toEqual([]);
    expect(h.view.ordering).toBeNull();
  } finally {
    now.mockRestore();
  }
});

test("settled retries wait for the affected machine to be ready", () => {
  const now = spyOn(Date, "now").mockReturnValue(10_000);
  try {
    const h = orderedHarness(["topic", "main"]);
    h.git("main", "repo", false);
    h.git("topic", "repo", true);
    h.availability[0].layout = "unavailable";
    h.rows();
    h.moves.splice(0);
    now.mockReturnValue(12_000);
    expect(h.view.orderingDue(Date.now(), h.availability)).toBe(false);
    h.rows();
    expect(h.moves).toEqual([]);
    h.availability[0].layout = "ready";
    h.rows();
    expect(h.moves).toEqual([{ id: "main", index: 1 }]);
  } finally {
    now.mockRestore();
  }
});

test("no reconciliation without a rendered sidebar", () => {
  const h = orderedHarness(["topic", "main"]);
  h.git("main", "repo", false);
  h.git("topic", "repo", true);
  expect(h.moves).toEqual([]);
  h.rows();
  h.flush();
  expect(h.order()).toEqual(["main", "topic"]);
});

test("git checks run a few spaces at a time, not every space at once", async () => {
  let running = 0,
    most = 0;
  const execGit = async () => {
    running++;
    most = Math.max(most, running);
    await Bun.sleep(1);
    running--;
    return { code: 0, stdout: "/repo\n", stderr: "" };
  };
  const h = harness([], new Map(), [], execGit);
  h.cache.watch = () => {};
  const keys = h.cache.due(
    0,
    Array.from({ length: 40 }, (_, i) => ({ id: String(i), folder: `/repo/${i}` })),
    [],
    h.availability,
  );
  h.cache.refreshGit(keys, h.cx);
  await Promise.all(h.tasks);
  expect(Object.values(h.cache.git).filter(Boolean)).toHaveLength(40);
  expect(most).toBeLessThanOrEqual(12);
});

// The list scrolls by its direct children, so the active space's place counts machine headers too.
function scrollHarness(spaces: Array<Space>) {
  const h = harness([], new Map(), spaces);
  h.view.folded.clear();
  return h;
}
const withHandle = (h: ReturnType<typeof harness>) => {
  h.sidebar.scroll = {
    calls: [] as Array<number>,
    scroll_to_item(i: number) {
      this.calls.push(i);
    },
  };
  return h;
};
const spaceList = (ids: Array<string>, active: string, remote: Array<string> = []): Array<Space> =>
  ids.map((id) => ({
    id,
    name: id,
    folder: "/" + id,
    active: id === active,
    machine: remote.includes(id) ? "cloud" : null,
  }));

test("the active space is brought into view once, and left alone while it stays put", () => {
  const h = withHandle(scrollHarness(spaceList(["a", "b", "c", "d"], "c")));
  h.render();
  expect(h.sidebar.scroll.calls).toEqual([3]);
  expect(h.tracked).toEqual([h.sidebar.scroll]); // the list is the area that handle scrolls
  h.render();
  h.render();
  expect(h.sidebar.scroll.calls).toEqual([3]);
  h.snapshot.forEach((s) => {
    s.active = s.id === "a";
  });
  h.render();
  expect(h.sidebar.scroll.calls).toEqual([3, 1]);
});

test("the active space's place counts a remote machine's header and rows", () => {
  const ids = ["a", "b", "r1", "r2"];
  const h = withHandle(scrollHarness(spaceList(ids, "r2", ["r1", "r2"])));
  h.render();
  // children: Standalone, this computer's header, a, b, cloud's header, r1, r2
  expect(h.sidebar.scroll.calls).toEqual([6]);
});

test("a folded machine's active space has no row to reveal", () => {
  const h = withHandle(scrollHarness(spaceList(["a", "r1"], "r1", ["r1"])));
  h.view.folded = new Set(["cloud"]);
  h.render();
  expect(h.sidebar.scroll.calls).toEqual([]);
});

test("the narrow rail reveals the same child", () => {
  const h = withHandle(scrollHarness(spaceList(["a", "b", "c"], "c")));
  h.env.layout = { id: "sidebar", size: { px: 100 } };
  h.render();
  expect(h.sidebar.scroll.calls).toEqual([3]);
});

test("Visual Line paints both endpoints and reveals the cursor, then restores the active session", () => {
  for (const narrow of [false, true]) {
    const rows = ["a", "b", "c"];
    const h = withHandle(scrollHarness(spaceList(rows, "c")));
    h.view.managed = true;
    h.view.hover = { move() {}, retain() {}, track: (el) => el };
    h.env.layout = narrow;
    // Native shared state encodes an undefined project as null.
    h.env.visual = { kind: "session", project: null, rows, anchor: 2, cursor: 1 };
    h.render();
    expect(h.fills.filter((color) => color === "#494d64")).toHaveLength(2);
    expect(h.outlines).toEqual([
      ["b", "#c6a0f6"],
      ["c", "#9079b2"],
    ]);
    h.env.visual = null;
    h.render();
    expect(h.sidebar.scroll.calls).toEqual([2, 3]);
  }
});

test("the list reveals the active space again when its own size changes, and only then", () => {
  const h = withHandle(scrollHarness(spaceList(["a", "b", "c", "d"], "d")));
  let notified = 0;
  h.cx.notify = () => {
    notified++;
  };
  h.render();
  expect(h.sidebar.scroll.calls).toEqual([4]);
  h.handlers.on_size_change({ width: 200, height: 60 }, h.cx);
  expect(h.sidebar.scroll.calls).toEqual([4, 4]);
  expect(notified).toBe(1);
  h.render();
  expect(h.sidebar.scroll.calls).toEqual([4, 4]);
});

test("a size change with no active row drawn asks for nothing", () => {
  const h = withHandle(scrollHarness(spaceList(["a", "r1"], "r1", ["r1"])));
  h.view.folded = new Set(["cloud"]);
  h.render();
  h.handlers.on_size_change({ width: 200, height: 60 }, h.cx);
  expect(h.sidebar.scroll.calls).toEqual([]);
});

test("the list reveals the active space again when a machine header shifts its place", () => {
  const h = withHandle(scrollHarness(spaceList(["a", "b", "c", "d"], "b")));
  h.render();
  expect(h.sidebar.scroll.calls).toEqual([2]);
  // A machine joins: its header and rows come after this computer's, and now this computer gets a header too,
  // so the same active space sits one child further down.
  h.snapshot.push(space({ id: "r1", name: "r1", folder: "/r1", machine: "cloud", active: false }));
  h.view.shown.add("r1");
  h.render();
  expect(h.sidebar.scroll.calls).toEqual([2, 3]);
  h.render();
  expect(h.sidebar.scroll.calls).toEqual([2, 3]);
});

test("space avatars keep complete emoji sequences", () => {
  const h = harness();
  const spaceAvatar = (name: string) => {
    h.labels.length = 0;
    h.view.compact({ w: space({ id: "s", name, folder: "/s" }), i: 0, g: null, tree: false }, theme(), (el) => el);
    return h.labels[0];
  };
  const england = "🏴\u{E0067}\u{E0062}\u{E0065}\u{E006E}\u{E0067}\u{E007F}";
  const cases = [
    ["🐼 notes", "🐼"],
    ["⚙️ops", "⚙️"],
    ["🧑🏻‍🦳Old", "🧑🏻‍🦳"],
    ["🧑🏻‍🦳", "🧑🏻‍🦳"],
    ["✌🏻 peace", "✌🏻"],
    ["☝🏻 up", "☝🏻"],
    ["⛹🏻‍♀️ play", "⛹🏻‍♀️"],
    ["🖥️ server", "🖥️"],
    ["🖥 desk", "🖥"],
    ["🇦🇹 trip", "🇦🇹"],
    [`${england} trip`, england],
    ["🏳️‍🌈 Pride", "🏳️‍🌈"],
    ["1️⃣ eins", "1️⃣"],
    ["© Corp", "©"],
    ["⚙ops", "⚙"],
    ["☕︎ cafe", "☕"],
    ["plain", "P"],
    ["", "?"],
  ];
  for (const [name, avatar] of cases) {
    expect(spaceAvatar(name)).toBe(avatar);
  }
});

test("session rows keep names and Git counts without an extra marker", () => {
  const h = harness();
  const t = theme();
  const g = { name: "herdr-app", branch: "topic", ahead: 2, behind: 0 };
  const rowLabels = (name: string, tree: string | null = null) => {
    h.labels.length = 0;
    h.view.row(
      { w: space({ id: "s1", name, folder: "/s1" }), tree: !!tree, i: 0, g: { ...checkout("repo"), ...g } },
      t,
      -1,
      [],
      tree,
    );
    return h.labels;
  };
  expect(rowLabels("🐼 Herdr-App")).toEqual(["🐼 Herdr-App", "↑2"]);
  expect(rowLabels("✌🏻 topic")).toEqual(["✌🏻 topic", "↑2"]);
  expect(rowLabels("🐼 topic", "└─")).toEqual(["🐼 topic", "↑2"]);
});

test("late git results cannot repopulate a closed and reopened location", async () => {
  const ready = Promise.withResolvers<void>();
  const h = harness([], new Map(), [], async (_command: string, args: Array<string>) => {
    await ready.promise;
    const stdout = args.includes("--show-toplevel")
      ? "/repo\n"
      : args.includes("--git-common-dir")
        ? "/repo/.git\n"
        : args[0] === "symbolic-ref"
          ? "refs/heads/old\n"
          : "0 0\n";
    return { code: 0, stdout, stderr: "" };
  });
  const spy = spyOn(h.cache, "watch").mockImplementation(() => {});
  const first = [{ id: "old", folder: "/repo" }];
  const key = JSON.stringify([null, "/repo"]);
  h.cache.due(1, first, [], h.availability);
  const old = h.cache.check(key, h.cx);
  h.cache.due(2, [], [], h.availability);
  h.cache.due(3, [{ id: "new", folder: "/repo" }], [], h.availability);
  ready.resolve();
  await old;
  expect(h.cache.git[key]).toBeUndefined();
  expect(spy).not.toHaveBeenCalled();
});
