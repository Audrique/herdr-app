import { installedFunctions, mountInstalled } from "../fixtures/mount";
import { element } from "../fixtures/elements";
import type { Element } from "../fixtures/elements";
import type Worktree from "../../../defaults/mods/worktree/main.ts";
import type { root as readRoot } from "../../../defaults/mods/worktree/checkouts.ts";
import type { repoOf as findRepo } from "../../../defaults/shared/projects/locations.ts";
import type { DialogKeys } from "../../../defaults/shared/input/dialog-keys.ts";
import { rejects } from "node:assert/strict";
import { test, expect } from "bun:test";
import { existsSync } from "node:fs";
import { mkdtemp, realpath, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";

function textOf(node: Element): string {
  return [...node.labels, ...node.nodes.map(textOf)].join(" ");
}

function rowsOf(node: Element): Array<Element> {
  const id = node.calls.id?.[0];
  return typeof id === "string" && /^wt-\d+$/.test(id) ? [node] : node.nodes.flatMap(rowsOf);
}

type Dialog = Omit<Worktree, "init" | "render" | "dialog"> & {
  init(props: object, cx: object): void;
  render(...args: Parameters<Worktree["render"]>): Element;
  dialog(): Element;
};
interface Args {
  machine?: string;
  folder?: string;
  id?: string;
  tab?: string;
  argv?: Array<string>;
}
interface Execution {
  command: string;
  args: Array<string>;
  cwd: string;
  on?: string | null;
}
function harness(focusedMachine: string | null = null, raw: string | null = null, overrides: object = {}) {
  let spaceList: Array<unknown> = [];
  let paneList: Array<unknown> = [];
  const reads = { spaces: 0, panes: 0 };
  const writes: Array<[string, Args]> = [];
  const destinations: Array<string | null> = [];
  const executions: Array<Execution> = [];
  const globals = {
    View: class {},
    div: element,
    v_flex: element,
    h_flex: element,
    Input: { new: element },
    Scrollbar: { vertical: element },
    theme: () => ({}),
    appHome: () => "/app",
    ScrollHandle: { new: () => ({}) },
    dialogBorder: (el: unknown) => el,
    dialogOutline: (el: unknown) => el,
    shared: () => null,
    svg: element,
    readTextFile: async () => raw,
    spaces: () => {
      reads.spaces++;
      return structuredClone(spaceList);
    },
    panes: () => {
      reads.panes++;
      return structuredClone(paneList);
    },
    props: () => ({ overlay: "overlay" }),
    closeOverlay: () => {},
    run: (command: string, args: Args) => {
      writes.push([command, args]);
      if (command === "space.new") {
        destinations.push(args.machine === "" ? null : (args.machine ?? focusedMachine));
      }
    },
    exec: async (command: string, args: Array<string>, options: { cwd: string; on?: string | null }) => {
      executions.push({ command, args, ...options });
      return { code: 0, stdout: "", stderr: "" };
    },
    ...overrides,
  };
  const worktree = mountInstalled<Dialog>("mods/worktree/main.js", globals, {
    methods: ["open", "create", "init", "dialog", "render"],
  });
  const { root } = installedFunctions<{ root: typeof readRoot }>("mods/worktree/checkouts.js", globals, "root");
  const keys = mountInstalled<DialogKeys>("mods/worktree/shared/input/dialog-keys.js", globals, {
    name: "DialogKeys",
    methods: ["bind", "frame"],
    args: [{ focus_handle: () => ({ focus() {} }) }, "name"],
  });
  Object.assign(worktree, {
    keys,
    opening: true,
    text: "",
    at: 0,
    repo: { name: "repo" },
    userHome: "/home/user",
    root: "/home/user/.herdr/worktrees",
  });
  return {
    worktree,
    root,
    reads,
    writes,
    destinations,
    executions,
    snapshot: (spaces: Array<unknown>, panes: Array<unknown>) => {
      spaceList = spaces;
      paneList = panes;
    },
  };
}

test("open render reads spaces and panes once and refreshes both on the next render", () => {
  const { worktree, reads, snapshot } = harness();
  worktree.list = Array.from({ length: 80 }, (_, i) => ({
    path: `/repo/wt-${i}`,
    branch: `branch-${i}`,
    at: 0,
    main: false,
  }));
  const spaces = worktree.list.map((_, i) => ({ id: `s${i}`, tabs: [{ id: `tab${i}` }] }));
  const panes = worktree.list.map((c, i) => ({ tab: `tab${i}`, cwd: `${c.path}/src` }));
  snapshot(spaces, panes);
  const first = rowsOf(worktree.render());
  expect(reads).toEqual({ spaces: 1, panes: 1 });
  expect(first).toHaveLength(80);
  for (let i = 0; i < first.length; i++) {
    expect(textOf(first[i])).toContain(`branch-${i}`);
    expect(textOf(first[i])).toContain(" open ");
  }
  snapshot(
    spaces.slice(0, -1),
    panes.map((p, i) => (i === 0 ? { ...p, cwd: "/elsewhere" } : p)),
  );
  const second = rowsOf(worktree.render());
  expect(reads).toEqual({ spaces: 2, panes: 2 });
  expect(textOf(second[0])).not.toContain(" open ");
  expect(textOf(second[79])).not.toContain(" open ");
  expect(textOf(second[1])).toContain(" open ");
});

test("open clicks read fresh snapshots once and select an existing space or create one", () => {
  const { worktree, reads, writes, snapshot } = harness();
  const checkout = { path: "/repo/worktree", branch: "branch", at: 0, main: false };
  worktree.list = [checkout];
  snapshot([], []);
  worktree.render();
  snapshot([{ id: "existing", tabs: [{ id: "tab" }] }], [{ tab: "tab", cwd: checkout.path }]);
  worktree.open(checkout);
  expect(reads).toEqual({ spaces: 2, panes: 2 });
  expect(writes).toEqual([["space.select", { id: "existing" }]]);
  snapshot([], []);
  worktree.open(checkout);
  expect(reads).toEqual({ spaces: 3, panes: 3 });
  expect(writes[1]).toEqual(["space.new", { folder: checkout.path, machine: "" }]);
  worktree.open(undefined);
  expect(reads).toEqual({ spaces: 3, panes: 3 });
});

for (const on of [undefined, null, "server"]) {
  for (const focused of [null, "server"]) {
    test(`create and open stay on ${on ?? "local"} while ${focused ?? "local"} is focused`, async () => {
      const { worktree, destinations, executions } = harness(focused);
      Object.assign(worktree, {
        on,
        text: "feature",
        repo: { name: "repo", main: "/repo", top: "/repo" },
        list: [],
      });
      expect(await worktree.create()).toBe("");
      expect(executions).toHaveLength(2);
      expect(executions.every((e) => (e.on ?? null) === (on ?? null))).toBe(true);
      expect(executions[1].args).toEqual(["worktree", "add", "/home/user/.herdr/worktrees/repo/feature", "feature"]);
      worktree.open({ path: "/repo/existing", branch: "feature", main: false, at: 0 });
      expect(destinations).toEqual([on ?? null, on ?? null]);
    });
  }
}

for (const [branch, folder] of [
  ["음악수행", "음악수행"],
  ["쪼지학", "쪼지학"],
  ["हिन्दी", "हिन्दी"],
  ["हिंदी", "हिंदी"],
  ["का", "का"],
  ["कि", "कि"],
  ["বাংলা", "বাংলা"],
  ["feature/हिन्दी", "feature-हिन्दी"],
  ["feature/음악수행-１２٣", "feature-음악수행-１２٣"],
  ["음악수행".normalize("NFD"), "음악수행"],
  ["feature/ASCII_1.2--fix", "feature-ASCII_1.2--fix"],
]) {
  test(`branch ${branch} uses folder ${folder}`, async () => {
    const { worktree, executions, writes } = harness();
    Object.assign(worktree, { text: branch, repo: { name: "repo", main: "/repo", top: "/repo" } });
    expect(await worktree.create()).toBe("");
    const path = `/home/user/.herdr/worktrees/repo/${folder}`;
    expect(executions[1].args).toEqual(["worktree", "add", path, branch]);
    expect(writes[0][1].folder).toBe(path);
  });
}

test("symbol-only branches get stable distinct non-empty folders", async () => {
  const folders: Array<string> = [];
  for (const branch of ["🎵", "🎶", "🎵"]) {
    const { worktree, executions } = harness();
    Object.assign(worktree, { text: branch, repo: { name: "repo", main: "/repo", top: "/repo" } });
    expect(await worktree.create()).toBe("");
    const path = executions[1].args[2];
    expect(path).toMatch(/\/repo\/branch-[0-9a-f]{8}$/);
    folders.push(path);
  }
  expect(folders[0]).toBe(folders[2]);
  expect(folders[0]).not.toBe(folders[1]);
});

test("space matching keeps deepest checkout, machine, live-folder and fallback rules", () => {
  const { worktree, reads, writes, snapshot } = harness();
  const paths = ["C:/repo", "C:/repo/nested", "C:/repo/fallback", "C:/repo-other"];
  worktree.list = paths.map((path) => ({ path, branch: null, main: false, at: 0 }));
  snapshot(
    [
      { id: "remote", machine: "server", folder: paths[0] },
      { id: "nested", folder: paths[0], tabs: [{ id: "tab" }] },
      { id: "fallback", folder: paths[2] },
      { id: "other", folder: paths[3] },
    ],
    [{ tab: "tab" }, { tab: "tab", cwd: String.raw`C:\repo\nested\src` }, { tab: "tab", cwd: paths[0] }],
  );
  for (const checkout of worktree.list) {
    worktree.open(checkout);
  }
  expect(writes).toEqual([
    ["space.new", { folder: paths[0], machine: "" }],
    ["space.select", { id: "nested" }],
    ["space.select", { id: "fallback" }],
    ["space.select", { id: "other" }],
  ]);
  worktree.on = "server";
  worktree.open(worktree.list[0]);
  expect(writes[4]).toEqual(["space.select", { id: "remote" }]);
  expect(reads).toEqual({ spaces: 5, panes: 5 });
});

test("a bare repo hidden beside its worktrees is named after its project", async () => {
  const replies: Record<string, string> = {
    "--show-toplevel": "/home/user/project/topic",
    "--git-common-dir": "/home/user/project/.bare",
  };
  const exec = async (_command: string, args: Array<string>) => ({
    code: 0,
    stdout: replies[args.at(-1) ?? ""] + "\n",
    stderr: "",
  });
  const { repoOf } = installedFunctions<{ repoOf: typeof findRepo }>(
    "mods/worktree/shared/projects/locations.js",
    { exec },
    "repoOf",
  );
  expect(await repoOf("/home/user/project/topic", null)).toEqual({
    top: "/home/user/project/topic",
    main: "/home/user/project/.bare",
    common: "/home/user/project/.bare",
    name: "project",
    linked: true,
  });
});

test("configured roots drive both the checkout and its space, expanding the target home", async () => {
  for (const [directory, userHome, on, expected] of [
    [undefined, "/home/user", null, "/home/user/.herdr/worktrees"],
    ["~/Developer/worktrees", "/home/remote", "server", "/home/remote/Developer/worktrees"],
    ["/srv/worktrees/", "/home/remote", "server", "/srv/worktrees"],
    ["C:\\Developer\\Work Trees\\", String.raw`C:\Users\user`, null, "C:/Developer/Work Trees"],
    [String.raw`~\Developer\worktrees`, String.raw`C:\Users\user`, "server", "C:/Users/user/Developer/worktrees"],
    ["~", "/home/user", null, "/home/user"],
    ["/", "/home/user", null, ""],
  ] as const) {
    const { worktree, root, executions, writes } = harness(null, JSON.stringify({ worktrees: { directory } }));
    Object.assign(worktree, {
      opening: false,
      on,
      userHome,
      text: "feature/new",
      repo: { name: "repo", main: "/repo", top: "/repo" },
      root: await root(userHome),
    });
    const folder = `${expected}/repo/feature-new`;
    expect(await worktree.create()).toBe("");
    expect(executions[1].args).toEqual(["worktree", "add", folder, "feature/new"]);
    expect(executions[1].on).toBe(on);
    expect(writes).toEqual([["space.new", { folder, machine: on ?? "", tab: undefined, argv: undefined }]]);
    expect(textOf(worktree.render())).toContain(`${expected.replace(userHome.replaceAll("\\", "/"), "~")}/repo/`);
  }
});

test("missing settings keep the old location, while invalid directories cannot create elsewhere", async () => {
  expect(await harness().root("/home/user")).toBe("/home/user/.herdr/worktrees");
  for (const directory of ["", "   ", 42, {}, "relative/worktrees", "C:relative"]) {
    const { root } = harness(null, JSON.stringify({ worktrees: { directory } }));
    await rejects(root("/home/user"), /worktrees.directory/);
  }
  await rejects(harness(null, "{").root("/home/user"));
});

function execute(command: string, args: Array<string>, { cwd }: { cwd: string }) {
  const result = Bun.spawnSync([command, ...args], { cwd, stdout: "pipe", stderr: "pipe" });
  return { code: result.exitCode, stdout: result.stdout.toString(), stderr: result.stderr.toString() };
}

function fixtureGit(cwd: string, ...args: Array<string>) {
  const result = execute("git", args, { cwd });
  if (result.code !== 0) {
    throw new Error(result.stderr);
  }
  return result.stdout.trim();
}

async function withLinkedCheckout(
  runTest: (main: string, linked: string) => Promise<void>,
  name = "linked with spaces",
) {
  const folder = await mkdtemp(
    join(process.env.HERDR_TEST_TMPDIR ?? (process.platform === "linux" ? "/var/tmp" : tmpdir()), "herdr-worktree-"),
  );
  try {
    const root = await realpath(folder);
    const main = join(root, "main"),
      linked = join(root, name);
    fixtureGit(root, "init", "--initial-branch=main", main);
    fixtureGit(
      main,
      "-c",
      "user.name=Test",
      "-c",
      "user.email=test@example.com",
      "commit",
      "--no-gpg-sign",
      "--allow-empty",
      "-m",
      "fixture",
    );
    fixtureGit(main, "worktree", "add", "-b", "linked", linked);
    await runTest(main, linked);
  } finally {
    await rm(folder, { recursive: true, force: true });
  }
}

function removeDialog(
  folder: string,
  {
    branch,
    exec = execute,
    terminals = () => [],
    sleep = async () => {},
  }: {
    branch?: string;
    exec?: typeof execute;
    terminals?: () => Array<{ address: string; state: string }>;
    sleep?: () => Promise<void>;
  } = {},
) {
  const closedSpaces: Array<{ id: string; checkoutPresent: boolean }> = [];
  const closedOverlays: Array<string> = [];
  const { worktree, snapshot } = harness(null, null, {
    home: () => folder,
    props: () => ({ space: "target", action: "remove", overlay: "dialog", branch }),
    InputState: { new: () => ({ on() {}, focus() {} }) },
    run: (command: string, args: { id: string }) => {
      if (command === "space.close") {
        closedSpaces.push({ id: args.id, checkoutPresent: existsSync(folder) });
      }
    },
    closeOverlay: (id: string) => closedOverlays.push(id),
    terminals,
    exec,
  });
  snapshot(
    [{ id: "target", name: "Worktree", folder, tabs: [{ id: "tab" }] }],
    [{ tab: "tab", terminal: "t1", cwd: folder }],
  );
  let pending = Promise.resolve();
  const cx = {
    notify() {},
    sleep,
    stop_propagation() {},
    focus_handle: () => ({ focus() {} }),
    spawn: (task: (context: { notify(): void }) => Promise<void>) => {
      pending = task(cx);
    },
  };
  worktree.init({}, cx);
  return {
    worktree,
    snapshot,
    closedSpaces,
    closedOverlays,
    ready: pending,
    enter: async () => {
      worktree.dialog().handler("on_key_down")({ key: "enter" }, cx);
      await pending;
    },
  };
}

test("remove leaves the main checkout and its space alone on Enter and with a branch prop", async () => {
  await withLinkedCheckout(async (main) => {
    for (const branch of [undefined, "main"]) {
      const dialog = removeDialog(main, { branch });
      await dialog.ready;
      if (!branch) {
        await dialog.enter();
      }
      expect(dialog.closedSpaces).toEqual([]);
      expect(dialog.closedOverlays).toEqual([]);
      expect(textOf(dialog.worktree.render())).toContain("This is the repository's main checkout");
      expect(dialog.worktree.error).toBe("");
      expect(existsSync(main)).toBe(true);
    }
  });
});

test("remove shows a locked checkout's reason and keeps the space open", async () => {
  await withLinkedCheckout(async (main, linked) => {
    fixtureGit(
      main,
      "worktree",
      "lock",
      "--reason",
      "Réservé for another machine\nLeave this checkout in place",
      linked,
    );
    const dialog = removeDialog(linked);
    await dialog.ready;
    await dialog.enter();
    const message = textOf(dialog.worktree.render());
    expect(message).toContain("This worktree is locked:");
    expect(message).toContain("Réservé for another machine");
    expect(message).toContain("Leave this checkout in place");
    expect(dialog.closedSpaces).toEqual([]);
    expect(dialog.closedOverlays).toEqual([]);
    expect(existsSync(linked)).toBe(true);
  });
});

test("remove lets Git resolve the checkout when its listed path is spelled differently", async () => {
  await withLinkedCheckout(async (_main, linked) => {
    const top = fixtureGit(linked, "rev-parse", "--show-toplevel");
    const record = `worktree ${top}`;
    const differentlySpelled = record.replace(/linked with spaces$/, "LINKED WITH SPACES");
    expect(differentlySpelled).not.toBe(record);
    const dialog = removeDialog(linked, {
      exec: (command, args, options) => {
        const result = execute(command, args, options);
        if (args.includes("worktree") && args.includes("list") && args.includes("--porcelain")) {
          const records = result.stdout.split("\0");
          expect(records).toContain(record);
          result.stdout = records.map((line) => (line === record ? differentlySpelled : line)).join("\0");
        }
        return result;
      },
    });
    await dialog.ready;
    await dialog.enter();
    expect(dialog.worktree.error).toBe("");
    expect(dialog.closedSpaces).toEqual([{ id: "target", checkoutPresent: true }]);
    expect(existsSync(linked)).toBe(false);
  });
});

test("remove reports a late Git refusal after closing the space", async () => {
  await withLinkedCheckout(async (main, linked) => {
    const dialog = removeDialog(linked, {
      exec: (command, args, options) => {
        if (args[0] === "worktree" && args[1] === "remove") {
          fixtureGit(main, "worktree", "lock", "--reason", "locked just before removal", linked);
        }
        return execute(command, args, options);
      },
    });
    await dialog.ready;
    await dialog.enter();
    expect(dialog.worktree.error).toContain("locked just before removal");
    expect(dialog.closedSpaces).toEqual([{ id: "target", checkoutPresent: true }]);
    expect(dialog.closedOverlays).toEqual([]);
    expect(existsSync(linked)).toBe(true);
  });
});

test("remove warns about new changes and waits for the space's terminal before running Git", async () => {
  await withLinkedCheckout(async (main, linked) => {
    let state = "live";
    const dialog = removeDialog(linked, {
      terminals: () => [
        { address: "t1", state },
        { address: "t2", state: "live" },
      ],
      sleep: async () => {
        expect(dialog.closedSpaces).toEqual([{ id: "target", checkoutPresent: true }]);
        expect(existsSync(linked)).toBe(true);
        state = "finished";
      },
      exec: (command, args, options) => {
        if (args[0] === "worktree" && args[1] === "remove") {
          expect(state).toBe("finished");
        }
        return execute(command, args, options);
      },
    });
    await dialog.ready;
    await writeFile(join(linked, "untracked.txt"), "uncommitted");
    await dialog.enter();
    expect(textOf(dialog.worktree.render())).toContain("It has uncommitted changes");
    expect(dialog.closedSpaces).toEqual([]);
    expect(existsSync(join(linked, "untracked.txt"))).toBe(true);

    await dialog.enter();
    expect(dialog.closedSpaces).toEqual([{ id: "target", checkoutPresent: true }]);
    expect(dialog.closedOverlays).toEqual(["dialog"]);
    expect(existsSync(linked)).toBe(false);
    expect(fixtureGit(main, "branch", "--list", "linked")).toBe("linked");
  });
});

test("removal never closes a session that has moved to another checkout during review", async () => {
  await withLinkedCheckout(async (main, linked) => {
    const dialog = removeDialog(linked);
    await dialog.ready;
    dialog.snapshot(
      [{ id: "target", name: "Worktree", folder: linked, tabs: [{ id: "tab" }] }],
      [{ tab: "tab", terminal: "t1", cwd: main }],
    );
    await dialog.enter();
    expect(dialog.closedSpaces).toEqual([]);
    expect(dialog.worktree.error).toContain("changed");
    expect(existsSync(linked)).toBe(true);
  });
});

test("a locked checkout with a newline in its path is recognized before closing its space", async () => {
  await withLinkedCheckout(async (main, linked) => {
    fixtureGit(main, "worktree", "lock", "--reason", "local changes", linked);
    const dialog = removeDialog(linked);
    await dialog.ready;
    await dialog.enter();
    expect(dialog.closedSpaces).toEqual([]);
    expect(dialog.worktree.error).toContain("local changes");
    expect(existsSync(linked)).toBe(true);
  }, "linked\nwith spaces");
});
