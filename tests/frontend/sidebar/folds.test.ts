import { agentLabels } from "../../../defaults/shared/desktop/agent-labels.ts";
import { V, entryKey, fieldKey } from "../../../defaults/shared/whistle/protocol.ts";
import { sidebarAgents } from "../fixtures/agents";
import { installedFunctions } from "../fixtures/mount";
import { Element, element } from "../fixtures/elements";
import { baseWorld, defaults } from "../fixtures/whistle";
import type { Shared } from "../../../defaults/frontend.ts";
import type { World } from "../../../defaults/addons/nix-whistle/model.ts";
import { expect, test } from "bun:test";
import { start } from "../../../defaults/addons/nix-whistle/model";
import { step } from "../../../defaults/addons/nix-whistle/router.ts";
function press(field: string, key: string, world: Partial<World>) {
  return step({ ...start(), mode: "whistle", field }, { key }, { ...baseWorld, ...world }).effects;
}

function store() {
  const data: Partial<Shared> = {};
  function shared(key: string) {
    const value: unknown = Object.getOwnPropertyDescriptor(data, key)?.value;
    return value;
  }
  const setShared = (key: string, value: unknown) => {
    Object.assign(data, { [key]: value });
  };
  return { data, shared, setShared };
}

type Session = { w: { id: string; active: boolean; folder: string } };
interface Group {
  path: string | null;
  folded: boolean;
  sessions: Array<Session>;
}
interface ProjectFunctions {
  groupSessions(projects: Array<{ name: string; folder: string }>, rows: Array<Session>): Array<Group>;
  projectHeader(group: Group, theme: object, narrow: boolean, selected: boolean): Element;
}
function projects(host: ReturnType<typeof store>) {
  return installedFunctions<ProjectFunctions>(
    "mods/sheet-side/spaces/groups.js",
    {
      ...host,
      home: () => "/",
      div: element,
      h_flex: element,
      svg: (icon: string) => {
        const glyph = new Element();
        glyph.calls.svg = [icon];
        return glyph;
      },
    },
    "groupSessions",
    "projectHeader",
  );
}

test("the sidebar and tab strip restore the same width after an upgrade", () => {
  const state = store();
  state.setShared("layout", "win98");
  state.setShared("sidebar.width", 390);
  const sidebar = { id: "sidebar", size: { px: 44 } };
  const controls = () =>
    installedFunctions<{ toggleSidebar(): void }>(
      "mods/sheet-tabs/shared/desktop/sidebar.js",
      {
        ...state,
        layout: () => sidebar,
        window: () => ({ platform: "linux" }),
        run(command: string, args: { id: string; px: number }) {
          expect(command).toBe("layout.resize");
          expect(args.id).toBe("sidebar");
          sidebar.size.px = args.px;
        },
      },
      "toggleSidebar",
    );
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
  const { projectHeader, groupSessions } = projects(store());
  const [space, standalone] = groupSessions([{ name: "App", folder: "/app" }], []);
  for (const narrow of [false, true]) {
    const folder = "mods/workspace-chrome/folder.svg";
    expect(projectHeader(space, {}, narrow, false).nodes[1].calls.svg[0]).toBe(folder);
    expect(projectHeader(standalone, {}, narrow, false).nodes.map((node) => node.calls.svg?.[0])).not.toContain(folder);
  }
});

test("saved Space click selects its header and toggles only its sessions; Shift-Tab only expands", () => {
  const host = store();
  const { projectHeader, groupSessions } = projects(host);
  const folds = "nix-whistle.folded-projects";
  host.data[folds] = ["/other"];
  const session = { w: { id: "live", active: true, folder: "/app" } };
  const group = () => groupSessions([{ name: "App", folder: "/app" }], [session])[0];
  const header = () => projectHeader(group(), {}, false, false);
  expect(header().nodes[0].calls.svg[0]).toEndWith("chevron-down.svg");
  header().handler("on_click")();
  expect(host.data["nix-whistle.project"]).toBe("/app");
  expect(host.data[folds]).toEqual(["/other", "/app"]);
  expect(header().nodes[0].calls.svg[0]).toEndWith("chevron-right.svg");
  expect(group().sessions).toEqual([session]);
  const key = (name: string) => {
    const effects = press("spaces", name, {
      project: host.data["nix-whistle.project"],
      foldedProjects: host.data[folds],
      spaceGroups: [{ ...group(), sessions: ["live"] }],
      spaces: [{ id: "live", tabs: [{ id: "tab" }] }],
    });
    expect(effects.some((e) => "run" in e)).toBe(false);
    const update = effects.find((e) => "setShared" in e && e.setShared === folds);
    if (!update || !("setShared" in update) || update.setShared !== folds) {
      throw new Error("Missing fold update");
    }
    host.data[folds] = update.value;
  };
  key("shift-tab");
  key("shift-tab");
  expect(host.data[folds]).toEqual(["/other"]);
  key("tab");
  expect(group().folded).toBe(true);
  header().handler("on_click")();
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

function agentRegistration(data: Partial<Shared>) {
  const key = entryKey(fieldKey("sheet-side", { part: "agents", selectionField: "agents" }));
  return { [key]: data[key] ?? null };
}

function agentList() {
  const host = store();
  const storage = new Map<string, string>();
  const run: Array<unknown> = [];
  const helper = { address: "kid", parent: "parent", state: "live", status: "working" };
  const panes = [{ terminal: "parent" }, { terminal: "other" }];
  const globals = {
    ...host,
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
    run: (...args: Array<unknown>) => run.push(args),
  };
  const cx = { timer: { every() {} }, notify() {}, stop_propagation() {} };
  const list = sidebarAgents(globals, cx, { part: "agents", selectionField: "agents" });
  const render = () => list.rows({}, false);
  render();
  host.data.keynav = { v: V, active: list.field ?? null };
  host.setShared("whistle", { sticky: true });
  render();
  function queue(name: string) {
    const effects = press("agents", name, {
      shared: agentRegistration(host.data),
      selectedAgent: host.data["nix-whistle.selected-agent"],
      selectedAgentRow: host.data["nix-whistle.selected-agent-row"],
    });
    const command = effects.find((e) => "run" in e)?.run;
    if (!command) {
      throw new Error("Expected an agent command for " + name);
    }
    expect(command).toStartWith("sheet-side.");
    return () => list.navigate(command.slice("sheet-side.".length), cx);
  }
  const key = (name: string) => queue(name)();
  return { list, helper, panes, render, cx, key, queue, storage, run, shared: host.data };
}

test("section members keep the session inset with no helpers, a disclosure or a folded count", () => {
  const { render, helper, shared, key, list } = agentList();
  list.idleOpen = true;
  expect(render().map((row) => row.calls.pl?.[0] ?? 0)).toEqual([0, 37, 44, 0, 37]);
  key("tab");
  expect(render().map((row) => row.calls.pl?.[0] ?? 0)).toEqual([0, 37, 0, 37]);
  helper.status = "blocked";
  shared["agents.sort"] = "grouped";
  expect(render().map((row) => row.calls.pl?.[0] ?? 0)).toEqual([0, 37, 44, 37]);
});

test("Agent sections toggle on click, Tab and Enter, keep active focus and persist Idle", () => {
  const { list, render, cx, key, storage, run } = agentList();
  const header = render()[0];
  expect(header.nodes[0].calls.svg[0]).toEndWith("chevron-down.svg");
  header.handler("on_click")({}, cx);
  expect(render()[0].nodes[0].calls.svg[0]).toEndWith("chevron-right.svg");
  expect(list.shownRow(list.visibleRows())?.id).toBe(list.selected ?? undefined);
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
  render()[1].nodes[0].handler("on_click")({}, cx);
  expect(render()).toHaveLength(3);
  key("shift-tab");
  expect(list.visibleRows()).toHaveLength(4);
  key("tab");
  expect(list.visibleRows()).toHaveLength(3);
  helper.status = "blocked";
  expect(render()).toHaveLength(4);
  key("tab");
  expect(JSON.parse(storage.get("helpers.folded") ?? "null")).toEqual({ parent: true });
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
  row.handler("on_click")({}, cx);
  expect(run.at(-1)).toEqual(["terminal.peek", { terminal: helper.address }]);
  helper.state = "finished";
  row.handler("on_click")({}, cx);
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
      shared: agentRegistration(shared),
      selectedAgentRow: shared["nix-whistle.selected-agent-row"],
      configFiles: { defaults, user },
    }).filter((e) => "run" in e);
  expect(runs("tab")).toEqual([{ run: "app.help", args: {} }]);
  expect(runs("shift-tab")).toEqual([]);
});
