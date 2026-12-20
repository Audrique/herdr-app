import { frontend } from "./frontend";
import { test, expect } from "bun:test";
import { readFile, mkdtemp, mkdir, writeFile, rm, symlink } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";

const source = frontend("mods/files/main.ts");
const directorySource = source.slice(
  source.indexOf("async function directory("),
  source.indexOf("\nexport default class"),
);
const loadDirectory = (exec: Function, platform: string, settings = {}) =>
  new Function("exec", "window", "settings", `${directorySource}; return directory;`)(
    exec,
    () => ({ platform }),
    () => settings,
  );
const directory = loadDirectory(
  async (command: string, args: string[]) => {
    // Hidden like the app's spawns: a visible console would give PowerShell UTF-8 and hide code page bugs.
    const p = Bun.spawn([command, ...args], { stdout: "pipe", stderr: "pipe", windowsHide: true });
    const [code, stdout, stderr] = await Promise.all([
      p.exited,
      new Response(p.stdout).text(),
      new Response(p.stderr).text(),
    ]);
    return { code, stdout, stderr };
  },
  process.platform === "win32" ? "windows" : process.platform,
);

const dialogKeys = frontend("shared/dialog-keys.ts");
const listIndex = new Function(
  `${dialogKeys.replace(/^import [^;]+;/gm, "").replace(/^export /gm, "")}; return listIndex;`,
)();

// Exercise the real render callbacks, cursor and lazy directory loads without GPUI.
async function inspector(text = "😸\r\n\ntext\nmore\nend\n") {
  const state = { folder: "/repo", mode: "whistle", field: "files", enabled: true };
  const commands: string[] = [],
    outlines: string[] = [],
    clicks = new Map<string, () => void>();
  let readerKey: ((e: { keystroke: string }, context: typeof cx) => void) | undefined;
  let stopped = false;
  const pending: Promise<void>[] = [];
  const cx = {
    notify() {},
    stop_propagation() {
      stopped = true;
    },
    timer: { every() {} },
    spawn(task: (cx: unknown) => Promise<void>) {
      pending.push(task(cx));
    },
  };
  function element() {
    let id = "";
    const el: object = new Proxy(
      {},
      {
        get: (_, method) => {
          if (method === "name") return id;
          if (method === "id")
            return (name: string) => {
              id = name;
              return el;
            };
          if (method === "when") return (test: boolean, apply: (node: object) => object) => (test ? apply(el) : el);
          if (method === "on_key_down" && id === "files-preview")
            return (handler: typeof readerKey) => {
              readerKey = handler;
              return el;
            };
          if (method === "on_click")
            return (click: (event: object, context: typeof cx) => void) => {
              clicks.set(id, () => click({}, cx));
              return el;
            };
          if (method === "on_size_change")
            return (resize: (size: { height: number }, context: typeof cx) => void) => {
              resize({ height: 120 }, cx);
              return el;
            };
          return () => el;
        },
      },
    );
    return el;
  }
  const folders: Record<string, string> = {
    "/repo": "d\0src\0f\0top.txt\0",
    "/repo/src": "d\0lib\0f\0util.ts\0",
    "/repo/src/lib": "f\0deep.ts\0",
  };
  const scroll = {
    last: -1,
    viewport_size: () => ({ height: 120 }),
    scroll_to_item(index: number) {
      this.last = index;
    },
  };
  const editor = {
    range: { start: 0, end: 0 },
    released: false,
    blurred: false,
    focus() {},
    on(_event: string, handler: () => void) {
      this.focus = handler;
    },
    selected_range() {
      return this.range;
    },
    set_selected_range(range: { start: number; end: number }) {
      this.range = range;
    },
    blur() {
      this.blurred = true;
    },
    release() {
      this.released = true;
    },
  };
  const globals = {
    View: class {},
    div: element,
    svg: element,
    v_flex: element,
    h_flex: element,
    listIndex,
    Scrollbar: { vertical: element },
    ScrollHandle: { new: () => scroll },
    Editor: { new: element },
    EditorState: { new: (options: object) => Object.assign(editor, options) },
    settings: () => ({ font_size: 20, zoom: 1 }),
    theme: () => ({}),
    props: () => ({ bare: true }),
    focused: () => null,
    window: () => ({}),
    shared: () => state,
    spaces: () => [{ active: true, machine: "remote", folder: state.folder }],
    run: (command: string) => commands.push(command),
    readTextFile: async () => text,
    exec: async (cmd: string, args: string[]) =>
      cmd === "sh" ? { code: 0, stdout: folders[args.at(-1) ?? ""] ?? "" } : { code: 1 },
    Utility: class {
      constructor(
        public field: string,
        _cx: unknown,
        public move: (key: string, cx: unknown) => void,
      ) {}
      get enabled() {
        return state.enabled;
      }
      get inside() {
        return this.enabled && state.mode === "whistle" && this.field === state.field;
      }
      get pane() {
        return this.enabled && state.field === "panel";
      }
      select() {
        if (this.enabled && state.mode === "whistle") state.field = this.field;
      }
      back() {
        if (this.enabled && state.mode === "whistle") state.field = "panel";
      }
      close() {
        commands.push("close");
      }
      restoreFocus(editor: { blur(): void }) {
        editor.blur();
      }
      bindEditor(el: object) {
        return el;
      }
      mark(el: { name: string }, selected: boolean) {
        if (this.inside && selected) outlines.push(el.name);
        return el;
      }
      frame(el: { name: string }) {
        if (this.pane) outlines.push(el.name);
        return el;
      }
    },
  };
  const Files = new Function(
    ...Object.keys(globals),
    source.replace(/^import [^;]+;/gm, "").replace("export default class", "return class"),
  )(...Object.values(globals));
  const view = new Files();
  const render = async () => {
    await Promise.all(pending.splice(0));
    outlines.length = 0;
    clicks.clear();
    readerKey = undefined;
    view.render(cx);
    return [...outlines];
  };
  view.init({}, cx);
  await render();
  return {
    view,
    state,
    commands,
    scroll,
    editor,
    folders,
    render,
    previewKey: (keystroke: string) => {
      stopped = false;
      if (!readerKey) throw new Error("Missing Files preview handler");
      readerKey({ keystroke }, cx);
      return stopped;
    },
    key: (key: string) => {
      view.nav.move(key, cx);
      return render();
    },
    click: (id: string) => {
      const click = clicks.get(id);
      if (!click) throw new Error(`Missing Files click target ${id}`);
      click();
      return render();
    },
    refresh: () => {
      view.refresh(cx);
      return render();
    },
  };
}

test("Files follows visible tree rows, expands and collapses directories, and clamps at both ends", async () => {
  const h = await inspector();
  expect(await h.key("up")).toEqual(["file-src"]);
  expect(await h.key("right")).toEqual(["file-src"]);
  expect(await h.key("right")).toEqual(["file-src/lib"]);
  await h.key("pick");
  expect(await h.key("down")).toEqual(["file-src/lib/deep.ts"]);
  expect(h.scroll.last).toBe(2);
  expect(await h.key("left")).toEqual(["file-src/lib"]);
  await h.key("left");
  expect(await h.key("down")).toEqual(["file-src/util.ts"]);
  expect(await h.key("last")).toEqual(["file-top.txt"]);
  expect(await h.key("down")).toEqual(["file-top.txt"]);
  expect(await h.key("page-up")).toEqual(["file-src"]);
  expect(await h.key("page-down")).toEqual(["file-top.txt"]);
  expect(await h.key("first")).toEqual(["file-src"]);
  expect(h.commands).toEqual([]);
});

test("Files restores the selected path across refreshes and visits, even when its index changes", async () => {
  const h = await inspector();
  await h.click("file-src");
  await h.key("down");
  h.folders["/repo/src"] += "d\0another\0";
  expect(await h.refresh()).toEqual(["file-src/lib"]);
  expect(h.scroll.last).toBe(2);
  h.state.folder = "/other";
  await h.refresh();
  h.state.folder = "/repo";
  expect(await h.refresh()).toEqual(["file-src/lib"]);
  h.folders["/repo/src"] = "";
  expect(await h.refresh()).toEqual(["file-src"]);
});

test("Files moves through a readonly preview in UTF-16 offsets; Esc restores the row, then the pane", async () => {
  const h = await inspector();
  await h.key("last");
  expect(await h.key("pick")).toEqual(["files-preview"]);
  expect(h.editor).toMatchObject({ readonly: true });
  for (const [key, at] of [
    ["up", 0],
    ["down", 4],
    ["down", 5],
    ["last", 15],
    ["down", 15],
    ["page-up", 4],
    ["page-down", 15],
    ["first", 0],
  ] as const) {
    await h.key(key);
    expect(h.editor.range).toEqual({ start: at, end: at });
  }
  h.editor.range = { start: 7, end: 8 };
  await h.key("up");
  expect(h.editor.range.start).toBe(4);
  h.editor.focus();
  expect(h.editor.blurred).toBe(true);
  expect(await h.key("cancel")).toEqual(["file-top.txt"]);
  expect(h.editor.released).toBe(true);
  expect(h.scroll.last).toBe(1);
  expect(await h.key("cancel")).toEqual(["files"]);
  expect(await h.key("up")).toEqual(["files"]);
  expect(h.commands).toEqual([]);
});

test("Files clicks select the row or preview; a failed preview stays navigable", async () => {
  const h = await inspector("binary\0");
  expect(await h.click("files-header")).toEqual(["files"]);
  expect(await h.click("file-top.txt")).toEqual(["files-preview"]);
  expect(h.view.fileError).toContain("Binary");
  expect(await h.key("down")).toEqual(["files-preview"]);
  expect(await h.click("files-back")).toEqual(["file-top.txt"]);
  await h.click("files-close");
  expect(h.commands).toEqual(["close"]);
});

test("Escape returns to the tree while a Whistle click still has native preview focus", async () => {
  const h = await inspector();
  await h.click("file-top.txt");
  expect(h.previewKey("ctrl-escape")).toBe(false);
  expect(h.previewKey("escape")).toBe(true);
  expect(h.editor.released).toBe(true);
  expect(await h.render()).toEqual(["file-top.txt"]);
});

test("Files never captures TYPE or an unmanaged editor", async () => {
  for (const enabled of [true, false]) {
    const h = await inspector();
    h.state.enabled = enabled;
    h.state.mode = enabled ? "type" : "whistle";
    expect(await h.click("file-top.txt")).toEqual([]);
    h.editor.focus();
    expect(h.editor.blurred).toBe(false);
    expect(h.previewKey("escape")).toBe(false);
    await h.key("cancel");
    expect(h.view.file).toBe("top.txt");
    expect(h.commands).toEqual([]);
  }
});

test("Files previews guest files under / without constructing a UNC path", async () => {
  const reads: string[] = [];
  const Files = new Function(
    "View",
    "readTextFile",
    `${source.replace(/^import [^;]+;/gm, "").replace("export default class", "class")}; return Files;`,
  )(class {}, async (path: string) => {
    reads.push(path);
    return null;
  });
  const files = new Files();
  files.root = "/";
  files.current = () => true;
  let pending: Promise<void> | undefined;
  files.show("etc/hosts", {
    spawn: (f: (cx: { notify(): void }) => Promise<void>) => {
      pending = f({ notify() {} });
    },
  });
  await pending;
  expect(reads).toEqual(["/etc/hosts"]);
});

test("Files retries a remote Windows directory with PowerShell on that machine", async () => {
  const calls: { command: string; args: string[]; on: string }[] = [];
  const list = loadDirectory(async (command: string, args: string[], options: { on: string }) => {
    calls.push({ command, args, on: options.on });
    if (command === "sh") throw new Error("herdr.exec: cannot start sh: program not found");
    return { code: 0, stdout: '{"name":"中文.txt","dir":false}', stderr: "" };
  }, "linux");
  const path = "C:/O’Brien's $folder";
  expect(await list(path, "winvm")).toEqual([{ name: "中文.txt", dir: false }]);
  expect(calls.map((c) => [c.command, c.on])).toEqual([
    ["sh", "winvm"],
    ["powershell", "winvm"],
  ]);
  expect(calls[0].args.at(-1)).toBe(path);
  expect(calls[1].args.at(-1)).toContain("'C:/O’’Brien''s $folder'");
  expect(calls[1].args.at(-1)).toContain("[Console]::OutputEncoding");
});

test("Files does not mask remote command failures with PowerShell", async () => {
  for (const failure of [
    new Error("connection lost"),
    new Error("cannot start sh: permission denied"),
    { code: 1, stdout: "", stderr: "folder denied" },
  ]) {
    const calls: string[] = [];
    const list = loadDirectory(async (command: string) => {
      calls.push(command);
      if (failure instanceof Error) throw failure;
      return failure;
    }, "linux");
    await expect(list("/folder", "linuxvm")).rejects.toThrow(
      failure instanceof Error ? failure.message : failure.stderr,
    );
    expect(calls).toEqual(["sh"]);
  }
});

test("Files keeps remote POSIX directory listings on sh", async () => {
  const calls: string[] = [];
  const list = loadDirectory(async (command: string) => {
    calls.push(command);
    return { code: 0, stdout: "d\0folder\0f\0file.txt\0", stderr: "" };
  }, "windows");
  expect(await list("/folder", "linuxvm")).toEqual([
    { name: "folder", dir: true },
    { name: "file.txt", dir: false },
  ]);
  expect(calls).toEqual(["sh"]);
});

test("Files lists literal folder names, not shell expressions", async () => {
  const root = await mkdtemp(join(process.platform === "linux" ? "/var/tmp" : tmpdir(), "herdr-files-"));
  try {
    for (const name of ["Test Folder (ACME)", "O'Brien $folder; (ACME)", "O’Brien ‘quoted’ ‚low‛"]) {
      const folder = join(root, name);
      await mkdir(join(folder, "child"), { recursive: true });
      await writeFile(join(folder, "hello.txt"), "hello");
      const entries = await directory(folder, null);
      expect(entries.sort((a: { name: string }, b: { name: string }) => a.name.localeCompare(b.name))).toEqual([
        { name: "child", dir: true },
        { name: "hello.txt", dir: false },
      ]);
    }
  } finally {
    await rm(root, { recursive: true, force: true });
  }
});

test("Files preserves Unicode names when listing and expanding folders", async () => {
  const root = await mkdtemp(join(tmpdir(), "herdr-files-unicode-"));
  try {
    const folder = "中文目录 O'Brien (测试)",
      file = "项目说明.txt",
      child = "子文件.txt";
    await mkdir(join(root, folder));
    await writeFile(join(root, file), "hello");
    await writeFile(join(root, folder, child), "hello");
    const entries = await directory(root, null);
    expect(entries).toHaveLength(2);
    expect(entries).toContainEqual({ name: folder, dir: true });
    expect(entries).toContainEqual({ name: file, dir: false });
    expect(await directory(join(root, folder), null)).toEqual([{ name: child, dir: false }]);
  } finally {
    await rm(root, { recursive: true, force: true });
  }
});

test("Files follows directory links one level at a time", async () => {
  const root = await mkdtemp(join(tmpdir(), "herdr-files-links-"));
  try {
    const target = join(root, "versions");
    await mkdir(target);
    for (let minor = 1; minor <= 9; minor++) {
      await mkdir(join(target, `0.${minor}.0`));
    }
    await writeFile(join(target, "0.9.0", "STORY.md"), "story preview");
    await mkdir(join(root, ".hidden"));
    await writeFile(join(root, "ordinary.txt"), "ordinary");
    await symlink("versions", join(root, ".kb"), "dir");
    if (process.platform === "win32") await symlink(target, join(root, "junction"), "junction");
    await symlink(join(root, "ordinary.txt"), join(root, "file-link"), "file");
    await symlink(join(root, "missing"), join(root, "dangling"), "dir");
    // A cycle must be listed without recursively walking it.
    await symlink(target, join(target, "loop"), "dir");

    const entries = await directory(root, null);
    expect(entries).toHaveLength(process.platform === "win32" ? 7 : 6);
    if (process.platform === "win32") expect(entries).toContainEqual({ name: "junction", dir: true });
    expect(entries).toContainEqual({ name: ".kb", dir: true });
    expect(entries).toContainEqual({ name: "versions", dir: true });
    expect(entries).toContainEqual({ name: ".hidden", dir: true });
    expect(entries).toContainEqual({ name: "ordinary.txt", dir: false });
    expect(entries).toContainEqual({ name: "file-link", dir: false });
    expect(entries).toContainEqual({ name: "dangling", dir: false });
    const versions = await directory(join(root, ".kb"), null);
    expect(versions).toHaveLength(10);
    for (let minor = 1; minor <= 9; minor++) {
      expect(versions).toContainEqual({ name: `0.${minor}.0`, dir: true });
    }
    expect(versions).toContainEqual({ name: "loop", dir: true });
    expect(await directory(join(root, ".kb", "0.9.0"), null)).toEqual([{ name: "STORY.md", dir: false }]);
    expect(await readFile(join(root, ".kb", "0.9.0", "STORY.md"), "utf8")).toBe("story preview");
  } finally {
    await rm(root, { recursive: true, force: true });
  }
});

test("Files uses guest shell only for WSL or remote folders on Windows", async () => {
  for (const [platform, wsl, on, command] of [
    ["windows", null, null, "powershell"],
    ["windows", "Ubuntu", null, "sh"],
    ["windows", null, "remote", "sh"],
    ["linux", null, null, "sh"],
    ["macos", null, null, "sh"],
  ]) {
    const calls: [string, string[], unknown][] = [];
    const list = loadDirectory(
      async (name: string, args: string[], options: unknown) => {
        calls.push([name, args, options]);
        return { code: 0, stdout: name === "sh" ? "f\0note.txt\0" : '[{"name":"note.txt","dir":false}]', stderr: "" };
      },
      platform as string,
      { wsl },
    );
    const path = "/home/O'Brien [literal]/中文";
    expect(await list(path, on)).toEqual([{ name: "note.txt", dir: false }]);
    expect(calls[0][0]).toBe(command);
    if (command === "sh") {
      expect(calls[0][1].at(-1)).toBe(path);
      expect(calls[0][2]).toEqual({ on });
    }
  }
});
