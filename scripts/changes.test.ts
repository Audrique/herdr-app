import { test, expect } from "bun:test";
import { readFile } from "node:fs/promises";

const source = await readFile(new URL("../defaults/mods/changes/main.js", import.meta.url), "utf8");
const filesSource = await readFile(new URL("../defaults/mods/files/main.js", import.meta.url), "utf8");
const rowsSource = source.slice(source.indexOf("const untab ="), source.indexOf("\nexport default class"));
const diffRows = new Function(`${rowsSource}; return diffRows;`)();
const dialogKeys = await readFile(new URL("../defaults/shared/dialog-keys.js", import.meta.url), "utf8");
const listIndex = new Function(
  `${dialogKeys.replace(/^import [^;]+;/gm, "").replace(/^export /gm, "")}; return listIndex;`,
)();

const scroll = {
  new: () => ({
    last: -1,
    offset: () => ({ x: 0, y: 0 }),
    viewport_size: () => ({ width: 300, height: 124 }),
    scroll_to_item(index: number) {
      this.last = index;
    },
  }),
};

class Utility {
  enabled = false;
  inside = false;
  pane = false;
  move: (key: string) => void;
  constructor(_name: string, cx: unknown, move: (key: string, cx: unknown) => void) {
    this.move = (key) => move(key, cx);
  }
  typing = false;
  input(typing: boolean) {
    this.typing = typing;
  }
  normal() {
    this.input(false);
    this.select();
  }
  select() {
    this.inside = true;
    this.pane = false;
  }
  back() {
    this.inside = false;
    this.pane = true;
  }
}

test("Changes keeps tab indentation, to the next 4-column stop", () => {
  const rows = diffRows(["@@ -1,2 +1,2 @@", "-\tif x {", "+\t\tif x {", " a\tb", "+    spaces"]);
  expect(rows.map((r: { text: string }) => r.text)).toEqual([
    "@@ -1,2 +1,2 @@",
    "    if x {",
    "        if x {",
    "a   b",
    "    spaces",
  ]);
});

// A timer turn runs every promise continuation that is ready.
const settled = () => new Promise((resolve) => setTimeout(resolve));
const held = () => {
  let release!: () => void;
  const wait = new Promise<void>((resolve) => {
    release = resolve;
  });
  return { wait, release };
};
const never = new Promise<void>(() => {});
type Answer<T> = T & { wait?: Promise<void>; fail?: boolean };

// The panel on a machine with git repos /repo-a and /repo-b; any other folder is not a repo.
// Each git status in a repo, and each read of a file, takes the next answer queued for it, after its
// wait; without one, a repo has one untracked file (a.txt, b.txt) and a file reads "text".
async function panel(
  statuses: Record<string, Answer<{ files: string[] }>[]> = {},
  reads: Record<string, Answer<{ text: string }>[]> = {},
  both = false,
  startDelay = 50,
) {
  const at = { cwd: "/repo-a", active: true, mode: "whistle", focus: "terminal" };
  const commands: string[] = [];
  const handlers = new Map<string, (event: object, cx: unknown) => void>();
  let draft = "";
  const input = {
    on: (name: string, callback: (event: object, cx: unknown) => void) => handlers.set(name, callback),
    value: () => draft,
    set_value(value: string) {
      draft = value;
      handlers.get("change")?.({}, cx);
    },
    focus() {
      at.focus = "input";
      handlers.get("focus")?.({}, cx);
    },
    blur() {
      if (at.focus === "input") handlers.get("blur")?.({}, cx);
      at.focus = "terminal";
    },
  };
  const directoryEntries = new Set(["a.txt"]);
  const asked: string[] = [],
    vm = {};
  let now = 1;
  const sleepers: { at: number; wake: () => void }[] = [];
  const watches = new Set<(paths: string[]) => void>();
  const define = (source: string) =>
    new Function(
      "View",
      "InputState",
      "Utility",
      "ScrollHandle",
      "VirtualListScrollHandle",
      "listIndex",
      "settings",
      "shared",
      "run",
      "spaces",
      "panes",
      "focused",
      "exec",
      "readTextFile",
      "watchFolder",
      "window",
      "globalThis",
      "Date",
      source.replace(/^import [^;]+;/gm, "").replace("export default class", "return class"),
    )(
      class {},
      { new: () => input },
      Utility,
      scroll,
      scroll,
      listIndex,
      () => ({ font_size: 11 }),
      () => ({ mode: at.mode }),
      (command: string) => {
        commands.push(command);
        if (command === "pane.focus") input.blur();
      },
      () => [{ active: true, folder: at.cwd, machine: null }],
      () => [],
      () => ({ pane: "p1" }),
      async (command: string, args: string[], { cwd }: { cwd: string }) => {
        if (command === "sh")
          return { code: 0, stdout: [...directoryEntries].map((entry) => `f\0${entry}\0`).join(""), stderr: "" };
        const repo = /^\/repo-[ab]/.exec(cwd)?.[0];
        if (!repo) return { code: 128, stdout: "", stderr: "not a git repository" };
        if (args.includes("--show-toplevel")) return { code: 0, stdout: `${repo}\n`, stderr: "" };
        if (args.includes("status")) {
          asked.push(repo);
          const answer = statuses[repo]?.shift() ?? { files: [`${repo.slice(-1)}.txt`] };
          await answer.wait;
          if (answer.fail) return { code: 128, stdout: "", stderr: "fatal: bad object HEAD" };
          return { code: 0, stdout: answer.files.map((f) => `?? ${f}\0`).join(""), stderr: "" };
        }
        if (args.includes("HEAD")) return { code: 128, stdout: "", stderr: "no HEAD" };
        return { code: 0, stdout: "", stderr: "" };
      },
      async (path: string) => {
        const answer = reads[path]?.shift() ?? { text: "text\n" };
        await answer.wait;
        return answer.text;
      },
      () => {
        let deliver!: (paths: string[]) => void;
        const promise = new Promise<string[]>((resolve) => {
          deliver = resolve;
          watches.add(resolve);
        });
        return Object.assign(promise, {
          cancel() {
            watches.delete(deliver);
            deliver([]);
          },
        });
      },
      () => ({ active: at.active }),
      vm,
      { now: () => now },
    );
  const Changes = define(source),
    view = new Changes();
  const ticks: ((cx: unknown) => void)[] = [];
  const cx = {
    focus_handle: () => ({
      focus() {
        input.blur();
        at.focus = "editor";
      },
      is_focused: () => at.focus === "editor",
    }),
    timer: {
      every(_interval: number, tick: (cx: unknown) => void) {
        ticks.push(tick);
      },
    },
    sleep(ms: number) {
      return new Promise<void>((wake) => sleepers.push({ at: now + ms, wake }));
    },
    notify() {},
    spawn(task: (cx: unknown) => Promise<unknown>) {
      let done = false;
      task(cx).finally(() => {
        done = true;
      });
      return { is_done: () => done };
    },
  };
  const wait = async (ms: number) => {
    const until = now + ms;
    for (;;) {
      sleepers.sort((a, b) => a.at - b.at);
      const next = sleepers[0];
      if (!next || next.at > until) break;
      now = next.at;
      sleepers.shift()?.wake();
      await settled();
    }
    now = until;
    await settled();
  };
  view.init({}, cx);
  const files = both ? new (define(filesSource))() : null;
  files?.init({}, cx);
  await settled();
  await wait(startDelay);
  const show = async (cwd: string) => {
    at.cwd = cwd;
    view.refresh(cx);
    await settled();
    await wait(50);
  };
  const edit = async (name = "a.txt") => {
    now++;
    directoryEntries.add(name);
    const listeners = [...watches];
    watches.clear();
    for (const deliver of listeners) deliver([`${at.cwd}/${name}`]);
    await settled();
  };
  return {
    view,
    files,
    cx,
    commands,
    show,
    asked,
    edit,
    at,
    wait,
    poll: async () => {
      for (const tick of ticks) tick(cx);
      await settled();
      await wait(50);
    },
    paths: () => view.files.map((f: { path: string }) => f.path),
    preview: () => view.rows.map((r: { text: string }) => r.text),
  };
}

test("Changes follows file focus, clamps navigation, and reveals the selected path after a refresh", async () => {
  const files = ["a", "b", "c", "d", "e"];
  const h = await panel(
    { "/repo-a": [{ files }, { files: ["0", ...files] }] },
    { "/repo-a/d": [{ text: "chosen\n" }] },
  );
  const { view } = h,
    { nav } = view;
  nav.enabled = true;
  nav.select();
  expect(view.syncFocus()).toBe(true);
  nav.move("up");
  expect(view.open).toBe("a");
  nav.move("page-down");
  await settled();
  expect(view.open).toBe("d");
  expect(view.listScroll.last).toBe(3);
  expect(h.preview()).toEqual(["@@ -0,0 +1,1 @@", "chosen"]);
  nav.move("last");
  nav.move("down");
  expect(view.open).toBe("e");
  nav.move("first");
  nav.move("down");
  view.syncFocus();
  expect(view.open).toBe("b");
  await h.edit();
  await h.wait(50);
  view.syncFocus();
  expect(view.open).toBe("b");
  expect(view.listScroll.last).toBe(2);
});

test("Diff moves by code lines across hunks, scrolls, and backs out one level at a time", async () => {
  const { view, cx, commands } = await panel();
  const { nav } = view;
  nav.enabled = true;
  nav.select();
  view.input.set_value("keep draft");
  view.setLines(["@@ -1 +1 @@", "-first", "+second", "@@ -9 +9 @@", " same", "+four", "+five", "+six", "+seven"]);
  nav.move("pick");
  expect(view.expanded).toBe(true);
  expect(view.syncFocus()).toBe(false);
  nav.move("up");
  expect(view.diffScroll.last).toBe(1);
  nav.move("down");
  nav.move("down");
  expect(view.diffScroll.last).toBe(4);
  nav.move("last");
  nav.move("down");
  expect(view.diffScroll.last).toBe(8);
  nav.move("page-up");
  expect(view.diffScroll.last).toBe(2);
  nav.move("first");
  expect(view.diffScroll.last).toBe(1);
  nav.move("right");
  expect(view.pan).toBeGreaterThan(300);
  nav.move("left");
  expect(view.pan).toBe(0);
  view.showDiff(cx, 6);
  expect(view.diffScroll.last).toBe(6);
  nav.move("cancel");
  expect(view.expanded).toBe(false);
  expect(view.syncFocus()).toBe(true);
  nav.move("cancel");
  expect(nav.pane).toBe(true);
  expect(view.message).toBe("keep draft");
  expect(commands).toEqual([]);
});

test("Changes yields to the draft, resumes the previous focus on Esc and clears expansion on direct exit", async () => {
  const { view, cx, at, commands } = await panel();
  const { nav } = view;
  nav.enabled = true;
  nav.select();
  nav.move("pick");
  view.syncFocus();
  nav.move("type");
  expect(at.focus).toBe("input");
  expect(nav.typing).toBe(true);
  view.input.set_value("jiGgp");
  nav.move("cancel");
  expect(view.expanded).toBe(true);
  view.leaveEditor(cx);
  expect(nav.typing).toBe(false);
  expect(at.focus).toBe("terminal");
  expect(commands).toEqual(["pane.focus"]);
  expect(view.expanded).toBe(true);
  expect(nav.inside).toBe(true);
  nav.inside = false; // Whistle's p jumps straight to the terminal.
  view.syncFocus();
  expect(view.expanded).toBe(false);
  expect(view.message).toBe("jiGgp");
  nav.move("type");
  expect(at.focus).toBe("terminal");
  at.mode = "type";
  view.input.focus();
  view.clickPanel();
  expect(nav.inside).toBe(true);
  expect(at.focus).toBe("terminal");
  expect(commands).toEqual(["pane.focus", "pane.focus"]);
});

test("Changes supports click selection, empty lists and opt-out copies without stealing navigation", async () => {
  const h = await panel({ "/repo-a": [{ files: ["a"] }, { files: [] }] });
  const { view, cx } = h,
    { nav } = view;
  view.clickPanel();
  expect(nav.inside).toBe(false);
  view.pick("a", cx);
  expect(view.open).toBeNull(); // Legacy panels can still collapse the preview.
  view.pick("a", cx);
  nav.enabled = true;
  view.clickPanel();
  expect(nav.inside).toBe(true);
  view.pick("a", cx);
  expect(view.open).toBe("a");
  nav.move("pick");
  await h.edit();
  await h.wait(50);
  expect(view.expanded).toBe(false);
  nav.move("last");
  nav.move("pick");
  expect(view.open).toBeNull();
  view.clickPanel(true);
  expect(nav.pane).toBe(true);
});

test.each([
  ["Bengali spacing marks", "বাংলা ".repeat(8) + "END", 51],
  ["tab-indented CJK glyphs", "\t" + "界".repeat(20) + "END", 47],
])("Changes leaves horizontal room for %s", async (_name, text, columns) => {
  const h = await panel({}, { "/repo-a/a.txt": [{ text }] });
  expect(h.view.longest).toBeGreaterThanOrEqual(columns);
});

test("Changes follows a space switch while the last repo's preview never finishes", async () => {
  const h = await panel({}, { "/repo-a/a.txt": [{ text: "", wait: never }] });
  expect(h.paths()).toEqual(["a.txt"]);
  await h.show("/repo-b");
  expect(h.paths()).toEqual(["b.txt"]);
  await h.show("/plain");
  expect(h.paths()).toEqual([]);
  expect(h.view.error).toBe("Not a git repository");
});

test("Changes runs one load at a time in a repo, even when the one it left finishes late", async () => {
  const preview = held(),
    status = held();
  const h = await panel(
    { "/repo-b": [{ files: ["b.txt"], wait: status.wait }] },
    { "/repo-a/a.txt": [{ text: "text\n", wait: preview.wait }] },
  );
  await h.show("/repo-b");
  preview.release();
  await settled();
  h.view.refresh(h.cx);
  await settled();
  expect(h.asked).toEqual(["/repo-a", "/repo-b"]);
  status.release();
  await settled();
  await h.wait(50);
  expect(h.paths()).toEqual(["b.txt"]);
  expect(h.view.loading).toBe(false);
});

test("Changes keeps the newer list when a load from an earlier visit to the repo finishes last", async () => {
  const first = held();
  const h = await panel({ "/repo-a": [{ files: ["old.txt"], wait: first.wait }, { files: ["new.txt"] }] });
  await h.show("/repo-b");
  await h.show("/repo-a");
  expect(h.paths()).toEqual(["new.txt"]);
  first.release();
  await settled();
  await h.wait(50);
  expect(h.paths()).toEqual(["new.txt"]);
  expect(h.view.loading).toBe(false);
});

test("Changes keeps the newer preview when one from an earlier visit to the repo finishes last", async () => {
  const first = held();
  const h = await panel({}, { "/repo-a/a.txt": [{ text: "old\n", wait: first.wait }, { text: "new\n" }] });
  await h.show("/repo-b");
  await h.show("/repo-a");
  expect(h.preview()).toEqual(["@@ -0,0 +1,1 @@", "new"]);
  first.release();
  await settled();
  expect(h.preview()).toEqual(["@@ -0,0 +1,1 @@", "new"]);
});

test("Files and Changes use one status and both catch edits during it", async () => {
  const first = held();
  const h = await panel({ "/repo-a": [{ files: [], wait: first.wait }, { files: ["a.txt"] }] }, {}, true);
  expect(h.asked).toEqual(["/repo-a"]);
  await h.edit();
  await h.edit();
  expect(h.asked).toEqual(["/repo-a"]);
  first.release();
  await settled();
  await h.wait(50);
  await h.poll();
  expect(h.asked).toEqual(["/repo-a", "/repo-a"]);
  expect(h.paths()).toEqual(["a.txt"]);
  expect(h.files.marks).toEqual({ "/repo-a/a.txt": "A" });
});

test("Files lists a file created between its directory listing and the Git scan", async () => {
  const h = await panel({ "/repo-a": [{ files: ["created.txt"] }] }, {}, true, 0);
  await h.edit("created.txt");
  await h.wait(50);
  await h.poll();
  expect(h.files.entries.get("").map((entry: { name: string }) => entry.name)).toContain("created.txt");
  expect(h.files.marks).toEqual({ "/repo-a/created.txt": "A" });
  expect(h.asked).toEqual(["/repo-a"]);
});

test("Changes backs off a slow poll until five scan lengths after it finished", async () => {
  const first = held();
  const h = await panel({ "/repo-a": [{ files: [], wait: first.wait }] });
  await h.wait(5000);
  first.release();
  await settled();
  await h.wait(24900);
  await h.poll();
  expect(h.asked).toEqual(["/repo-a"]);
  await h.wait(200);
  await h.poll();
  expect(h.asked).toEqual(["/repo-a", "/repo-a"]);
});

test("Changes doesn't rescan in a loop when git status keeps failing after an edit", async () => {
  const failing = Array.from({ length: 50 }, () => ({ files: [], fail: true }));
  const h = await panel({ "/repo-a": failing });
  expect(h.view.error).toContain("bad object HEAD");
  const before = h.asked.length;
  await h.edit();
  for (let frame = 0; frame < 60; frame++) {
    h.view.refreshIfDue(h.cx);
    await h.wait(16);
  }
  expect(h.asked.length - before).toBeLessThanOrEqual(1);
});

test("Files and Changes space out watch scans, pause while unfocused and catch up once", async () => {
  const first = held();
  const h = await panel({ "/repo-a": [{ files: [], wait: first.wait }] }, {}, true);
  await h.wait(5000);
  first.release();
  await h.wait(50);
  await h.edit();
  await h.edit();
  await h.wait(5000);
  await h.poll();
  expect(h.asked).toEqual(["/repo-a"]);

  h.at.active = false;
  await h.edit();
  await h.wait(30000);
  await h.poll();
  expect(h.asked).toEqual(["/repo-a"]);

  h.at.active = true;
  await h.poll();
  expect(h.asked).toEqual(["/repo-a", "/repo-a"]);
  expect(h.paths()).toEqual(["a.txt"]);
  expect(h.files.marks).toEqual({ "/repo-a/a.txt": "A" });
  await h.poll();
  expect(h.asked).toEqual(["/repo-a", "/repo-a"]);
});
