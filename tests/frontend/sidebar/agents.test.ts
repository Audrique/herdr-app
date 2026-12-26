import { agentLabels, clean, leadPanes } from "../../../defaults/shared/desktop/agent-labels.ts";
import { helperStatus } from "../../../defaults/mods/sheet-side/agents/roster.ts";
import { mountInstalled } from "../fixtures/mount";
import { sidebarAgents } from "../fixtures/agents";
import { Element, element } from "../fixtures/elements";
import type NewMenu from "../../../defaults/mods/new-menu/main.ts";
import type { Status } from "herdr";
import { test, expect } from "bun:test";

function harness(pins: Array<string>, globals: object = {}) {
  const data = new Map([
    ["agents.pendingPins", JSON.stringify(pins)],
    ["idle.open", "true"],
  ]);
  const writes: Array<Array<unknown>> = [];
  const cx = { timer: { every() {} }, notify() {} };
  const list = sidebarAgents(
    {
      localStorage: {
        getItem: (key: string) => data.get(key) ?? null,
        setItem: (key: string, value: string) => data.set(key, value),
      },
      run: (...args: Array<unknown>) => writes.push(args),
      ...globals,
    },
    cx,
  );
  const render = (rail = false) => {
    const root = new Element();
    root.nodes.push(...list.rows({ selected: "selected", hover: "hover" }, rail));
    return root;
  };
  return { pins: list.pins, render, stored: () => data.get("agents.pendingPins"), writes, cx };
}

function title(
  tab: { name: string; named: boolean },
  lead: { address?: string; terminal?: string; program: { key: string; name: string }; title: string },
) {
  const address = lead.address ?? lead.terminal ?? "terminal";
  return (
    agentLabels(
      [{ ...lead, address, tab: "tab", space_name: "Workspace" }],
      [{ ...lead, terminal: address, tab: "tab" }],
      [{ ...tab, id: "tab" }],
    ).get(address)?.detail ?? tab.name
  );
}

function textOf(node: Element): string {
  return [...node.labels, ...node.nodes.map(textOf)].join(" ");
}

test("legacy pins migrate once listed, retaining offline pins until their labels arrive", () => {
  const { pins, stored, writes } = harness(["t1", "offline/t2"]);
  pins.restore([]);
  expect(stored()).toBe(JSON.stringify(["t1", "offline/t2"]));
  const local = { address: "t1", state: "live", labels: {} };
  pins.restore([local]);
  pins.restore([local]);
  expect(writes).toEqual([["terminal.pin", { terminal: "t1", pinned: true }]]);
  expect(stored()).toBe(JSON.stringify(["t1", "offline/t2"]));
  pins.restore([{ ...local, labels: { "herdr.pinned": "1" } }]);
  expect(stored()).toBe(JSON.stringify(["offline/t2"]));
  const remote = { address: "offline/t2", state: "live", labels: {} };
  pins.restore([remote]);
  expect(writes).toHaveLength(2);
  pins.restore([{ ...remote, labels: { "herdr.pinned": "1" } }]);
  expect(stored()).toBe("[]");
});

test("already shared pins need no write and pending writes survive restart", () => {
  expect(harness([]).stored()).toBe("[]");
  const { pins, stored, writes } = harness(["t1"]);
  pins.restore([{ address: "t1", state: "live", labels: { "herdr.pinned": "1" } }]);
  expect(writes).toHaveLength(0);
  expect(stored()).toBe("[]");
  const retry = harness(["t2"]);
  retry.pins.restore([{ address: "t2", state: "live", labels: {} }]);
  expect(retry.stored()).toBe('["t2"]');
  const restarted = harness(["t2"]);
  restarted.pins.restore([{ address: "t2", state: "live", labels: {} }]);
  expect(restarted.writes).toHaveLength(1);
});

test("an unnamed tab's row reads its terminal's title, not the tab number", () => {
  const claude = { program: { name: "claude", key: "claude" }, title: "Herdr session names" };
  expect(title({ name: "3", named: false }, claude)).toBe("Herdr session names");
  expect(title({ name: "claude", named: true }, claude)).toBe("Herdr session names");
  expect(title({ name: "fix login", named: true }, claude)).toBe("fix login");
  expect(title({ name: "3", named: false }, { ...claude, title: "claude" })).toBe("3");
});

test("an empty OSC title published as the terminal address keeps the tab name", () => {
  for (const address of ["t2", "remote/t2"]) {
    for (const identity of [{ terminal: address }, { address }]) {
      const lead = { ...identity, program: { name: "Claude Code", key: "claude" }, title: address };
      expect(title({ name: "2", named: false }, lead)).toBe("2");
      expect(title({ name: "Claude Code", named: true }, lead)).toBe("Claude Code");
      expect(title({ name: "fix login", named: true }, lead)).toBe("fix login");
      expect(title({ name: "2", named: false }, { ...lead, title: "renamed-task" })).toBe("renamed-task");
    }
  }
});

test("a title that is a folder never replaces the tab's name", () => {
  const claude = { program: { name: "claude", key: "claude" }, title: "Herdr session names" };
  expect(title({ name: "3", named: false }, { ...claude, title: "~/src/api" })).toBe("3");
  expect(title({ name: "3", named: false }, { ...claude, title: "/tmp" })).toBe("3");
  expect(title({ name: "3", named: false }, { ...claude, title: "\u2733 ~/src/api" })).toBe("3");
  expect(title({ name: "3", named: false }, { ...claude, title: String.raw`C:\src\api` })).toBe("3");
  expect(title({ name: "3", named: false }, { ...claude, title: "\u2733 Herdr session names" })).toBe(
    "Herdr session names",
  );
});

const pane = (tab: string, terminal: string, agent = false, focused = false) => ({
  tab,
  terminal,
  program: { agent },
  focused,
});

test("tab labels prefer the first agent, then focused terminal, then first terminal", () => {
  const all = [
    { tab: "agent", focused: true }, // A mod pane has no terminal.
    pane("agent", "shell", false, true),
    pane("agent", "first-agent", true),
    pane("agent", "second-agent", true, true),
    pane("focused", "first-shell"),
    pane("focused", "focused-shell", false, true),
    pane("first", "first"),
    pane("first", "second"),
  ];
  const leads = leadPanes(all);
  expect([...leads].map(([tab, p]) => [tab, "terminal" in p ? p.terminal : null])).toEqual([
    ["agent", "first-agent"],
    ["focused", "focused-shell"],
    ["first", "first"],
  ]);
});

test("a failed agent check keeps cached launchable agents and shows an error instead of missing agents", async () => {
  const cached = [
    { key: "claude", name: "Claude Code", run: ["claude"], installed: true },
    { key: "codex", name: "Codex", run: ["codex"], installed: false },
  ];
  for (const agents of [[], cached]) {
    const writes: Array<unknown> = [];
    const globals = {
      View: class {},
      spaces: () => [],
      ScrollHandle: { new: () => ({}) },
      shared: () => ({ "": agents }),
      setShared: (...args: Array<unknown>) => writes.push(args),
      knownAgents: async () => {
        throw Error("shell failed");
      },
      theme: () => ({}),
      props: () => ({}),
      keys: () => [],
      window: () => ({ platform: "macos" }),
      panes: () => [],
      div: element,
      svg: element,
      image: element,
      h_flex: element,
      v_flex: element,
    };
    const pending: Array<Promise<void>> = [];
    const context = {
      focus_handle: () => ({ focus() {} }),
      spawn(run: (cx: object) => Promise<void>) {
        pending.push(run({ notify() {} }));
      },
    };
    type Menu = Omit<NewMenu, "render"> & { render(): Element };
    const menu = mountInstalled<Menu, typeof context>("mods/new-menu/main.js", globals, {
      methods: ["init", "render"],
    });
    menu.init({}, context);
    await Promise.all(pending);
    const text = textOf(menu.render());
    expect(text).toContain("Could not check installed agents");
    expect(text).not.toContain("not installed");
    expect(text).not.toContain("Codex");
    if (agents.length) {
      expect(text).toContain("Claude Code");
    }
    expect(writes).toEqual([]);
  }
});

for (const sort of ["priority", "grouped"]) {
  test(`${sort} render reads panes once and refreshes labels on the next render`, () => {
    const list = Array.from({ length: 64 }, (_, i) => ({
      address: `t${i}`,
      pane: `p${i}`,
      tab: `tab${i}`,
      space: "s1",
      space_name: "Project",
      program: { name: "Claude", key: "claude", agent: true },
      title: "Fallback",
      status: "idle",
      seq: i,
    }));
    const snapshot = list.map((a, i) => ({ tab: a.tab, terminal: a.address, program: a.program, title: `Task ${i}` }));
    let reads = 0;
    const orders: Array<Array<string>> = [];
    const { render } = harness([], {
      agents: () => list,
      terminals: () => list.map((a) => ({ ...a, state: "live" })),
      panes: () => {
        reads++;
        return structuredClone(snapshot);
      },

      spaces: () => [{ tabs: list.map((a) => ({ id: a.tab, name: "Claude", named: true })) }],

      shared: (key: string) => (key === "agents.sort" ? sort : null),

      setAgentOrder: (order: Array<string>) => orders.push(order),
    });
    const first = textOf(render());
    expect(reads).toBe(1);
    for (let i = 0; i < list.length; i++) {
      expect(first).toContain(`Task ${i}`);
    }
    expect(orders[0]).toHaveLength(list.length);
    snapshot[63].title = "Updated task";
    const second = textOf(render());
    expect(reads).toBe(2);
    expect(second).toContain("Updated task");
    expect(second).not.toContain("Task 63");
    expect(orders[1]).toEqual(orders[0]);
  });
}

for (const sort of ["priority", "grouped"]) {
  test(`${sort}: pinned and regular captions omit default Pi titles but retain distinguishing text`, () => {
    const program = { name: "Pi", key: "pi", agent: true, icon: "pi.svg" };
    const list = ["π - cleanupthings", "pi - cleanupthings", "cleanupthings", "π - Fix tabs", "Pi"].map((title, i) => ({
      address: `t${i}`,
      tab: `tab${i}`,
      pane: `p${i}`,
      space: "s",
      space_name: "cleanupthings",
      status: "working",
      pinned: i === 0,
      seq: i,
      program,
      title,
    }));
    const { render } = harness([], {
      agents: () => list,
      terminals: () =>
        list.map((a) => ({
          ...a,
          state: "live",
          labels: a.address === "t2" ? { "herdr.agent_name": "Reviewer" } : {},
        })),
      panes: () => list.map((a) => ({ ...a, terminal: a.address })),

      spaces: () => [
        { tabs: list.map((a) => ({ id: a.tab, named: true, name: a.address === "t4" ? "Tests" : "Pi" })) },
      ],

      shared: (key: string) => (key === "agents.sort" ? sort : null),
    });
    const text = textOf(render());
    expect(text).not.toContain("π - cleanupthings");
    expect(text).not.toContain("pi - cleanupthings");
    for (const caption of ["cleanupthings", "t0", "t1", "Reviewer", "Fix tabs", "Tests"]) {
      expect(text).toContain(caption);
    }
    list.splice(1, 1);
    const solo = textOf(render());
    expect(solo).not.toContain("t0");
    expect(solo).not.toContain("· Pi");
    expect(solo).not.toContain("· cleanupthings");
  });
}

for (const sort of ["priority", "grouped"]) {
  for (const named of [false, true]) {
    test(`${sort}: agents sharing a ${named ? "named" : "numbered"} tab keep their own titles`, () => {
      const program = { name: "Claude", key: "claude", agent: true };
      let list = ["Alpha task", "Beta task", "Solo task"].map((title, i) => ({
        address: `t${i}`,
        pane: `p${i}`,
        tab: i < 2 ? "shared" : "solo",
        space: "s1",
        space_name: "Project",
        program,
        title,
        status: "idle",
        seq: i,
      }));
      const { render } = harness([], {
        agents: () => list,
        terminals: () => list.map((a) => ({ ...a, state: "live" })),
        panes: () => list.map((a) => ({ ...a, terminal: a.address })),

        spaces: () => [
          {
            tabs: [
              { id: "shared", name: named ? "Named tab" : "1", named },
              { id: "solo", name: "Solo tab", named: true },
            ],
          },
        ],

        shared: (key: string) => (key === "agents.sort" ? sort : null),
      });
      const rows = () => {
        const tree = render();
        return new Map(list.map((a) => [a.address, textOf(tree.get("agent-" + a.address))]));
      };
      const shared = rows();
      expect(shared.get("t0")).toContain("Alpha task");
      expect(shared.get("t1")).toContain("Beta task");
      expect(shared.get("t1")).not.toContain("Alpha task");
      expect(shared.get("t0")).not.toContain("Named tab");
      expect(shared.get("t2")).toContain("Solo tab");
      expect(shared.get("t2")).not.toContain("Solo task");
      list = list.filter((a) => a.address !== "t1");
      expect(rows().get("t0")).toContain(named ? "Named tab" : "Alpha task");
    });
  }
}

// A kept sub-agent: started by t1 (`hc run`), then given a pane (`terminal.keep`).
interface KeptOptions {
  width?: number;
  kept?: Array<{ address: string; parent: string }>;
  paneless?: Array<{ address: string; parent: string }>;
  pinned?: Array<string>;
  statuses?: Record<string, Status>;
  others?: Array<string>;
}
function keptRender(
  sort: string,
  {
    width = 268,
    kept = [{ address: "t3", parent: "t1" }],
    paneless = [],
    pinned = [],
    statuses = {},
    others = [],
  }: KeptOptions = {},
) {
  const program = { name: "Claude", key: "claude", agent: true };
  const status = (address: string) => statuses[address] ?? "working";
  const row = (address: string, seq: number) => ({
    address,
    pane: `p-${address}`,
    tab: "tab1",
    space: "s1",
    space_name: "Project",
    program,
    title: `Task ${address}`,
    status: status(address),
    seq,
    pinned: pinned.includes(address),
  });
  const list = [row("t1", 1), ...kept.map((k, i) => row(k.address, i + 2)), ...others.map((a, i) => row(a, i + 10))];
  const live = (address: string, parent: string | null) => ({
    address,
    parent,
    state: "live",
    status: status(address),
    program,
    labels: {},
  });
  const orders: Array<Array<string>> = [];
  const panes = list.map((a) => ({ tab: a.tab, terminal: a.address, program, title: a.title }));
  const { render, writes, cx } = harness([], {
    agents: () => list,
    terminals: () => [
      live("t1", null),
      ...others.map((a) => live(a, null)),
      ...paneless.map((k) => live(k.address, k.parent)),
      ...kept.map((k) => live(k.address, k.parent)),
    ],
    panes: () => panes,

    spaces: () => [{ tabs: [{ id: "tab1", name: "Project", named: true }] }],

    shared: (key: string) => (key === "agents.sort" ? sort : null),

    setAgentOrder: (order: Array<string>) => orders.push(order),
  });
  const root = render(width < 160);
  const ids: Array<string> = [];
  const clicks = new Map<string, () => void>();
  const texts = new Map<string, string>();
  function visit(node: Element) {
    const id = node.calls.id?.[0];
    if (typeof id === "string") {
      ids.push(id);
      texts.set(id, textOf(node));
      if (node.calls.on_click) {
        clicks.set(id, () => node.handler("on_click")({}, cx));
      }
    }
    node.nodes.forEach(visit);
  }
  visit(root);
  return { ids, clicks, writes, texts, panes, order: orders.at(-1) };
}

test("the sidebar checks a helper's current pane and liveness at click time", () => {
  const paneless = [{ address: "remote/t3", parent: "t1" }];
  const { clicks, writes, panes } = keptRender("priority", { paneless, kept: [] });
  const click = clicks.get("helper-t1-remote/t3");
  if (!click) {
    throw new Error("Missing helper row");
  }
  panes.push({ ...panes[0], terminal: "remote/t3" });
  click();
  panes.pop();
  click();
  paneless.pop();
  click();
  expect(writes).toEqual([
    ["pane.focus", { terminal: "remote/t3" }],
    ["terminal.peek", { terminal: "remote/t3" }],
  ]);
});

for (const sort of ["priority", "grouped"]) {
  test(`${sort}: a kept sub-agent shows once, under its parent, and its row focuses its pane`, () => {
    const { ids, clicks, writes, texts, order } = keptRender(sort);
    expect(texts.get("agent-t1")).toContain("Project");
    expect(texts.get("agent-t1")).not.toContain("t1");
    expect(texts.get("helper-t1-t3")).toContain("Claude");
    expect(texts.get("helper-t1-t3")).not.toContain("Project");
    expect(ids).toContain("agent-t1");
    expect(ids).toContain("helper-t1-t3");
    expect(ids).not.toContain("agent-t3");
    expect(order).toEqual(["t1"]);
    clicks.get("helper-t1-t3")?.();
    expect(writes).toContainEqual(["pane.focus", { terminal: "t3" }]);
  });
}

for (const sort of ["priority", "grouped"]) {
  test(`${sort}: a kept sub-agent under a pane-less one shows once in the tree`, () => {
    const { ids } = keptRender(sort, {
      paneless: [{ address: "t3", parent: "t1" }],
      kept: [{ address: "t4", parent: "t3" }],
    });
    expect(ids).toContain("helper-t1-t3");
    expect(ids).toContain("helper-t1-t4");
    expect(ids).not.toContain("agent-t4");
  });
}

for (const sort of ["priority", "grouped"]) {
  test(`${sort}: a kept sub-agent keeps its own row where no tree shows it`, () => {
    expect(keptRender(sort, { width: 44 }).ids).toContain("agent-t3"); // the rail draws no trees
    const pinned = keptRender(sort, { pinned: ["t3"] });
    expect(pinned.ids).toContain("agent-t3");
    expect(pinned.texts.get("agent-t1")).toContain("Task t1");
    expect(pinned.texts.get("agent-t3")).toContain("Task t3");
    expect(keptRender(sort, { kept: [{ address: "t3", parent: "t9" }] }).ids).toContain("agent-t3"); // its parent ended
  });
}

test("a kept sub-agent's done doesn't pull its working parent above other working agents", () => {
  const { order, texts } = keptRender("priority", { statuses: { t3: "done" }, others: ["t5"] });
  expect(order).toEqual(["t5", "t1"]);
  expect(texts.get("helper-t1-t3")).toBeDefined();
});

test("a kept sub-agent keeps its own done status; a pane-less one stays idle", () => {
  const listed = new Map<string, Status>([["t3", "done"]]);
  expect(helperStatus({ address: "t3", status: "done" }, listed)).toBe("done");
  expect(helperStatus({ address: "t4", status: "done" }, listed)).toBe("idle");
  expect(helperStatus({ address: "t4", status: "error" }, listed)).toBe("blocked");
  expect(helperStatus({ address: "t4", status: "working" }, listed)).toBe("working");
});

for (const width of [268, 44]) {
  test(`the focused agent's row is marked as selected ${width < 160 ? "in the rail" : "in the wide list"}`, () => {
    const program = { name: "Claude", key: "claude", agent: true };
    const list = ["t1", "t2"].map((address, i) => ({
      address,
      pane: `p-${address}`,
      tab: address,
      space: "s1",
      space_name: "Project",
      program,
      title: address,
      status: "idle",
      seq: i,
      focused: address === "t2",
    }));
    const { render } = harness([], {
      agents: () => list,
      terminals: () => list.map((a) => ({ ...a, state: "live", labels: {} })),
      panes: () => list.map((a) => ({ ...a, terminal: a.address })),
      focused: () => ({ agent: "t2" }),
      spaces: () => [{ tabs: list.map((a) => ({ id: a.tab, name: a.address, named: true })) }],

      shared: () => "grouped",
    });
    const root = render(width < 160);
    expect(root.get("agent-t1").calls.bg).toBeUndefined();
    expect(root.get("agent-t2").calls.bg).toEqual(["selected"]);
  });
}

test("a title that opens with a bracket keeps it; each agent's own prefix still goes", () => {
  const claude = { program: { name: "claude", key: "claude" }, title: "" };
  // The reported bug: a Claude Code session renamed "[herdr] config" showed as "herdr] config".
  expect(title({ name: "3", named: false }, { ...claude, title: "[herdr] config" })).toBe("[herdr] config");
  // Titles as each agent writes them (from its source).
  const titles: Array<[string, string]> = [
    ["[herdr] config", "[herdr] config"], // Claude Code: the session name
    ["⠋ [herdr] config | herdr-app", "[herdr] config | herdr-app"], // Codex working
    ["[ ! ] Action Required | [herdr] config | herdr-app", "Action Required | [herdr] config | herdr-app"], // Codex needs you
    ["[ . ] Action Required | [herdr] config | herdr-app", "Action Required | [herdr] config | herdr-app"], // ... its other blink phase
    ["● [ ! ] Action Required | herdr-app", "Action Required | herdr-app"], // ... with the microphone on
    ["✦  [herdr] config (herdr-app)", "[herdr] config (herdr-app)"], // Gemini working
    ["◇  Ready (herdr-app)", "Ready (herdr-app)"], // Gemini idle
    ["OC | [herdr] config", "OC | [herdr] config"], // OpenCode
    ["π - [herdr] config - herdr-app", "π - [herdr] config - herdr-app"], // Pi
    ["⠋ - Thinking - [herdr] config - grok", "Thinking - [herdr] config - grok"], // Grok: the spinner's " - " goes too
  ];
  for (const [raw, shown] of titles) {
    expect(clean(raw)).toBe(shown);
  }
});

const row = (t: string) => title({ name: "3", named: false }, { program: { name: "claude", key: "claude" }, title: t });

test("a title's leading emoji stays, a status glyph before it goes", () => {
  for (const e of ["🔴", "🟦", "✅", "❌", "⭐", "🚀", "🧠", "⚪", "🇰🇷", "👍🏽", "👨\u200d💻", "❤️", "⚙️", "#️⃣", "✋🏽"]) {
    expect(row(`${e} login`)).toBe(`${e} login`);
  }
  expect(row("\u2733 🟢 login")).toBe("🟢 login");
  expect(row("[ ! ] 🔴 login")).toBe("🔴 login");
  expect(row("\u25cf [ ! ] 🔴 login")).toBe("🔴 login");
  expect(row("\u2733 login")).toBe("login");
  expect(row("\u280b - Thinking")).toBe("Thinking");
  expect(row("✋  Action Required (proj)")).toBe("Action Required (proj)");
  expect(row("⏳  ❤️ deploy")).toBe("❤️ deploy");
  // A folder is still a folder behind its emoji.
  expect(row("🔴 ~/proj")).toBe("3");
  // An emoji is a name a person chose: alone, or beside the program's name, it is the row's name.
  expect(row("🔴")).toBe("🔴");
  expect(row("🔴 claude")).toBe("🔴 claude");
});

test("interleaved sessions share one heading and publish the visible keyboard order", () => {
  const list = ["a", "b", "a"].map((space, i) => ({
    address: `t${i}`,
    tab: `tab${i}`,
    space,
    space_name: space,
    status: "working",
    title: `Task ${i}`,
    seq: i,
  }));
  const orders: Array<Array<string>> = [];
  const { render } = harness([], {
    agents: () => list,
    terminals: () => list.map((a) => ({ ...a, state: "live" })),
    spaces: () => [],
    panes: () => [],
    shared: (key: string) => (key === "agents.sort" ? "grouped" : null),
    setAgentOrder: (order: Array<string>) => orders.push(order),
  });
  const tree = render();
  expect(tree.nodes.map((row) => row.calls.id[0])).toEqual([
    "agent-section-space-a",
    "agent-t0",
    "agent-t2",
    "agent-section-space-b",
    "agent-t1",
  ]);
  expect(orders).toEqual([["t0", "t2", "t1"]]);
});
