import { expect, test } from "bun:test";

// Exercise the shared dialog with real key handling and spaces.json serialization.
// File reads and branch discovery resolve after the first synchronous input events.
const source = (
  await Promise.all(
    ["projects", "dialog-keys", "project-dialog"].map((name) =>
      Bun.file(new URL(`../defaults/shared/${name}.js`, import.meta.url)).text(),
    ),
  )
)
  .join("\n")
  .replace(/^import [^;]+;/gm, "")
  .replace(/^export (default )?/gm, "");

function dialog(action: string, worktree = false) {
  const project = { name: "Alpha", folder: "~/alpha", worktree };
  const tasks: Promise<void>[] = [];
  const retries: (() => void)[] = [];
  const prepared: string[] = [];
  const saved: (typeof project)[] = [];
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
  class Input {
    text = "";
    range = { start: 0, end: 0 };
    on() {}
    focus() {
      focused = this;
    }
    value() {
      return this.text;
    }
    set_value(text: string) {
      this.text = text;
      this.range = { start: text.length, end: text.length };
    }
    selected_range() {
      return this.range;
    }
    set_selected_range(range: typeof this.range) {
      this.range = range;
    }
  }
  const host = {
    View: class {},
    InputState: { new: () => new Input() },
    ScrollHandle: { new: () => ({}) },
    checking: () => false,
    props: () => ({ action }),
    spaces: () => [],
    home: () => "/home/test",
    appHome: () => "/app",
    shared: (key: string) => (key === "nix-whistle.projects" ? [project] : null),
    setShared() {},
    closeOverlay() {},
    readTextFile: async (path: string) => (path === "/app/spaces.json" ? JSON.stringify([project]) : null),
    writeTextFile: async (_path: string, text: string) => saved.push(...JSON.parse(text)),
    localBranches: async () => ["Alpha-1"],
    prepareWorktree: async (path: string) => prepared.push(path),
  };
  const View = new Function(...Object.keys(host), `${source}\nreturn ProjectDialog;`)(...Object.values(host));
  const view = new View();
  view.init({}, cx);
  return {
    name: view.inputs.name as Input,
    focused: () => focused,
    ready: () => Promise.all(tasks),
    normal: () => view.move("name", cx),
    retry() {
      for (const fn of retries) fn();
    },
    key(...keys: string[]) {
      for (const key of keys) view.key(key, cx);
    },
    prepared,
    saved,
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
      if (activate) form.key("enter");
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

test("branch lookup updates untouched suggestions without dropping Ctrl+A", async () => {
  const form = dialog("New session", true);
  expect(form.name.value()).toBe("Alpha-1");
  form.name.set_selected_range({ start: 0, end: form.name.value().length });
  await form.ready();
  expect(form.name.value()).toBe("Alpha-2");
  expect(form.name.selected_range()).toEqual({ start: 0, end: form.name.value().length });
});
