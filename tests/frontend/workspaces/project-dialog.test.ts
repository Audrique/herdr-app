import { element } from "../fixtures/elements";
import { TextInput } from "../fixtures/text-input";
import type { Windowless } from "../fixtures/mount";
import { mountInstalled, installedFunctions } from "../fixtures/mount";
import type ProjectDialog from "../../../defaults/addons/project-dialog.ts";
import type { Project, validate } from "../../../defaults/shared/projects/configuration.ts";
import { parseJson } from "../../../defaults/shared/json.ts";
import { expect, test } from "bun:test";

// Exercise the shared dialog with real key handling and spaces.json serialization.
// File reads and branch discovery resolve after the first synchronous input events.
const path = "addons/nix-space-create/";
const validateSaved: typeof validate = installedFunctions<{ validate: typeof validate }>(
  path + "shared/projects/configuration.js",
  { home: () => "/home/test" },
  "validate",
).validate;

function dialog(
  action: string | { action: string; target: string },
  worktree = false,
  beforeSession?: string,
  failure?: "changed" | "exit" | "timeout" | "staleSetup" | "review",
  extra: Array<Project> = [],
) {
  const project = { name: "Alpha", folder: "~/alpha", worktree, beforeSession };
  const projects = [project, ...extra];
  const calls: Array<unknown> = [];
  const reads: Array<string> = [];
  const shared = new Map<string, unknown>(
    Object.entries({
      "nix-whistle.projects": projects,
      "nix-whistle.space-groups": [{ path: null, sessions: ["chat"] }],
      "nix-whistle.folded-projects": ["/home/test/alpha", "@standalone"],
    }),
  );
  let stale = false;
  const tasks: Array<Promise<void>> = [];
  const retries: Array<() => void> = [];
  const prepared: Array<string> = [];
  const saved: Array<Project> = [];
  const writes: Array<string> = [];
  let focused: unknown;
  const root = {
    focus: () => (focused = root),
    is_focused: () => focused === root,
  };
  const cx = {
    focus_handle: () => root,
    notify() {},
    stop_propagation() {},
    timer: { after: (_delay: number, fn: () => void) => retries.push(fn) },
    spawn: (fn: (context: unknown) => Promise<void>) => tasks.push(fn(cx)),
  };
  const input = () =>
    new TextInput(cx, (field) => {
      focused = field;
    });
  let prompt = {
    cwd: "/home/test/alpha",
    commands: [{ phase: "pre-start", template: "just setup", approved: false }],
  };
  const host = {
    View: class {},
    InputState: { new: input },
    TextareaState: { new: input },
    ScrollHandle: { new: () => ({ scroll_to_item() {} }) },
    Scrollbar: { vertical: element },
    div: element,
    svg: element,
    v_flex: element,
    h_flex: element,
    Input: { new: element },
    Textarea: { new: element },
    theme: () => ({}),
    layout: () => ({}),
    checking: () => false,
    props: () => (typeof action === "string" ? { action } : action),
    spaces: () => [{ id: "chat", name: "Session-1" }],
    home: () => "/home/test",
    appHome: () => "/app",
    shared: (key: string) => shared.get(key) ?? null,
    setShared(key: string, value: unknown) {
      shared.set(key, value);
    },
    closeOverlay() {},
    readTextFile: async (path: string) => {
      reads.push(path);
      return path === "/app/spaces.json" ? JSON.stringify(stale ? [] : projects) : null;
    },
    createWorktree: async (_cwd: string, _branch: string, _base: string | undefined, review: unknown) => {
      if (failure === "review" && review !== prompt) {
        return prompt;
      }
      calls.push("checkout");
      if (failure === "changed") {
        stale = true;
      }
      return "/tmp/work tree; echo untrusted";
    },
    exec: async (bin: string, args: Array<string>, options: { cwd: string }) => {
      calls.push([bin, args, options.cwd]);
      if (failure === "staleSetup") {
        stale = true;
      }
      if (failure === "timeout") {
        throw new Error("timed out");
      }
      if (failure === "exit") {
        return { code: 42, stdout: "", stderr: "missing assets" };
      }
      return { code: 0 };
    },
    run: (command: string, args: unknown) => calls.push([command, args]),
    writeTextFile: async (path: string, text: string) => {
      writes.push(path);
      const projects = parseJson(text);
      validateSaved(projects);
      for (const plan of projects) {
        saved.push(plan);
      }
    },
    localBranches: async () => ["Alpha-1"],
    prepareWorktree: async (cwd: string, review: unknown) => {
      prepared.push(cwd);
      if (failure === "review" && review !== prompt) {
        return prompt;
      }
    },
  };
  type Editor = Windowless<Omit<ProjectDialog["editor"], "inputs">, typeof cx>;
  interface Form {
    editor: Editor & { inputs: Record<string, TextInput<typeof cx>> };
    render(): ReturnType<typeof element>;
    init(props: object, context: typeof cx): void;
  }
  const dialog = mountInstalled<Form>(path + "main.js", host, {
    methods: ["init", "render"],
    override(id) {
      if (id === "./shared/projects/worktree.js") {
        return {
          createWorktree: host.createWorktree,
          localBranches: host.localBranches,
          prepareWorktree: host.prepareWorktree,
        };
      }
    },
  });
  dialog.init({}, cx);
  const view = dialog.editor;
  return {
    paintedButton(id: string) {
      const click = dialog.render().get(id).handler("on_click");
      return () => click({}, cx);
    },
    replaceReview() {
      prompt = { ...prompt, commands: [{ ...prompt.commands[0], template: "just different" }] };
    },
    name: view.inputs.name,
    folder: view.inputs.folder,
    model: view.inputs.model,
    script: view.inputs.beforeSession,
    calls,
    reads,
    shared,
    invalidate: () => {
      stale = true;
    },
    error: () => view.error,
    menuOpen: () => !!view.menu,
    field: () => view.field,
    focused: () => focused,
    ready: () => Promise.all(tasks),
    normal: () => view.move("name", cx),
    cancel: () => view.escape(cx),
    retry() {
      for (const fn of retries) {
        fn();
      }
    },
    key(...keys: Array<string>) {
      for (const key of keys) {
        view.key(key, cx);
      }
    },
    prepared,
    saved,
    writes,
  };
}

for (const [worktree, jump] of [
  [true, "row-start"],
  [false, "row-end"],
] as const) {
  test(`${jump} only outlines a checkout until Enter`, async () => {
    for (const activate of [false, true]) {
      const form = dialog("Edit", worktree);
      await form.ready();
      form.normal();
      form.key("down", "down", "down", jump);
      if (activate) {
        form.key("enter");
      }
      form.key("last", "enter");
      await form.ready();
      const expected = activate ? !worktree : worktree;
      expect(form.saved).toHaveLength(1);
      expect(form.saved[0].worktree ?? false).toBe(expected);
      expect(form.prepared).toEqual(expected ? ["/home/test/alpha"] : []);
    }
  });
}

for (const action of ["Create", "Edit", "New session"]) {
  test(`${action} accepts typing before load and won't take focus back from Normal`, async () => {
    const form = dialog(action, true);
    expect(form.focused()).toBe(form.name);
    const draft = `${form.name.value()}abcdefg`;
    form.name.set_value(draft);
    form.normal();
    await form.ready();
    form.retry();
    expect(form.name.value()).toBe(draft);
    expect(form.focused()).not.toBe(form.name);
  });
}

test("editing and clearing a setup script only changes the saved plan", async () => {
  for (const script of ["echo one\necho two", "  "]) {
    const form = dialog("Edit", false, "old script");
    await form.ready();
    expect(form.script.value()).toBe("old script");
    form.script.set_value(script);
    form.normal();
    form.key("last", "enter");
    await form.ready();
    expect(form.saved[0].beforeSession).toBe(script.trim() || undefined);
    expect(form.calls).toEqual([]);
  }
});

test("Standalone bypasses saved plans, worktrees and the focused folder", async () => {
  const form = dialog({ action: "New session", target: "@standalone" }, true, "must not run");
  expect(form.name.value()).toBe("Session-2");
  form.name.set_value("Any chat");
  form.normal();
  form.key("enter", "enter");
  await form.ready();
  expect(form.reads).toEqual([]);
  expect(form.saved).toEqual([]);
  expect(form.prepared).toEqual([]);
  expect(form.calls).toEqual([["space.new", { name: "Any chat", machine: "", folder: "" }]]);
  expect(form.shared.get("nix-whistle.folded-projects")).toEqual(["/home/test/alpha"]);
});

test("run one script after checkout, never interpolate paths or repeat on double Enter", async () => {
  const script = "printf '%s' \"$PWD\"\nmake assets";
  const form = dialog("New session", true, script);
  await form.ready();
  form.normal();
  form.key("last", "enter", "enter");
  await form.ready();
  const folder = "/tmp/work tree; echo untrusted";
  expect(form.calls).toEqual([
    "checkout",
    ["/bin/sh", ["-ec", "--", script], folder],
    ["space.new", { name: "Alpha-2", project: "/home/test/alpha", folder, machine: "" }],
  ]);
  expect(form.shared.get("nix-whistle.folded-projects")).toEqual(["@standalone"]);
  expect(form.shared.get("nix-whistle.project")).toBe("/home/test/alpha");
});

test("a changed or removed plan cannot run the stale setup or create a checkout", async () => {
  const form = dialog("New session", true, "make assets");
  await form.ready();
  form.invalidate();
  form.normal();
  form.key("last", "enter");
  await form.ready();
  expect(form.error()).toContain("spaces.json changed");
  expect(form.calls).toEqual([]);
});

for (const [failure, detail] of [
  ["changed", "spaces.json changed"],
  ["exit", "missing assets"],
  ["timeout", "timed out"],
] as const) {
  test(`setup ${failure} after checkout leaves the folder and never starts a pane`, async () => {
    const form = dialog("New session", true, "make assets", failure);
    await form.ready();
    form.normal();
    form.key("last", "enter");
    await form.ready();
    expect(form.error()).toContain(detail);
    expect(form.error()).toContain("/tmp/work tree; echo untrusted");
    expect(form.error()).toContain("Worktree kept");
    expect(form.shared.get("nix-whistle.folded-projects")).toEqual(["/home/test/alpha", "@standalone"]);
    expect(form.calls).toHaveLength(failure === "changed" ? 1 : 2);
    expect(form.calls[0]).toBe("checkout");
    if (failure !== "changed") {
      expect(form.calls[1]).toContain("/bin/sh");
    }
  });
}

test("branch lookup updates untouched suggestions without dropping Ctrl+A", async () => {
  const form = dialog("New session", true);
  expect(form.name.value()).toBe("Alpha-1");
  form.name.set_selected_range({ start: 0, end: form.name.value().length });
  await form.ready();
  expect(form.name.value()).toBe("Alpha-2");
  expect(form.name.selected_range()).toEqual({ start: 0, end: form.name.value().length });
});

test("Create accepts Enter and Folder before disk responds, without replacing existing Spaces", async () => {
  const form = dialog("Create");
  form.name.set_value("Beta");
  form.name.submit();
  expect(form.focused()).toBe(form.folder);
  form.folder.set_value("~/beta");
  form.normal();
  expect(form.reads).not.toContain("/app/spaces.json");
  form.key("last", "enter", "enter");
  expect(form.saved).toEqual([]);
  form.script.set_value("late input");
  await form.ready();
  expect(form.saved[1].beforeSession).toBeUndefined();
  expect(form.folder.value()).toBe("~/beta");
  expect(form.reads.filter((file) => file === "/app/spaces.json")).toHaveLength(1);
  expect(form.saved.map(({ name, folder }) => [name, folder])).toEqual([
    ["Alpha", "~/alpha"],
    ["Beta", "~/beta"],
  ]);
});

test("Edit resolves early Whistle motions and selection against the loaded form", async () => {
  const form = dialog({ action: "Edit", target: "/home/test/alpha" });
  form.normal();
  form.key("down", "down", "down", "down", "enter", "down", "enter", "down", "down", "i");
  await form.ready();
  form.retry();
  expect(form.focused()).toBe(form.model);
  expect(form.saved).toEqual([]);
});

test("Edit never replays an early submit or edits a missing project", async () => {
  for (const missing of [false, true]) {
    const form = dialog({ action: "Edit", target: missing ? "/missing" : "/home/test/alpha" });
    form.normal();
    form.key("last", "enter");
    await form.ready();
    expect(form.saved).toEqual([]);
    if (missing) {
      expect(form.error()).toContain("no longer exists");
    } else {
      form.key("enter");
      await form.ready();
      expect(form.saved).toHaveLength(1);
    }
  }
});

test("Remove opens and navigates its chooser during loading but never confirms a deletion", async () => {
  const form = dialog("Remove");
  form.key("enter", "row-end");
  await form.ready();
  expect(form.menuOpen()).toBe(true);
  form.key("enter", "last");
  expect(form.menuOpen()).toBe(false);
  expect(form.field()).toBe("save");
  expect(form.writes).toEqual([]);

  for (const target of ["/home/test/alpha", "", "/missing"]) {
    const targeted = dialog({ action: "Remove", target });
    targeted.key("enter");
    await targeted.ready();
    if (target === "/home/test/alpha") {
      expect(targeted.field()).toBe("save");
    } else {
      expect(targeted.error()).toContain("no longer exists");
      targeted.key("last", "enter");
      await targeted.ready();
    }
    expect(targeted.writes).toEqual([]);
  }
});

test("New session keeps a quick Enter for the same plain shell only", async () => {
  const form = dialog("New session");
  form.name.set_value("Alpha-1draft");
  form.name.submit();
  form.name.submit();
  expect(form.calls).toEqual([]);
  await form.ready();
  await form.ready();
  expect(form.calls).toEqual([
    ["space.new", { name: "Alpha-1draft", project: "/home/test/alpha", folder: "/home/test/alpha", machine: "" }],
  ]);
});

test("queued Enter never runs setup, creates a branch or submits a changed or cancelled draft", async () => {
  for (const kind of ["setup", "checkout", "changed", "cancelled", "blurred", "missing"]) {
    const form = dialog("New session", kind === "checkout", kind === "setup" ? "make" : undefined);
    form.name.submit();
    if (kind === "changed") {
      form.name.set_value("other");
    }
    if (kind === "cancelled") {
      form.cancel();
    }
    if (kind === "blurred") {
      form.normal();
    }
    if (kind === "missing") {
      form.invalidate();
    }
    await form.ready();
    await form.ready();
    expect(form.calls, kind).toEqual([]);
  }
});

test("worktree approval starts on Back, and only explicit approval resumes the checkout", async () => {
  const form = dialog("New session", true, undefined, "review");
  await form.ready();
  form.normal();
  form.key("last", "enter", "enter");
  await form.ready();
  expect(form.field()).toBe("back");
  expect(form.calls).toEqual([]);
  form.cancel();
  expect(form.field()).toBe("save");
  form.key("enter");
  await form.ready();
  expect(form.field()).toBe("back");
  form.name.set_value("late input");
  form.key("right", "enter", "enter");
  await form.ready();
  expect(form.calls).toEqual([
    "checkout",
    [
      "space.new",
      { name: "Alpha-2", project: "/home/test/alpha", folder: "/tmp/work tree; echo untrusted", machine: "" },
    ],
  ]);
});
for (const stage of ["changed", "staleSetup"] as const) {
  test(`a saved launch changed during ${stage === "changed" ? "checkout" : "setup"} cannot start a stale pane`, async () => {
    const form = dialog("New session", true, stage === "changed" ? undefined : "make assets", stage);
    await form.ready();
    form.normal();
    form.key("last", "enter");
    await form.ready();
    expect(form.error()).toContain("spaces.json changed");
    expect(form.error()).toContain("Worktree kept");
    expect(form.calls).toHaveLength(stage === "changed" ? 1 : 2);
  });
}

test("an approval click belongs to the reviewed commands even after Back and a second review", async () => {
  const form = dialog("New session", true, undefined, "review");
  await form.ready();
  form.normal();
  form.key("last", "enter");
  await form.ready();
  const old = form.paintedButton("approve");
  form.cancel();
  form.replaceReview();
  form.key("enter");
  await form.ready();
  expect(form.field()).toBe("back");
  old();
  await form.ready();
  expect(form.calls).toEqual([]);
  form.paintedButton("approve")();
  await form.ready();
  expect(form.calls[0]).toBe("checkout");
});

const beta = { name: "Beta", folder: "~/beta" };
test("a stale Remove click cannot delete a different project after a keyboard selection", async () => {
  const form = dialog("Remove", false, undefined, undefined, [beta]);
  await form.ready();
  const old = form.paintedButton("save");
  form.key("enter", "down", "enter");
  old();
  await form.ready();
  expect(form.writes).toEqual([]);
  form.paintedButton("save")();
  await form.ready();
  expect(form.saved.map((p) => p.name)).toEqual(["Alpha"]);
});

test("Edit pins the opening project across a sidebar change during the file read", async () => {
  const form = dialog("Edit", false, undefined, undefined, [beta]);
  form.shared.set("nix-whistle.project", "/home/test/beta");
  await form.ready();
  expect(form.name.value()).toBe("Alpha");
  expect(form.folder.value()).toBe("~/alpha");
});

test("an edit whose file changed cannot persist a worktree approval", async () => {
  const form = dialog("Edit", true, undefined, "review");
  await form.ready();
  form.normal();
  form.key("last", "enter");
  await form.ready();
  expect(form.field()).toBe("back");
  form.invalidate();
  form.paintedButton("approve")();
  await form.ready();
  expect(form.prepared).toEqual(["/home/test/alpha"]);
  expect(form.writes).toEqual([]);
  expect(form.error()).toContain("spaces.json changed");
});
