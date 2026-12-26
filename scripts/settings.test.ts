import { test, expect, mock } from "bun:test";

// What a click in the Settings window writes to settings.json, without a window or a core.
// settings.json as the mod sees it through readTextFile / writeTextFile.
const disk: {
  raw: string | null;
  writes: number;
  fail?: string;
  readFail?: string;
  race?: string;
  beforeWrite?: () => Promise<void>;
  toasts: Array<any>;
} = { raw: null, writes: 0, toasts: [] };

function resetDisk(raw: string | null, { fail, readFail, race }: Pick<typeof disk, "fail" | "readFail" | "race"> = {}) {
  Object.assign(disk, { raw, writes: 0, fail, readFail, race, beforeWrite: undefined, toasts: [] });
}

function delayNextWrite() {
  let signalStarted!: () => void;
  let release!: () => void;
  const started = new Promise<void>((resolve) => {
    signalStarted = resolve;
  });
  const released = new Promise<void>((resolve) => {
    release = resolve;
  });
  disk.beforeWrite = () => {
    disk.beforeWrite = undefined;
    signalStarted();
    return released;
  };
  return { started, release };
}
const element: any = new Proxy(
  {},
  {
    get: () => () => element,
  },
);
type Rendered = {
  items: Array<Rendered | string>;
  id?: string;
  click?: (event: unknown, cx: unknown) => void;
  key?: (event: unknown, cx: unknown) => void;
};

function recordElement() {
  const node: Rendered = { items: [] };
  const proxy: any = new Proxy(node, {
    get(target, method) {
      if (method in target || method === "id" || method === "click") {
        if (method === "id" && !target.id) {
          return (id: string) => {
            target.id = id;
            return proxy;
          };
        }
        return Reflect.get(target, method);
      }
      if (method === "child") {
        return (item: Rendered | string) => {
          node.items.push(item);
          return proxy;
        };
      }
      if (method === "children") {
        return (items: Array<Rendered>) => {
          node.items.push(...items);
          return proxy;
        };
      }
      if (method === "map") {
        return (transform: (el: Rendered) => Rendered) => transform(proxy);
      }
      if (method === "when") {
        return (yes: boolean, build: (el: Rendered) => void) => {
          if (yes) {
            build(proxy);
          }
          return proxy;
        };
      }
      if (method === "on_key_down") {
        return (action: Rendered["key"]) => {
          node.key = action;
          return proxy;
        };
      }
      if (method === "on_click") {
        return (action: Rendered["click"]) => {
          node.click = action;
          return proxy;
        };
      }
      return () => proxy;
    },
  });
  return proxy;
}

function* renderedItems(node: Rendered | string): Iterable<Rendered | string> {
  yield node;
  if (typeof node !== "string") {
    for (const child of node.items) {
      yield* renderedItems(child);
    }
  }
}

function control(tree: Rendered | string, id: string) {
  return Array.from(renderedItems(tree)).find((item): item is Rendered => typeof item !== "string" && item.id === id);
}

let record = false;
let whistle = false;
const sounds: Array<string> = [];
let platform = "linux";
const herdEnabled = true;
const overlayChanges: Array<Array<unknown>> = [];
let wslList: { code: number; stdout: string; stderr: string } | Error;
const commands: Array<string> = [];
const makeElement = () => (record ? recordElement() : element);
let herdHc: ((args: Array<string>) => Promise<{ code: number; stdout: string; stderr: string }>) | undefined;
mock.module("gpui-kit", () => ({
  View: class {},
  div: makeElement,
  svg: makeElement,
  image: makeElement,
  PathBuilder: {},
}));
mock.module("gpui-base", () => ({
  h_flex: makeElement,
  v_flex: makeElement,
  TextView: {},
  Popup: { new: makeElement },
  Scrollbar: { new: makeElement, vertical: makeElement },
  ScrollHandle: { new: () => ({ release() {} }) },
  InputState: { new: makeElement },
  Input: { new: makeElement },
}));
mock.module("herdr", () => ({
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
  notify: (n: any) => {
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
}));
// build.rs supplies these local imports only in the installed app.
Bun.plugin({
  name: "settings-build-aliases",
  setup(build) {
    const defaults = (file: string) => Bun.fileURLToPath(new URL(`../defaults/${file}`, import.meta.url));
    build.onResolve({ filter: /^\.\.?\/dialog-keys\.js$/ }, ({ importer }) => {
      if (importer.startsWith(defaults("frame/settings/")) || importer.startsWith(defaults("mods/machine-add/"))) {
        return { path: defaults("shared/dialog-keys.ts") };
      }
    });
    build.onResolve({ filter: /^\.\/surfaces\.js$/ }, ({ importer }) => {
      if (importer.startsWith(defaults("frame/settings/")) || importer.startsWith(defaults("mods/machine-add/"))) {
        return { path: defaults("shared/surfaces.ts") };
      }
    });
    build.onResolve({ filter: /^\.\/keynames\.js$/ }, ({ importer }) => {
      if (importer === defaults("shared/dialog-keys.ts")) {
        return { path: defaults("addons/nix-whistle/keynames.ts") };
      }
    });
    build.onResolve({ filter: /^\.\/bar\.js$/ }, ({ importer }) => {
      if (importer === defaults("shared/dialog-keys.ts")) {
        return { path: defaults("addons/nix-whistle-ui/bar.ts") };
      }
    });
  },
});
const { DialogKeys } = await import("../defaults/shared/dialog-keys.ts");
const { default: SettingsView } = await import("../defaults/frame/settings/main.ts");
class Settings extends SettingsView {
  keys = new DialogKeys({ focus_handle: () => ({ focus() {} }) }, "section");
}
const { surfaces } = await import("../defaults/shared/surfaces.ts");

function contrastRatio(a: string, b: string) {
  const luminance = (hex: string) =>
    [0.2126, 0.7152, 0.0722].reduce((sum, weight, i) => {
      const offset = 1 + i * 2;
      const channel = Number.parseInt(hex.slice(offset, offset + 2), 16) / 255;
      return sum + weight * (channel <= 0.04045 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4);
    }, 0);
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

function settled(invoke: (cx: unknown) => void) {
  return new Promise<void>((done) => {
    invoke({ spawn: (task: (cx: unknown) => Promise<void>) => task({ notify: done }) });
  });
}

async function change(raw: string | null, edit: (q: Record<string, any>) => void, fail?: string, readFail?: string) {
  resetDisk(raw, { fail, readFail });
  const view = new Settings();
  await settled((cx) => view.change(edit, cx));
  return { view, toasts: disk.toasts };
}

test("links to retired settings pages open Alerts and expose only Alerts and machines", async () => {
  const view = new Settings();
  const previous = globalThis.window;
  Object.assign(globalThis, { window: { viewport_size: () => ({ width: 1180, height: 820 }) } });
  view.stack = [];
  view.handle = view.keys.handle;
  const cx = { notify() {}, spawn() {} };
  record = true;
  try {
    resetDisk('{"theme":"light","updates":true,"telemetry":true}');
    await view.load();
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
  } finally {
    record = false;
    Object.assign(globalThis, { window: previous });
  }
});

test("a change writes settings.json, keeping what else it holds", async () => {
  const { view, toasts } = await change('{"font_size": 15}', (q) => {
    q.wsl = "Ubuntu";
  });
  expect(JSON.parse(disk.raw!)).toEqual({ font_size: 15, wsl: "Ubuntu" });
  expect(view.person).toEqual({ font_size: 15, wsl: "Ubuntu" });
  expect(toasts).toEqual([]);
});

async function alertControls(raw: string | null, race?: string) {
  resetDisk(raw, { race });
  const view = new Settings();
  await view.load();
  record = true;
  try {
    const click = (id: string) => {
      const button = control(view.alerts(surfaces), id);
      expect(button?.click).toBeFunction();
      return () => settled((cx) => button!.click!(null, cx));
    };
    return { toggle: click("st-sounds"), system: click("st-notifications-System"), view };
  } finally {
    record = false;
  }
}

test("an alert click saves when settings.json is empty", async () => {
  const { toggle } = await alertControls(null);
  await toggle();
  expect(JSON.parse(disk.raw!)).toEqual({ sounds: { enabled: false } });
});

test("overlapping alert edits keep both values and any declarative terminal settings", async () => {
  const { toggle, system } = await alertControls('{"font_size": 16}');
  const wait = delayNextWrite();
  const one = toggle();
  await wait.started;
  const two = system();
  wait.release();
  await Promise.all([one, two]);
  expect(JSON.parse(disk.raw!)).toEqual({ font_size: 16, sounds: { enabled: false }, notifications: "system" });
  expect(disk.toasts).toEqual([]);
});

test("an alert edit retries a conflicting write and preserves unrelated choices", async () => {
  const { toggle } = await alertControls("{}", '{"font_size": 14, "sounds":{"done":"custom.mp3"}}');
  await toggle();
  expect(JSON.parse(disk.raw!)).toEqual({ font_size: 14, sounds: { enabled: false, done: "custom.mp3" } });
  expect(disk.writes).toBe(2);
  expect(disk.toasts).toEqual([]);
});

test("two sound clicks before reload toggle the latest saved value twice", async () => {
  const { toggle } = await alertControls("{}");
  await Promise.all([toggle(), toggle()]);
  expect(JSON.parse(disk.raw!)).toEqual({ sounds: { enabled: true } });
  expect(disk.writes).toBe(2);
});

test("malformed alert settings are reported without overwriting them", async () => {
  for (const raw of ['{"sounds":[]}', '{"sounds":42}']) {
    const { toggle, view } = await alertControls(raw);
    await toggle();
    expect(disk.raw).toBe(raw);
    expect(disk.writes).toBe(0);
    expect(view.settingsErrors.sounds).toContain("must be an object");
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
  expect(view.person?.wsl).toBeUndefined();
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
  const view = new Settings();
  view.person = { wsl: "Ubuntu" };
  view.wslDistros = [];
  platform = "windows";
  try {
    wslList = new Error("wsl.exe unavailable");
    await view.loadWsl();
    expect(view.wslListError).toContain("Couldn't list WSL distros: Error: wsl.exe unavailable");
    expect(view.person.wsl).toBe("Ubuntu");
    wslList = { code: 1, stdout: "", stderr: "WSL is starting" };
    await view.loadWsl();
    expect(view.wslListError).toContain("WSL is starting");
    wslList = { code: 0, stdout: "Ubuntu\r\n日本語\r\nubuntu\r\ndocker-desktop\r\n", stderr: "" };
    await view.loadWsl();
    expect(view.wslListError).toBeNull();
    expect(view.wslDistros).toEqual(["Ubuntu", "日本語"]);
  } finally {
    platform = "linux";
  }
});

test("Settings WSL Restart runs app.restart without requesting an update", () => {
  const view = new Settings();
  view.person = { wsl: "Ubuntu" };
  view.wslDistros = ["Ubuntu"];
  view.machineList = [];
  commands.length = 0;
  record = true;
  platform = "windows";
  try {
    const restart = control(view.machines({}), "st-wsl-restart");
    expect(restart?.click).toBeFunction();
    restart!.click!(null, {});
    expect(commands).toEqual(["app.restart"]);
  } finally {
    record = false;
    platform = "linux";
  }
});

test("Settings saves the chosen distro at once and keeps what else settings.json holds", async () => {
  resetDisk('{"font":"Geist","core":"/home/Name With Space/hc"}');
  const view = new Settings();
  view.handle = { focus() {} };
  await view.load();
  await settled((cx) => view.selectWsl("Ubuntu", cx));
  const expected = { font: "Geist", core: "/home/Name With Space/hc", wsl: "Ubuntu" };
  expect(view.person).toEqual(expected);
  expect(JSON.parse(disk.raw!)).toEqual(expected);
});

test("Settings saves Windows as no distro", async () => {
  resetDisk('{"font":"Geist","wsl":"Ubuntu"}');
  const view = new Settings();
  view.handle = { focus() {} };
  await view.load();
  await settled((cx) => view.selectWsl(null, cx));
  expect(view.person).toEqual({ font: "Geist" });
  expect(JSON.parse(disk.raw!)).toEqual({ font: "Geist" });
});

test("Your herd keeps the paused cloud link and gates setup and invites by core state", () => {
  const view = new Settings();
  const t = { dim: "#aaa", working: "#aa0", border: "#333", background: "#111" };
  record = true;
  try {
    view.herd = { joined: true, admin: true, relay_state: "cut", sync_state: "connected" };
    let tree = view.herdStatus(t);
    expect(Array.from(renderedItems(tree))).toContain("Relay access paused");
    expect(control(tree, "st-herd-cloud")?.click).toBeDefined();
    expect(control(view.machineHeaderAction(t), "st-herd-invite")?.click).toBeDefined();

    view.herd = { joined: true, admin: false, mode: "hosted", sync_state: "connected" };
    tree = view.herdStatus(t);
    expect(control(view.machineHeaderAction(t), "st-herd-invite")?.click).toBeDefined();
    expect(Array.from(renderedItems(tree))).toContain(
      "Limited access · only herd admins can invite devices and manage access.",
    );

    view.herd.admin = true;
    expect(control(view.machineHeaderAction(t), "st-herd-invite")?.click).toBeDefined();
    view.herd = { joined: false };
    expect(control(view.machineHeaderAction(t), "st-herd-setup")?.click).toBeDefined();
  } finally {
    record = false;
  }
});

test("limited and last-admin devices cannot change the admin toggle", () => {
  const view = new Settings();
  const desktop = { key: "desktop", name: "Desktop", inbound: "everyone", outbound: "everyone", admin: true };
  const phone = {
    key: "phone",
    name: "Phone",
    inbound: "nobody",
    outbound: "desktop",
    expires_at: 4_000_000_000,
    admin: false,
  };
  const t = { muted: "#ccc", blocked: "#f00", border: "#333", background: "#111" };
  view.herd = { admin: true, members: [desktop, phone] };
  record = true;
  try {
    const limited = view.deviceDetail(t, phone);
    expect(control(limited, "st-device-admin")?.click).toBeUndefined();
    expect(control(limited, "st-device-scope-desktop")?.click).toBeDefined();
    expect(control(limited, "st-device-extend")?.click).toBeDefined();
    expect(control(view.deviceDetail(t, desktop), "st-device-admin")?.click).toBeUndefined();

    phone.outbound = "everyone";
    phone.expires_at = 0;
    const calls: Array<Array<string>> = [];
    view.herdAction = (args: Array<string>) => calls.push(args);
    control(view.deviceDetail(t, phone), "st-device-admin")?.click?.(null, null);
    expect(calls).toEqual([["machine", "access", "phone", "--admin", "on"]]);

    view.herd.admin = false;
    const readOnly = view.deviceDetail(t, phone);
    expect(control(readOnly, "st-device-admin")?.click).toBeUndefined();
    expect(control(readOnly, "st-herd-danger")).toBeUndefined();
  } finally {
    record = false;
  }
});

test("Your herd keeps SSH add available when it cannot offer setup or invites", () => {
  const view = new Settings();
  view.person = {};
  view.machineList = [];
  const tabs: Array<string> = [];
  view.openMachineAdd = (tab: string) => tabs.push(tab);
  const t = { working: "#aa0", border: "#333", background: "#111" };
  record = true;
  try {
    for (const status of [
      undefined,
      { error: { kind: "usage" } },
      { joined: true, admin: false, sync_state: "connected" },
      { joined: true, admin: true, sync_state: "offline" },
      { joined: true, admin: true, sync_state: "connected", relay_state: "cut" },
      { joined: true, admin: true, sync_state: "removed" },
      { joined: true, admin: true, sync_state: "connected", equivocated: true },
    ]) {
      view.herd = status;
      const tree = view.machines(t);
      expect(control(tree, "st-herd-setup")).toBeUndefined();
      expect(control(tree, "st-m-add-ssh")).toBeUndefined();
      const headerBtn = view.machineHeaderAction(t);
      expect(headerBtn).toBeDefined();
      headerBtn.click!(null, {});
    }
    expect(tabs).toEqual(Array(7).fill("ssh"));

    for (const status of [{ joined: false }, { joined: true, admin: true, sync_state: "connected" }]) {
      view.herd = status;
      expect(control(view.machines(t), "st-m-add-ssh")).toBeUndefined();
    }
  } finally {
    record = false;
  }
});

test("legacy SSH remove stays compatible and switching requires a confirmed herd member", async () => {
  const view = new Settings();
  const t = { muted: "#ccc", accent: "#abc", border: "#333", background: "#111" };
  const machine = { name: "lab", target: "user@lab", state: "connected", shadows_network: "lab-peer" };
  const member = { name: "lab-peer", key: "peer" };
  view.machineBusy = {};
  view.machineResults = {};
  view.handle = { focus() {} };
  view.loadMachines = async () => {};
  let task: Promise<void> | undefined;
  const cx = {
    notify() {},
    spawn(run: (cx: any) => Promise<void>) {
      task = run(cx);
    },
  };
  const calls: Array<Array<string>> = [];
  herdHc = async (args) => {
    calls.push(args);
    return { code: 0, stdout: "{}", stderr: "" };
  };
  record = true;
  try {
    view.herd = { joined: false };
    expect(control(view.machineRow(t, machine), "st-switch-lab")).toBeUndefined();
    view.machineAction("lab", "rm", cx);
    await task;
    expect(calls).toEqual([["machine", "rm", "lab"]]);

    view.herd = { admin: true, joined: true, members: [member] };
    const shadowed = view.machineRow(t, machine);
    expect(control(shadowed, "st-m-rm-lab")).toBeUndefined();
    control(shadowed, "st-switch-lab")?.click?.(null, cx);
    await task;
    expect(calls.at(-1)).toEqual(["--json", "machine", "rm", "--ssh", "lab"]);
  } finally {
    record = false;
    herdHc = undefined;
  }
});

test("Escape dismisses the picker, confirm strip, and device page before closing Settings", () => {
  const view = new Settings();
  const cx = { notify() {} };
  view.handle = { focus() {} };
  view.stack = [{ key: "desktop", name: "Desktop" }];
  view.picking = "wsl";
  view.herdConfirm = "danger:machine:rm:desktop";
  overlayChanges.length = 0;

  view.dismiss(cx);
  expect(view.picking).toBeNull();
  expect(view.herdConfirm).toBeTruthy();
  expect(view.stack).toHaveLength(1);
  view.dismiss(cx);
  expect(view.herdConfirm).toBeNull();
  expect(view.stack).toHaveLength(1);
  view.dismiss(cx);
  expect(view.stack).toHaveLength(0);
  expect(overlayChanges).toEqual([]);
  view.dismiss(cx);
  expect(overlayChanges).toEqual([["close", "settings"]]);
});

test("leaving the herd requires a separate confirmation control", () => {
  const view = new Settings();
  const cx = { notify() {} };
  const actions: Array<Array<string>> = [];
  const args = ["network", "leave"];
  view.herdAction = (args: Array<string>) => actions.push(args);
  const render = () => view.herdDanger({ blocked: "#f00" }, "Leave this herd", "Requires a new invite.", args);
  record = true;
  try {
    const first = render();
    expect(control(first, "st-herd-confirm-confirm")).toBeUndefined();
    const trigger = control(first, "st-herd-danger")!.click!;
    trigger(null, cx);
    trigger(null, cx);
    const armed = render();
    expect(control(armed, "st-herd-danger")).toBeUndefined();
    expect(actions).toEqual([]);
    const confirm = control(armed, "st-herd-confirm-confirm")!.click!;
    control(armed, "st-herd-confirm-cancel")!.click!(null, cx);
    confirm(null, cx);
    expect(actions).toEqual([]);
    trigger(null, cx);
    control(render(), "st-herd-confirm-confirm")!.click!(null, cx);
    expect(actions).toEqual([args]);
  } finally {
    record = false;
  }
});

test("broken settings.json shows a warning with the current section", async () => {
  const view = new Settings();
  const previous = globalThis.window;
  Object.assign(globalThis, { window: { viewport_size: () => ({ width: 1280, height: 820 }) } });
  view.stack = [];
  view.section = "alerts";
  view.handle = { focus() {} };
  const cx = { notify() {} };
  record = true;
  try {
    resetDisk("{broken");
    await view.load();
    expect([...renderedItems(view.render(cx))]).toContain(
      "settings.json has errors. Check settings.error before making changes.",
    );
    resetDisk('{"sounds":{"enabled":false}}');
    await view.load();
    expect([...renderedItems(view.render(cx))]).not.toContain(
      "settings.json has errors. Check settings.error before making changes.",
    );
  } finally {
    record = false;
    Object.assign(globalThis, { window: previous });
  }
});

test("Add a machine closes Settings before opening the settings hand-off", () => {
  const view = new Settings();
  const previous = globalThis.window;
  Object.assign(globalThis, { window: { viewport_size: () => ({ width: 1280, height: 820 }) } });
  overlayChanges.length = 0;
  try {
    view.openMachineAdd("invite", { name: "lab" });
    expect(overlayChanges).toEqual([
      ["close", "settings"],
      [
        "open",
        expect.objectContaining({
          mod: "machine-add",
          kind: "dialog",
          props: { from: "settings", tab: "invite", herdSsh: { name: "lab" } },
        }),
      ],
    ]);
  } finally {
    Object.assign(globalThis, { window: previous });
  }
});

test("Settings keeps the mode below both panes, l enters the controls and h returns to the sections", async () => {
  const view = new Settings();
  const previous = globalThis.window;
  Object.assign(globalThis, { window: { viewport_size: () => ({ width: 1180, height: 820 }) } });
  view.stack = [];
  view.section = "alerts";
  view.handle = view.keys.handle;
  const cx = { notify() {}, stop_propagation() {} };
  record = true;
  whistle = true;
  sounds.length = 0;
  try {
    resetDisk("{}");
    await view.load();
    const render = () => {
      const tree = view.render(cx) as unknown as Rendered;
      expect((tree.items[0] as Rendered).id).toBe("settings");
      expect(control(tree.items[0], "whistle-ui-mode")).toBeUndefined();
      expect(control(tree.items.at(-1)!, "whistle-ui-mode")?.items).toEqual(["WHISTLE"]);
      return control(tree, "settings")!.key!;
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
    record = false;
    whistle = false;
    Object.assign(globalThis, { window: previous });
  }
});
