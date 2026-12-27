import { mountInstalled } from "../fixtures/mount";
import type { SpaceList } from "../../../defaults/mods/sheet-side/spaces/list.ts";
import type { AgentHistory } from "../../../defaults/mods/sheet-side/agents/history.ts";
import type { AgentPins } from "../../../defaults/mods/sheet-side/agents/pins.ts";
import type { SessionPanels } from "../../../defaults/mods/sheet-tabs/panels/sessions.ts";
import { parseJson } from "../../../defaults/shared/json.ts";
import { test, expect } from "bun:test";

function storage(values: Record<string, string>) {
  const data = new Map(Object.entries(values));
  const host = {
    View: class {},
    spaces: () => [],
    checking: () => true,
    localStorage: {
      getItem: (key: string) => data.get(key) ?? null,
      setItem: (key: string, value: string) => data.set(key, value),
    },
  };
  return {
    saved: (key: string) => parseJson(data.get(key) ?? "null"),
    panels: () =>
      mountInstalled<SessionPanels>(
        "mods/sheet-tabs/panels/sessions.js",
        { ...host, checking: () => false },
        { name: "SessionPanels", methods: ["save"] },
      ),
    spaces: () =>
      mountInstalled<SpaceList>("mods/sheet-side/spaces/list.js", host, {
        name: "SpaceList",
        args: [{}, true],
        methods: ["save"],
      }),
    pins: () =>
      mountInstalled<AgentPins>("mods/sheet-side/agents/pins.js", host, { name: "AgentPins", methods: ["restore"] }),
    history: () =>
      mountInstalled<AgentHistory>("mods/sheet-side/agents/history.js", host, {
        name: "AgentHistory",
        methods: ["track"],
      }),
  };
}

for (const raw of ["{{{not json", "null", "42", '"old shape"', "[]"]) {
  test(`agents recover invalid changed state: ${raw}`, () => {
    const state = storage({ "agents.changed": raw });
    const view = state.history();
    view.track([{ address: "t1", status: "working" }], 123, true);
    expect(state.saved("agents.changed")).toEqual({ t1: { s: "working", at: 123 } });
  });
  test(`tabs recover invalid panel map: ${raw}`, () => {
    const state = storage({ panels: raw });
    const view = state.panels();
    view.save("s1", null);
    expect(state.saved("panels")).toEqual({ s1: null });
  });
}

for (const raw of ["{{{not json", "null", "42", '"old shape"', "{}"]) {
  test(`agents recover invalid pins: ${raw}`, () => {
    const state = storage({ "agents.pendingPins": raw });
    state.pins().restore([]);
    expect(state.saved("agents.pendingPins")).toEqual([]);
  });
  test(`spaces recover invalid folded machines: ${raw}`, () => {
    const view = storage({ "machines.folded": raw }).spaces();
    expect([...view.folded]).toEqual([]);
  });
}

for (const raw of ["{{{not json", "null", "42", '"old shape"', "[]", '{"cloud":null}', '{"cloud":42}']) {
  test(`spaces recover invalid reconnect state: ${raw}`, () => {
    const view = storage({ "machines.reconnecting": raw }).spaces();
    expect(view.reconnecting).toEqual({});
  });
}

test("valid saved state is retained and reconnects are ready to retry", () => {
  const agents = storage({ "agents.changed": '{"t1":{"s":"idle","at":123}}', "agents.pendingPins": '["cloud/t1"]' });
  expect(agents.history().changes.get("t1")).toEqual({ s: "idle", at: 123 });
  agents.pins().restore([]);
  expect(agents.saved("agents.pendingPins")).toEqual(["cloud/t1"]);
  const spaces = storage({
    "machines.reconnecting":
      '{"cloud":{"busy":true,"removed":true,"machine":{"name":"cloud","state":"disconnected","target":"host"}}}',
    "machines.folded": '["cloud"]',
  }).spaces();
  expect(spaces.reconnecting).toMatchObject({
    cloud: { busy: false, removed: true, machine: { name: "cloud", state: "disconnected", target: "host" } },
  });
  expect([...spaces.folded]).toEqual(["cloud"]);
  const state = storage({ panels: '{"s1":"tasks"}' });
  const tabs = state.panels();
  tabs.save("s2", "prs");
  expect(state.saved("panels")).toEqual({ s1: "tasks", s2: "prs" });
});

test("a corrupt machine record cannot redirect a pending repair", () => {
  const view = storage({
    "machines.folded": '[null,"cloud",false,{"name":"cloud"}]',
    "machines.reconnecting": JSON.stringify({
      cloud: { removed: true, machine: { name: "cloud", state: "disconnected", target: "host" } },
      lab: { removed: true, machine: { name: "other", state: "disconnected", target: "wrong" } },
      home: { removed: "false", machine: { name: "home", state: "disconnected", target: "host" } },
    }),
  }).spaces();
  expect([...view.folded]).toEqual([null, "cloud"]);
  expect(Object.keys(view.reconnecting)).toEqual(["cloud"]);
});
