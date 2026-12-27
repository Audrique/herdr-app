import { TextInput } from "../fixtures/text-input";
import { test, expect } from "bun:test";
import { ok } from "node:assert/strict";
import { mountInstalled } from "../fixtures/mount";
import type { Windowless } from "../fixtures/mount";
import type { Element } from "../fixtures/elements";
import { element } from "../fixtures/elements";
import { surfaces } from "../../../defaults/shared/appearance/surfaces.ts";
import { parseJson } from "../../../defaults/shared/json.ts";
import type { JsonObject } from "../../../defaults/shared/json.ts";
import type Settings from "../../../defaults/frame/settings/main.ts";
import type { SettingsStore } from "../../../defaults/frame/settings/store.ts";
import type { Devices as DeviceSettings } from "../../../defaults/frame/settings/pages/herd/devices.ts";
import type { WslPicker } from "../../../defaults/frame/settings/pages/wsl.ts";
import type { HerdStatus } from "../../../defaults/types/settings.ts";
import type { Element as NativeElement } from "gpui-kit";

// What a click in the Settings window writes to settings.json, without a window or a core.
// settings.json as the mod sees it through readTextFile / writeTextFile.
const disk: {
  raw: string | null;
  writes: number;
  fail?: string;
  readFail?: string;
  race?: string;
  beforeWrite?: () => Promise<void>;
  toasts: Array<unknown>;
} = { raw: null, writes: 0, toasts: [] };

function resetDisk(raw: string | null, { fail, readFail, race }: Pick<typeof disk, "fail" | "readFail" | "race"> = {}) {
  Object.assign(disk, { raw, writes: 0, fail, readFail, race, beforeWrite: undefined, toasts: [] });
}

function saved() {
  ok(disk.raw);
  return parseJson(disk.raw);
}
function delayNextWrite() {
  const started = Promise.withResolvers<void>();
  const released = Promise.withResolvers<void>();
  disk.beforeWrite = () => {
    disk.beforeWrite = undefined;
    started.resolve();
    return released.promise;
  };
  return { started: started.promise, release: released.resolve };
}
function* renderedItems(node: Element): Iterable<string> {
  yield* node.labels;
  for (const child of node.nodes) {
    yield* renderedItems(child);
  }
}
function control(tree: Element, id: string) {
  return tree.findById(id);
}
function click(tree: Element, id: string) {
  return tree.get(id).handler("on_click");
}

let whistle = false;
const sounds: Array<string> = [];
let platform = "linux";
const overlayChanges: Array<Array<unknown>> = [];
let wslList: { code: number; stdout: string; stderr: string } | Error;
const commands: Array<string> = [];
let herdHc: ((args: Array<string>) => Promise<{ code: number; stdout: string; stderr: string }>) | undefined;

const settingsHost = (herdEnabled: boolean) => ({
  globalThis: { window: { viewport_size: () => ({ width: 1180, height: 820 }) } },
  View: class {},
  div: element,
  svg: element,
  image: element,
  PathBuilder: {},
  h_flex: element,
  v_flex: element,
  TextView: {},
  Popup: { new: element },
  Scrollbar: { new: element, vertical: element },
  ScrollHandle: { new: () => ({ release() {} }) },
  InputState: { new: () => new TextInput({ notify() {} }) },
  Input: { new: element },
  theme: () => ({ background: "#17191d", foreground: "#eeeeef", border: "#ffffff18", blocked: "#f0705f" }),
  settings: () => ({ zoom: 1 }),
  layout: () => null,
  machines: () => [{ name: null, layout: "ready" }],
  playSound: (name: string) => sounds.push(name),
  props: () => ({ overlay: "settings" }),
  closeOverlay: (id: string) => overlayChanges.push(["close", id]),
  openOverlay: (spec: unknown) => overlayChanges.push(["open", spec]),
  nextCommand: () => new Promise(() => {}),
  window: () => ({ platform }),
  hc: async (args: Array<string>) => (herdHc ? herdHc(args) : { code: 0, stdout: '{"machines":[]}', stderr: "" }),
  exec: async () => {
    if (wslList instanceof Error) {
      throw wslList;
    }
    return wslList;
  },
  run: (cmd: string) => commands.push(cmd),
  shared: (key: string) => {
    if (key === "herd.enabled") {
      return herdEnabled;
    }
    if (key === "whistle") {
      return { sticky: whistle, enabled: true };
    }
    if (key === "layout" && whistle) {
      return "main";
    }
    return null;
  },
  home: () => "/home",
  appHome: () => "/home",
  setShared: () => {},
  notify: (n: unknown) => {
    disk.toasts.push(n);
  },
  readTextFile: async () => {
    if (disk.readFail) {
      throw new Error(disk.readFail);
    }
    return disk.raw;
  },
  writeTextFile: async (_path: string, text: string, expected: string | null) => {
    disk.writes++;
    if (disk.beforeWrite) {
      await disk.beforeWrite();
    }
    if (disk.fail) {
      throw new Error(disk.fail);
    }
    if (disk.race !== undefined) {
      disk.raw = disk.race;
      disk.race = undefined;
    }
    if (expected !== disk.raw) {
      throw new Error("changed since read");
    }
    disk.raw = text;
  },
});

type Rendered<Panel> = {
  [K in keyof Panel]: Panel[K] extends (...args: infer A) => NativeElement ? (...args: A) => Element : Panel[K];
};
type Devices = Windowless<Omit<DeviceSettings, "wsl">, object> & { wsl: Windowless<WslPicker, object> };
type Window = Rendered<Windowless<Omit<Settings, "devices" | "store" | "init">, object>> & {
  init(props: object, cx: object): void;
  devices: Devices;
  store: Windowless<SettingsStore, object>;
};
function settingsView(herdEnabled = true) {
  const view = mountInstalled<Window>("frame/settings/main.js", settingsHost(herdEnabled), {
    methods: ["init", "render", "dismiss"],
  });
  view.init({}, { focus_handle: () => ({ focus() {}, is_focused: () => true }), notify() {}, spawn() {} });
  return view;
}
function machines(enabled = true) {
  const view = settingsView(enabled);
  view.section = "machines";
  return view;
}
function status(values: Partial<HerdStatus>): HerdStatus {
  return { members: [], relay_state: "", sync_state: "", ...values };
}

const luminance = (hex: string) =>
  [0.2126, 0.7152, 0.0722].reduce((sum, weight, i) => {
    const offset = 1 + i * 2;
    const channel = Number.parseInt(hex.slice(offset, offset + 2), 16) / 255;
    return sum + weight * (channel <= 0.04045 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4);
  }, 0);

function contrastRatio(a: string, b: string) {
  const [dark, light] = [luminance(a), luminance(b)].sort((x, y) => x - y);
  return (light + 0.05) / (dark + 0.05);
}

test("Settings and machine dialogs use readable text on Graphite", () => {
  for (const surface of [surfaces.canvas, surfaces.card, surfaces.rail]) {
    for (const ink of [surfaces.foreground, surfaces.muted, surfaces.dim, surfaces.danger]) {
      expect(contrastRatio(surface, ink)).toBeGreaterThanOrEqual(4.5);
    }
  }
});

function settled(invoke: (cx: object) => void) {
  return new Promise<void>((done) => {
    invoke({ spawn: (task: (cx: object) => Promise<void>) => task({ notify: done }) });
  });
}

async function change(raw: string | null, edit: (q: JsonObject) => void, fail?: string, readFail?: string) {
  resetDisk(raw, { fail, readFail });
  const view = settingsView();
  await settled((cx) => view.store.change(edit, cx));
  return { view, toasts: disk.toasts };
}

test("links to retired settings pages open Alerts and expose only Alerts and machines", async () => {
  const view = settingsView();
  const cx = { notify() {}, spawn() {} };
  resetDisk('{"theme":"light","updates":true,"telemetry":true}');
  await view.store.load();
  for (const old of ["look", "updates", "privacy", "keyboard"]) {
    view.selectSection(old, cx);
    expect(view.section).toBe("alerts");
    const labels = [...renderedItems(view.render(cx))].filter((item) => typeof item === "string");
    for (const label of ["Alerts", "Your herd"]) {
      expect(labels).toContain(label);
    }
    for (const label of ["Look", "Updates", "Privacy", "Keyboard", "Layout"]) {
      expect(labels).not.toContain(label);
    }
  }
  expect(disk.writes).toBe(0);
});

test("a change writes settings.json, keeping what else it holds", async () => {
  const { view, toasts } = await change('{"font_size": 15}', (q) => {
    q.wsl = "Ubuntu";
  });
  expect(saved()).toEqual({ font_size: 15, wsl: "Ubuntu" });
  expect(view.store.person).toEqual({ font_size: 15, wsl: "Ubuntu" });
  expect(toasts).toEqual([]);
});

async function alertControls(raw: string | null, race?: string) {
  resetDisk(raw, { race });
  const view = settingsView();
  await view.store.load();
  const action = (id: string) => {
    const handler = click(view.render({}), id);
    return () => settled((cx) => handler({}, cx));
  };
  return { toggle: action("st-sounds"), system: action("st-notifications-System"), view };
}

test("an alert click saves when settings.json is empty", async () => {
  const { toggle } = await alertControls(null);
  await toggle();
  expect(saved()).toEqual({ sounds: { enabled: false } });
});

test("overlapping alert edits keep both values and any declarative terminal settings", async () => {
  const { toggle, system } = await alertControls('{"font_size": 16}');
  const wait = delayNextWrite();
  const one = toggle();
  await wait.started;
  const two = system();
  wait.release();
  await Promise.all([one, two]);
  expect(saved()).toEqual({ font_size: 16, sounds: { enabled: false }, notifications: "system" });
  expect(disk.toasts).toEqual([]);
});

test("an alert edit retries a conflicting write and preserves unrelated choices", async () => {
  const { toggle } = await alertControls("{}", '{"font_size": 14, "sounds":{"done":"custom.mp3"}}');
  await toggle();
  expect(saved()).toEqual({ font_size: 14, sounds: { enabled: false, done: "custom.mp3" } });
  expect(disk.writes).toBe(2);
  expect(disk.toasts).toEqual([]);
});

test("two sound clicks before reload toggle the latest saved value twice", async () => {
  const { toggle } = await alertControls("{}");
  await Promise.all([toggle(), toggle()]);
  expect(saved()).toEqual({ sounds: { enabled: true } });
  expect(disk.writes).toBe(2);
});

test("malformed alert settings are reported without overwriting them", async () => {
  for (const raw of ['{"sounds":[]}', '{"sounds":42}']) {
    const { toggle, view } = await alertControls(raw);
    await toggle();
    expect(disk.raw).toBe(raw);
    expect(disk.writes).toBe(0);
    expect(view.store.errors.sounds).toContain("must be an object");
  }
});

test("a broken settings.json is never written over, and says so", async () => {
  for (const raw of ['{"font_size": 15, "theme": "x",}', "null", "[]", "42", "{broken"]) {
    const { toasts } = await change(raw, (q) => {
      q.wsl = "Ubuntu";
    });
    expect(disk.writes).toBe(0);
    expect(toasts).toEqual([{ title: "settings.json has errors: fix it first", level: "error" }]);
  }
});

test("a write that keeps failing is reported, not dropped", async () => {
  const { view, toasts } = await change(
    "{}",
    (q) => {
      q.wsl = "Ubuntu";
    },
    "disk full",
  );
  expect(disk.writes).toBe(3);
  expect(toasts).toEqual([{ title: "Not saved to settings.json", body: "disk full", level: "error" }]);
  expect(view.store.person?.wsl).toBeUndefined();
});

test("a settings.json that can't be read, or an edit that throws, says why", async () => {
  const unread = await change(
    "{}",
    (q) => {
      q.wsl = "Ubuntu";
    },
    undefined,
    "permission denied",
  );
  expect(disk.writes).toBe(0);
  expect(unread.toasts).toEqual([{ title: "Cannot read settings.json", body: "permission denied", level: "error" }]);

  const thrown = await change("{}", () => {
    throw new Error("no such section");
  });
  expect(disk.writes).toBe(0);
  expect(thrown.toasts).toEqual([{ title: "Cannot read settings.json", body: "no such section", level: "error" }]);
});

test("Settings surfaces distro list failures and recovers without losing the selected distro", async () => {
  const view = settingsView();
  view.store.person = { wsl: "Ubuntu" };
  view.devices.wsl.distros = [];
  platform = "windows";
  try {
    wslList = new Error("wsl.exe unavailable");
    await view.devices.wsl.load();
    expect(view.devices.wsl.error).toContain("Couldn't list WSL distros: Error: wsl.exe unavailable");
    expect(view.store.person.wsl).toBe("Ubuntu");
    wslList = { code: 1, stdout: "", stderr: "WSL is starting" };
    await view.devices.wsl.load();
    expect(view.devices.wsl.error).toContain("WSL is starting");
    wslList = { code: 0, stdout: "Ubuntu\r\n日本語\r\nubuntu\r\ndocker-desktop\r\n", stderr: "" };
    await view.devices.wsl.load();
    expect(view.devices.wsl.error).toBeNull();
    expect(view.devices.wsl.distros).toEqual(["Ubuntu", "日本語"]);
  } finally {
    platform = "linux";
  }
});

test("Settings WSL Restart runs app.restart without requesting an update", () => {
  const view = settingsView();
  view.store.person = { wsl: "Ubuntu" };
  view.devices.wsl.distros = ["Ubuntu"];
  view.devices.machineList = [];
  commands.length = 0;
  platform = "windows";
  try {
    view.section = "machines";
    click(view.render({}), "st-wsl-restart")({}, {});
    expect(commands).toEqual(["app.restart"]);
  } finally {
    platform = "linux";
  }
});

test("Settings saves the chosen distro at once and keeps what else settings.json holds", async () => {
  resetDisk('{"font":"Geist","core":"/home/Name With Space/hc"}');
  const view = settingsView();
  await view.store.load();
  await settled((cx) => view.devices.wsl.select("Ubuntu", cx));
  const expected = { font: "Geist", core: "/home/Name With Space/hc", wsl: "Ubuntu" };
  expect(view.store.person).toEqual(expected);
  expect(saved()).toEqual(expected);
});

test("Settings saves Windows as no distro", async () => {
  resetDisk('{"font":"Geist","wsl":"Ubuntu"}');
  const view = settingsView();
  await view.store.load();
  await settled((cx) => view.devices.wsl.select(null, cx));
  expect(view.store.person).toEqual({ font: "Geist" });
  expect(saved()).toEqual({ font: "Geist" });
});

test("Your herd explains a paused relay and limited invitation access", () => {
  const view = machines();
  view.devices.herd = status({ joined: true, admin: true, relay_state: "cut", sync_state: "connected" });
  const paused = view.render({});
  expect([...renderedItems(paused)]).toContain("Relay access paused");
  expect(control(paused, "st-herd-cloud")?.calls.on_click?.[0]).toBeDefined();
  view.devices.herd = status({ joined: true, admin: false, mode: "hosted", sync_state: "connected" });
  expect([...renderedItems(view.render({}))]).toContain(
    "Limited access · only herd admins can invite devices and manage access.",
  );
});

test("limited and last-admin devices cannot change the admin toggle", () => {
  const view = machines();
  const desktop = { key: "desktop", name: "Desktop", inbound: "everyone", outbound: "everyone", admin: true };
  const phone = {
    key: "phone",
    name: "Phone",
    inbound: "nobody",
    outbound: "desktop",
    expires_at: 4_000_000_000,
    admin: false,
  };
  view.devices.herd = status({ admin: true, members: [desktop, phone] });
  const detail = (member: typeof desktop) => {
    view.device = member;
    return view.render({});
  };
  const limited = detail(phone);
  expect(control(limited, "st-device-admin")?.calls.on_click?.[0]).toBeUndefined();
  expect(control(limited, "st-device-scope-desktop")?.calls.on_click?.[0]).toBeDefined();
  expect(control(limited, "st-device-extend")?.calls.on_click?.[0]).toBeDefined();
  expect(control(detail(desktop), "st-device-admin")?.calls.on_click?.[0]).toBeUndefined();

  phone.outbound = "everyone";
  phone.expires_at = 0;
  const calls: Array<Array<string>> = [];
  view.devices.herdAction = (args: Array<string>) => calls.push(args);
  click(detail(phone), "st-device-admin")();
  expect(calls).toEqual([["machine", "access", "phone", "--admin", "on"]]);

  const confirm = () => {
    click(detail(phone), "st-herd-danger")({}, { notify() {} });
    return click(detail(phone), "st-herd-confirm-confirm");
  };
  const stale = confirm();
  view.devices.herd.admin = false;
  stale({}, { notify() {} });
  expect(calls).toHaveLength(1);
  const readOnly = detail(phone);
  expect(control(readOnly, "st-device-admin")?.calls.on_click?.[0]).toBeUndefined();
  expect(control(readOnly, "st-herd-danger")).toBeUndefined();
  view.devices.herd.admin = true;
  confirm()({}, { notify() {} });
  expect(calls.at(-1)).toEqual(["machine", "rm", "phone"]);
});

test("machine status reflects visible rows and preserves errors in either settings mode", () => {
  for (const enabled of [false, true]) {
    const view = machines(enabled);
    const { devices } = view;
    const labels = () => [...renderedItems(view.render({}))];
    expect(labels()).toContain("Reading machines…");
    devices.machineError = "Cannot read machines";
    expect(labels()).toContain("Cannot read machines");
    expect(labels()).not.toContain("Reading machines…");
    devices.machineList = [];
    expect(labels()).not.toContain("No other machines yet.");
    devices.machineError = null;
    expect(labels()).toContain("No other machines yet.");
    devices.machineNotice = "Saved";
    devices.herd = status({
      joined: true,
      members: [{ key: "desktop", name: "Desktop", inbound: "everyone", outbound: "everyone", admin: true }],
    });
    const rows = labels();
    expect(rows).toContain("Saved");
    expect(rows.includes("Desktop")).toBe(enabled);
    expect(rows.includes("No other machines yet.")).toBe(!enabled);
  }
});

test("the header offers setup, invites or SSH according to live herd status", () => {
  const view = machines();
  const tabs: Array<string | undefined> = [];
  view.devices.openMachineAdd = (tab) => tabs.push(tab);
  for (const [state, id, tab] of [
    [undefined, "invite", "ssh"],
    [{ error: { kind: "usage", message: "Unsupported" } }, "invite", "ssh"],
    [{ joined: true, admin: false, sync_state: "connected" }, "invite", "ssh"],
    [{ joined: true, admin: true, sync_state: "offline" }, "invite", "ssh"],
    [{ joined: true, admin: true, sync_state: "connected", relay_state: "cut" }, "invite", "ssh"],
    [{ joined: true, admin: true, sync_state: "removed" }, "invite", "ssh"],
    [{ joined: true, admin: true, sync_state: "connected", equivocated: true }, "invite", "ssh"],
    [{ joined: false }, "setup", undefined],
    [{ joined: true, admin: true, sync_state: "connected" }, "invite", undefined],
  ] as const) {
    view.devices.herd = state ? status(state) : undefined;
    const tree = view.render({});
    expect(control(tree, "st-m-add-ssh")).toBeUndefined();
    expect(control(tree, id === "invite" ? "st-herd-setup" : "st-herd-invite")).toBeUndefined();
    click(tree, "st-herd-" + id)({}, {});
    expect(tabs.splice(0)).toEqual([tab]);
  }
});

test("renaming a machine selects UTF-16 text and submits the latest field value", async () => {
  const view = machines(false);
  const name = "lab-研究";
  view.devices.machineList = [{ name, state: "connected", target: "user@lab" }];
  click(view.render({}), "st-m-rename-" + name)({}, { notify() {} });
  expect(view.devices.renameInput.selected_range()).toEqual({ start: 0, end: name.length });
  view.devices.renameInput.set_value("  studio  ");
  const calls: Array<Array<string>> = [];
  herdHc = async (args) => {
    calls.push(args);
    return { code: 0, stdout: '{"machines":[]}', stderr: "" };
  };
  try {
    let task: Promise<void> | undefined;
    const cx = {
      notify() {},
      spawn(run: (cx: object) => Promise<void>) {
        task = run(cx);
      },
    };
    click(view.render({}), "st-m-save-" + name)({}, cx);
    await task;
    expect(calls).toEqual([
      ["machine", "rename", name, "studio"],
      ["machine", "ls", "--json"],
    ]);
  } finally {
    herdHc = undefined;
  }
});

test("SSH removal requires the active confirmation and a matching target", async () => {
  const view = machines();
  const machine = { name: "lab", target: "user@lab", state: "connected", shadows_network: "lab-peer" };
  const member = { name: "lab-peer", key: "peer", admin: false, inbound: "everyone", outbound: "everyone" };
  view.devices.machineList = [machine];
  const rows = () => view.render({});

  let task: Promise<void> | undefined;
  const cx = {
    notify() {},
    spawn(run: (cx: object) => Promise<void>) {
      task = run(cx);
    },
  };
  const calls: Array<Array<string>> = [];
  herdHc = async (args) => {
    if (args.includes("ls")) {
      return { code: 0, stdout: JSON.stringify({ machines: [machine] }), stderr: "" };
    }
    if (args.includes("status")) {
      return { code: 0, stdout: JSON.stringify(view.devices.herd), stderr: "" };
    }
    calls.push(args);
    return { code: 0, stdout: "{}", stderr: "" };
  };
  const remove = () => {
    click(rows(), "st-m-rm-lab")({}, cx);
    const strip = rows();
    return { cancel: click(strip, "st-m-rm-lab-strip-cancel"), confirm: click(strip, "st-m-rm-lab-strip-confirm") };
  };
  try {
    view.devices.herd = status({ joined: false });
    expect(control(rows(), "st-switch-lab")).toBeUndefined();
    const first = remove();
    first.cancel({}, cx);
    const next = remove();
    first.confirm({}, cx);
    expect(calls).toEqual([]);
    view.devices.machineList = [{ ...machine, target: "user@other" }];
    next.confirm({}, cx);
    expect(calls).toEqual([]);

    view.devices.machineList = [machine];
    view.dismiss(cx);
    remove().confirm({}, cx);
    await task;
    expect(calls).toEqual([["machine", "rm", "lab"]]);

    view.devices.herd = status({ admin: true, joined: true, members: [member] });
    const shadowed = rows();
    expect(control(shadowed, "st-m-rm-lab")).toBeUndefined();
    click(shadowed, "st-switch-lab")({}, cx);
    await task;
    expect(calls.at(-1)).toEqual(["--json", "machine", "rm", "--ssh", "lab"]);
    view.devices.machineList = [{ ...machine, name: "constructor", shadows_network: undefined }];
    expect(control(rows(), "st-m-rm-constructor")).toBeDefined();
  } finally {
    herdHc = undefined;
  }
});

test("Escape dismisses the picker, confirm strip, and device page before closing Settings", () => {
  const view = machines();
  const cx = { notify() {} };
  view.device = { key: "desktop", name: "Desktop" };
  view.devices.wsl.open = true;
  view.devices.edit = { action: "confirm", key: "danger:machine:rm:desktop" };
  overlayChanges.length = 0;

  view.dismiss(cx);
  expect(view.devices.wsl.open).toBe(false);
  expect(view.devices.edit).toBeTruthy();
  expect(view.device?.key).toBe("desktop");
  view.dismiss(cx);
  expect(view.devices.edit).toBeNull();
  expect(view.device?.key).toBe("desktop");
  view.dismiss(cx);
  expect(view.device).toBeNull();
  expect(overlayChanges).toEqual([]);
  view.dismiss(cx);
  expect(overlayChanges).toEqual([["close", "settings"]]);
});

test("leaving the herd requires a separate confirmation control", () => {
  const view = machines();
  const cx = { notify() {} };
  const actions: Array<Array<string>> = [];
  const args = ["network", "leave"];
  view.devices.herdAction = (args: Array<string>) => actions.push(args);
  view.devices.herd = status({ joined: true, admin: true });
  const render = () => view.render({});
  const first = render();
  expect(control(first, "st-herd-confirm-confirm")).toBeUndefined();
  const trigger = click(first, "st-herd-danger");
  trigger({}, cx);
  trigger({}, cx);
  const armed = render();
  expect(control(armed, "st-herd-danger")).toBeUndefined();
  expect(actions).toEqual([]);
  const confirm = click(armed, "st-herd-confirm-confirm");
  click(armed, "st-herd-confirm-cancel")({}, cx);
  confirm({}, cx);
  expect(actions).toEqual([]);
  trigger({}, cx);
  confirm({}, cx);
  expect(actions).toEqual([]);
  click(render(), "st-herd-confirm-confirm")({}, cx);
  expect(actions).toEqual([args]);
});

test("broken settings.json shows a warning with the current section", async () => {
  const view = settingsView();
  view.section = "alerts";
  const cx = { notify() {} };
  resetDisk("{broken");
  await view.store.load();
  expect([...renderedItems(view.render(cx))]).toContain(
    "settings.json has errors. Check settings.error before making changes.",
  );
  resetDisk('{"sounds":{"enabled":false}}');
  await view.store.load();
  expect([...renderedItems(view.render(cx))]).not.toContain(
    "settings.json has errors. Check settings.error before making changes.",
  );
});

test("Add a machine closes Settings before opening the settings hand-off", () => {
  const view = settingsView();
  overlayChanges.length = 0;
  view.devices.openMachineAdd("invite", { name: "lab", target: "user@lab", existing: true });
  expect(overlayChanges).toEqual([
    ["close", "settings"],
    [
      "open",
      expect.objectContaining({
        mod: "machine-add",
        kind: "dialog",
        props: { from: "settings", tab: "invite", herdSsh: { name: "lab", target: "user@lab", existing: true } },
      }),
    ],
  ]);
});

test("Settings keeps the mode below both panes, l enters the controls and h returns to the sections", async () => {
  const view = settingsView();
  view.section = "alerts";
  const cx = { notify() {}, stop_propagation() {} };
  whistle = true;
  sounds.length = 0;
  try {
    resetDisk("{}");
    await view.store.load();
    const render = () => {
      const tree = view.render(cx);
      expect(tree.nodes[0].calls.id?.[0]).toBe("settings");
      expect(tree.nodes[0].findById("whistle-ui-mode")).toBeUndefined();
      expect(tree.nodes.at(-1)?.get("whistle-ui-mode").labels).toEqual(["WHISTLE"]);
      return tree.get("settings").handler("on_key_down");
    };
    const press = (key: string) => render()({ key, modifiers: {} }, cx);
    press("l");
    expect(view.keys.field).toBe("st-sounds");
    press("j");
    expect(view.keys.field).toBe("st-play-blocked");
    press("enter");
    expect(sounds).toEqual(["blocked"]);
    press("k");
    expect(view.keys.field).toBe("st-sounds");
    press("h");
    expect(view.keys.field).toBe("section");
    expect(view.section).toBe("alerts");
    press("right");
    expect(view.keys.field).toBe("st-sounds");
    press("left");
    expect(view.keys.field).toBe("section");
    expect(disk.writes).toBe(0);
  } finally {
    whistle = false;
  }
});

test("bad sound filenames leave the rest of the alerts page usable", async () => {
  const { toggle } = await alertControls('{"sounds":{"blocked":42,"done":false},"theme":"night"}');
  await toggle();
  expect(disk.writes).toBe(1);
  expect(disk.raw).toContain('"theme": "night"');
});

test("a successful queued save clears the same control's earlier error", async () => {
  resetDisk("{}");
  const { store } = settingsView();
  const first = settled((cx) =>
    store.change(
      () => {
        throw new Error("failed edit");
      },
      cx,
      "wsl",
    ),
  );
  const next = settled((cx) =>
    store.change(
      (p) => {
        p.wsl = "Debian";
      },
      cx,
      "wsl",
    ),
  );
  await Promise.all([first, next]);
  expect(saved()).toEqual({ wsl: "Debian" });
  expect(store.errors.wsl).toBeUndefined();
});
