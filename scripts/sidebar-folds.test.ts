import { agentLabels } from "../defaults/shared/agent-labels.ts";
import { V, entryKey, fieldKey, requestKey } from "../defaults/addons/nix-whistle/whistle-protocol.ts";
import { frontend } from "./frontend";
import { expect, test } from "bun:test";
import { start, step } from "../defaults/addons/nix-whistle/step.ts";
import layout from "../defaults/layouts/main.json";

const defaults = await Bun.file(new URL("../defaults/addons/nix-whistle/mappings.json", import.meta.url)).text();
const agents = frontend("shared/terminal-tree.ts") + "\n" + frontend("mods/sheet-side/agents.ts");
const projects = frontend("shared/projects.ts");
const keynav = frontend("addons/nix-whistle/keynav.ts");

// Exercise the shipped key resolver and field dispatch, not just the commands in isolation.
function press(field: string, key: string, world: Record<string, unknown>) {
  return step(
    { ...start(), mode: "whistle", field },
    { key },
    {
      layout,
      now: 1,
      sticky: true,
      configFiles: { defaults },
      ...world,
    },
  ).effects;
}

// Execute builders, retaining the icons and real click handlers.
function element(icon?: string) {
  const node = { icon, children: [] as Array<any>, click: undefined as any, pl: 0 };
  const el: any = new Proxy(node, {
    get(_, key) {
      if (key === "node") {
        return node;
      }
      return (...args: Array<any>) => {
        if (key === "child") {
          node.children.push(args[0]?.node ?? args[0]);
        }
        if (key === "pl") {
          node.pl = args[0];
        }
        if (key === "when" && args[0]) {
          args[1](el);
        }
        if (key === "on_click") {
          node.click = args[0];
        }
        return el;
      };
    },
  });
  return el;
}

function load(source: string, names: string, host: Record<string, unknown>) {
  const body = source.replaceAll(/^import [^;]+;/gm, "").replaceAll(/^export /gm, "");
  return new Function("div", "h_flex", "svg", ...Object.keys(host), `${body}\nreturn {${names}};`)(
    element,
    element,
    element,
    ...Object.values(host),
  );
}

function store() {
  const data: Record<string, any> = {};
  const shared = (key: string) => data[key];
  const setShared = (key: string, value: unknown) => {
    data[key] = value;
  };
  return { data, shared, setShared };
}

test("the sidebar and tab strip restore the same width after an upgrade", () => {
  const state = store();
  state.setShared("layout", "win98");
  state.setShared("sidebar.width", 390);
  const sidebar = { id: "sidebar", size: { px: 44 } };
  const controls = () =>
    load(frontend("shared/sidebar.ts"), "toggleSidebar", {
      ...state,
      layout: () => sidebar,
      window: () => ({ platform: "linux" }),
      run(command: string, args: { id: string; px: number }) {
        expect(command).toBe("layout.resize");
        expect(args.id).toBe("sidebar");
        sidebar.size.px = args.px;
      },
    });
  const fromTabs = controls();
  const fromSidebar = controls();
  fromTabs.toggleSidebar();
  expect(sidebar.size.px).toBe(390);
  sidebar.size.px = 312;
  fromSidebar.toggleSidebar();
  expect(sidebar.size.px).toBe(44);
  expect(state.shared('["sidebar.width","main"]')).toBe(312);
  expect(state.shared('["sidebar.width","win98"]')).toBeUndefined();
  fromTabs.toggleSidebar();
  expect(sidebar.size.px).toBe(312);
});

test("only saved Spaces show a folder beside the disclosure chevron in both sidebar widths", () => {
  const { projectHeader, groupSessions } = load(projects, "projectHeader, groupSessions", {
    ...store(),
    home: () => "/",
  });
  const [space, standalone] = groupSessions([{ name: "App", folder: "/app" }], []);
  for (const narrow of [false, true]) {
    const folder = "mods/workspace-chrome/folder.svg";
    expect(projectHeader(space, {}, narrow, false).node.children[1].icon).toBe(folder);
    expect(projectHeader(standalone, {}, narrow, false).node.children).not.toContainEqual(
      expect.objectContaining({ icon: folder }),
    );
  }
});

test("saved Space click selects its header and toggles only its sessions; Shift-Tab only expands", () => {
  const host = store();
  const { projectHeader, groupSessions } = load(projects, "projectHeader, groupSessions", { ...host, home: () => "/" });
  const folds = "nix-whistle.folded-projects";
  host.data[folds] = ["/other"];
  const session = { w: { id: "live", active: true, folder: "/app" } };
  const group = () => groupSessions([{ name: "App", folder: "/app" }], [session])[0];
  const header = () => projectHeader(group(), {}, false, false).node;
  expect(header().children[0].icon).toEndWith("chevron-down.svg");
  header().click();
  expect(host.data["nix-whistle.project"]).toBe("/app");
  expect(host.data[folds]).toEqual(["/other", "/app"]);
  expect(header().children[0].icon).toEndWith("chevron-right.svg");
  expect(group().sessions).toEqual([session]);
  const key = (name: string) => {
    const effects = press("spaces", name, {
      project: host.data["nix-whistle.project"],
      foldedProjects: host.data[folds],
      spaceGroups: [{ ...group(), sessions: ["live"] }],
      spaces: [{ id: "live", tabs: [{}] }],
    });
    expect(effects.some((e: any) => e.run)).toBe(false);
    host.data[folds] = effects.find((e: any) => e.setShared === folds).value;
  };
  key("shift-tab");
  key("shift-tab");
  expect(host.data[folds]).toEqual(["/other"]);
  key("tab");
  expect(group().folded).toBe(true);
  header().click();
  expect(host.data[folds]).toEqual(["/other"]);
});

test("agent captions keep names and tasks, adding addresses only for matching session, icon and detail", () => {
  const program = { key: "pi", name: "Pi", icon: "pi.svg", agent: true };
  const list = ["π - cleanupthings", "pi - cleanupthings", "Fix tabs", "cleanupthings", "Pi", "Pi"].map((title, i) => ({
    address: `t${i}`,
    tab: `tab${i}`,
    title,
    program,
    space_name: "cleanupthings",
  }));
  const labelsFor = (agents: Parameters<typeof agentLabels>[0]) =>
    agentLabels(
      agents,
      list.map((a) => ({ ...a, terminal: a.address })),
      list.map((a, i) => ({ id: a.tab, named: true, name: i === 3 ? "Review" : "Pi" })),
    );
  const captions = (rows: Array<(typeof list)[number] & { displayName?: string }>) =>
    [...labelsFor(rows).values()].map((row) => row.detail);
  expect(captions(list.slice(0, 1))).toEqual([null]);
  expect(
    captions([
      ...list.slice(0, 4),
      { ...list[4], displayName: "Reviewer" },
      { ...list[5], program: { ...program, icon: "other.svg" } },
    ]),
  ).toEqual(["t0", "t1", "Fix tabs", "Review", "Reviewer", null]);
  list[0].title = "π - Fix tabs - cleanupthings";
  expect(captions(list.slice(0, 1))).toEqual(["Fix tabs"]);
  list[0].title = list[1].title = "Same task";
  expect(captions(list.slice(0, 2))).toEqual(["Same task · t0", "Same task · t1"]);
});

function agentList() {
  const host = store();
  const storage = new Map<string, string>();
  const run: Array<unknown> = [];
  const helper = { address: "kid", parent: "parent", state: "live", status: "working" };
  const panes = [{ terminal: "parent" }, { terminal: "other" }];
  const { AgentList } = load(agents, "AgentList", {
    agentLabels,
    ...host,
    ...load(keynav, "announce, isActive, move, toTerminal", { ...host, V, entryKey, fieldKey, requestKey }),
    localStorage: { getItem: (k: string) => storage.get(k), setItem: (k: string, v: string) => storage.set(k, v) },
    agents: () => [
      { address: "parent", status: "working", focused: true },
      { address: "other", status: "idle" },
    ],
    terminals: () => [helper, { address: "parent", state: "live" }, { address: "other", state: "live" }],
    panes: () => panes,
    spaces: () => [],
    layoutOptions: () => ({}),
    focused: () => ({ agent: "parent" }),
    setAgentOrder() {},
    fieldOutline: () => (row: unknown) => row,
    run: (...args: Array<unknown>) => run.push(args),
  });
  const cx = { timer: { every() {} }, notify() {}, stop_propagation() {} };
  const list = new AgentList(cx, true, { part: "agents", selectionField: "agents" });
  const render = () => list.rows({}, false).map((el: any) => el.node);
  render();
  host.data.keynav = { active: list.field };
  host.data.whistle = { sticky: true };
  render();
  function queue(name: string) {
    const effects = press("agents", name, {
      shared: host.data,
      selectedAgent: host.data["nix-whistle.selected-agent"],
      selectedAgentRow: host.data["nix-whistle.selected-agent-row"],
    });
    const command = effects.find((e: any) => e.run)?.run;
    expect(command).toStartWith("sheet-side.");
    return () => list.navigate(command.slice("sheet-side.".length), cx);
  }
  const key = (name: string) => queue(name)();
  return { list, helper, panes, render, cx, key, queue, storage, run, shared: host.data };
}

test("section members keep the session inset with no helpers, a disclosure or a folded count", () => {
  const { render, helper, shared, key, list } = agentList();
  list.idleOpen = true;
  expect(render().map((row: any) => row.pl)).toEqual([0, 37, 44, 0, 37]);
  key("tab");
  expect(render().map((row: any) => row.pl)).toEqual([0, 37, 0, 37]);
  helper.status = "blocked";
  shared["agents.sort"] = "grouped";
  expect(render().map((row: any) => row.pl)).toEqual([0, 37, 44, 37]);
});

test("Agent sections toggle on click, Tab and Enter, keep active focus and persist Idle", () => {
  const { list, render, cx, key, storage, run } = agentList();
  const header = render()[0];
  expect(header.children[0].icon).toEndWith("chevron-down.svg");
  header.click(null, cx);
  expect(render()[0].children[0].icon).toEndWith("chevron-right.svg");
  expect(list.shownRow(list.visibleRows()).id).toBe(list.selected);
  key("shift-tab");
  key("shift-tab");
  expect(render()).toHaveLength(4);
  key("tab");
  key("j"); // Before redraw, skip the hidden parent and helper.
  expect(list.selected).toBe("agent-section-status-idle");
  key("enter");
  expect(storage.get("idle.open")).toBe("true");
  key("tab");
  expect(storage.get("idle.open")).toBe("false");
  expect(run).toEqual([]);
});

test("helper disclosure and Tab share choices; blocked helpers stay visible and Enter still activates", () => {
  const { list, helper, render, cx, key, storage, run } = agentList();
  render()[1].children[0].click(null, cx);
  expect(render()).toHaveLength(3);
  key("shift-tab");
  expect(list.visibleRows()).toHaveLength(4);
  key("tab");
  expect(list.visibleRows()).toHaveLength(3);
  helper.status = "blocked";
  expect(render()).toHaveLength(4);
  key("tab");
  expect(JSON.parse(storage.get("helpers.folded")!)).toEqual({ parent: true });
  expect(list.visibleRows()).toHaveLength(4);
  expect(run).toEqual([]);
  helper.status = "working";
  expect(render()).toHaveLength(3);
  key("enter");
  expect(run).toEqual([["pane.focus", { terminal: "parent" }]]);
});

test("a leaf helper ignores fold keys and Enter still peeks without focusing its parent", () => {
  const { list, key, storage, run } = agentList();
  key("j");
  key("tab");
  key("shift-tab");
  expect(list.selected).toBe("helper-parent-kid");
  expect(storage.has("helpers.folded")).toBe(false);
  key("enter");
  expect(run).toEqual([["terminal.peek", { terminal: "kid" }]]);
});

test("queued Enter and Tab cannot open or fold the replacement for a vanished helper", () => {
  for (const name of ["enter", "tab", "shift-tab"]) {
    const { helper, render, list, key, queue, run } = agentList();
    key("j");
    render();
    const deliver = queue(name);
    helper.state = "finished";
    render();
    expect(list.selected).toBe("agent-parent");
    deliver();
    expect(run).toEqual([]);
  }
});

test("a queued header toggle cannot fold a different section when the original disappears", () => {
  const { helper, key, queue, render, list } = agentList();
  helper.status = "blocked";
  render();
  key("k");
  render();
  const toggle = queue("tab");
  helper.status = "working";
  render();
  toggle();
  expect(list.visibleRows().map((row: { id: string }) => row.id)).toContain("helper-parent-kid");
});

test("helper activation checks actual docking at delivery, even without an agent status", () => {
  const { helper, key, panes, queue, render, run, cx } = agentList();
  helper.address = "remote/kid";
  render();
  key("j");
  const pick = queue("enter");
  panes.push({ terminal: helper.address });
  pick();
  expect(run).toEqual([["pane.focus", { terminal: helper.address }]]);
  const row = render()[2];
  panes.pop();
  row.click(null, cx);
  expect(run.at(-1)).toEqual(["terminal.peek", { terminal: helper.address }]);
  helper.state = "finished";
  row.click(null, cx);
  expect(run).toHaveLength(2);
});

test("a close after a fast motion addresses the new helper before repaint", () => {
  const { helper, key, render, run } = agentList();
  helper.address = "remote/kid";
  render();
  key("j");
  key("x");
  expect(run).toEqual([["terminal.kill", { terminal: helper.address, include_placed: true, confirmed: false }]]);
});

test("agent actions belong to the visible row, never its header or a focused substitute", () => {
  const { list, key, cx, run, render, shared } = agentList();
  key("j"); // working helper, not the focused parent
  render();
  expect(shared["nix-whistle.selected-agent"]).toBe("kid");
  list.navigate("close-agent:kid", cx);
  expect(run).toEqual([["terminal.kill", { terminal: "kid", include_placed: true, confirmed: false }]]);
  key("k");
  render();
  expect(run.pop()).toEqual(["agent.focus", { terminal: "parent" }]);
  list.navigate("close-agent:kid", cx);
  list.navigate("rename-agent:kid", cx);
  key("G"); // folded Idle header
  list.navigate("close-agent", cx);
  list.navigate("rename-agent", cx);
  list.selected = "vanished";
  list.navigate("close-agent", cx);
  expect(run).toHaveLength(1);
});

test("custom and disabled Tab keys override the Agent fold fallback", () => {
  const { shared } = agentList();
  const user = JSON.stringify({ map: { tab: ["Help", "app.help"], "Shift-Tab": null } });
  const runs = (key: string) =>
    press("agents", key, {
      shared,
      selectedAgentRow: shared["nix-whistle.selected-agent-row"],
      configFiles: { defaults, user },
    }).filter((e: { run?: string }) => e.run);
  expect(runs("tab")).toEqual([{ run: "app.help", args: {} }]);
  expect(runs("shift-tab")).toEqual([]);
});
