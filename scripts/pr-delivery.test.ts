import { expect, test } from "bun:test";
import { frontend } from "./frontend";

const source = frontend("mods/prs/delivery.ts")
  .replaceAll(/^import [^;]+;/gm, "")
  .replaceAll(/^export /gm, "");
function agent(terminal: string, right: number, top = 0) {
  return {
    terminal,
    pane: "pane-" + terminal,
    tab: "tab",
    status: "idle",
    app: "pi",
    program: { agent: true, name: "Pi" },
    viewport: { left: 0, right, top, bottom: top + 50 },
    cwd: "/review",
    focused: false,
  };
}

function fixture() {
  const calls: Array<unknown> = [];
  const space = { active: true, machine: null as string | null, id: "local" };
  const focus = { space: space.id, tab: "tab", shown: null as string | null };
  const left = agent("t2", 150);
  const right = agent("t1b", 500);
  const panes = [
    right,
    left,
    { ...agent("t3", 800), tab: "another" },
    { ...agent("t4", 800), viewport: undefined },
    { ...agent("remote/t5", 800) },
    { ...agent("t6", 800), program: { agent: false } },
    { ...agent("t7", 800), status: null },
  ];
  const { recipient, sendNotes } = new Function(
    "focused",
    "panes",
    "spaces",
    source + "\nreturn {recipient,sendNotes}",
  )(
    () => focus,
    () => panes,
    () => [space],
  );
  const run = async (...args: Array<unknown>) => {
    calls.push(args);
    return { code: 0 };
  };
  return { recipient, sendNotes, run, calls, space, focus, panes, left, right };
}

test("the rightmost visible agent wins independently of tree order and hidden or remote terminals", () => {
  const { recipient, space, focus, panes, left, right } = fixture();
  expect(recipient().address).toBe("t1b");
  left.viewport.right = right.viewport.right;
  left.viewport.top = 10;
  panes.reverse();
  expect(recipient().address).toBe("t1b");
  left.focused = true;
  expect(recipient().address).toBe("t2");
  space.machine = "remote";
  expect(recipient()).toBeNull();
  space.machine = null;
  focus.shown = "t9";
  expect(recipient()).toBeNull();
});

test("reordered, replaced or busy targets cannot redirect a confirmed handoff", async () => {
  for (const change of [
    { terminal: "t20" },
    { pane: "other" },
    { app: "codex" },
    { cwd: "/other" },
    { viewport: undefined },
    { status: "working" },
    { status: "blocked" },
  ]) {
    const { recipient, sendNotes, right, run, calls } = fixture();
    const target = recipient();
    Object.assign(right, change);
    await expect(sendNotes(target, "notes", run)).rejects.toThrow();
    expect(calls).toHaveLength(0);
  }
});

test("one literal prompt goes to Core with a live idle guard and no shell interpolation", async () => {
  const { recipient, sendNotes, right, run, calls } = fixture();
  const task = "Address the notes\n$(echo hello)\n@file";
  right.status = "done";
  await sendNotes(recipient(), task, run);
  expect(calls).toEqual([["hc", ["send", "--if", "idle", "t1b", task], { timeout: 90_000 }]]);
  await expect(sendNotes(recipient(), task, async () => ({ code: 1, stderr: "agent busy" }))).rejects.toThrow(
    "agent busy",
  );
});
