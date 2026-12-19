import { expect, test } from "bun:test";
import { start, step } from "../defaults/addons/nix-whistle/step.js";
import layout from "../defaults/layouts/main.json";

const source = (path: string) => Bun.file(new URL(`../defaults/${path}`, import.meta.url)).text();
const defaults = await source("addons/nix-whistle/mappings.json");
const agents = await source("mods/sheet-side/agents.js");
const projects = await source("shared/projects.js");
const keynav = await source("addons/nix-whistle/keynav.js");

// Exercise the shipped key resolver and field dispatch, not just the commands in isolation.
function press(field: string, key: string, world: Record<string, unknown>) {
  return step(
    { ...start(), mode: "whistle", field },
    { key },
    {
      layout,
      now: 1,
      folder: "nix-whistle",
      herdr: "0.1.20",
      sticky: true,
      configFiles: { defaults },
      ...world,
    },
  ).effects;
}

// Execute builders, retaining only the disclosure icons and real click handlers.
function element(icon?: string) {
  const node = { icon, children: [] as any[], click: undefined as any };
  const el: any = new Proxy(node, {
    get(_, key) {
      if (key === "node") return node;
      return (...args: any[]) => {
        if (key === "child") node.children.push(args[0]?.node ?? args[0]);
        if (key === "when" && args[0]) args[1](el);
        if (key === "on_click") node.click = args[0];
        return el;
      };
    },
  });
  return el;
}

function load(source: string, names: string, host: Record<string, unknown>) {
  const body = source.replace(/^import [^;]+;/gm, "").replace(/^export /gm, "");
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

function agentList() {
  const host = store();
  const storage = new Map<string, string>();
  const run: unknown[] = [];
  const helper = { address: "kid", parent: "parent", state: "live", status: "working" };
  const { AgentList } = load(agents, "AgentList", {
    ...host,
    ...load(keynav, "announce, isActive, move, toTerminal", host),
    localStorage: { getItem: (k: string) => storage.get(k), setItem: (k: string, v: string) => storage.set(k, v) },
    agents: () => [
      { address: "parent", status: "working", focused: true },
      { address: "other", status: "idle" },
    ],
    terminals: () => [helper],
    panes: () => [],
    spaces: () => [],
    layoutOptions: () => ({}),
    focused: () => ({ agent: "parent" }),
    setAgentOrder() {},
    fieldOutline: () => (row: unknown) => row,
    run: (...args: unknown[]) => run.push(args),
  });
  const cx = { timer: { every() {} }, notify() {}, stop_propagation() {} };
  const list = new AgentList(cx, true, { part: "agents", selectionField: "agents" });
  const render = () => list.rows({}, false).map((el: any) => el.node);
  render();
  host.data.keynav = { active: list.field };
  host.data.whistle = { sticky: true };
  render();
  function key(name: string) {
    const effects = press("agents", name, { shared: host.data });
    const command = effects.find((e: any) => e.run)?.run;
    expect(command).toStartWith("sheet-side.keynav-");
    list.navigate(command.slice("sheet-side.".length), cx);
  }
  return { list, helper, render, cx, key, storage, run, shared: host.data };
}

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
  const user = JSON.stringify({ map: { tab: ["Palette", "app.palette"], "shift-tab": null } });
  const runs = (key: string) =>
    press("agents", key, { shared, configFiles: { defaults, user } }).filter((e: any) => e.run);
  expect(runs("tab")).toEqual([{ run: "app.palette", args: {} }]);
  expect(runs("shift-tab")).toEqual([]);
});
