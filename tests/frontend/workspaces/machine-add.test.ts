import type { JsonObject } from "../../../defaults/shared/json";
import type MachineAdd from "../../../defaults/mods/machine-add/main.ts";
import type { HerdAdd } from "../../../defaults/mods/machine-add/herd.ts";
import type { connections } from "../../../defaults/mods/machine-add/ssh/connections.ts";
import type { parseConfig } from "../../../defaults/mods/machine-add/ssh/config.ts";
import { isObject } from "../../../defaults/shared/json.ts";
import { mountInstalled, installedFunctions } from "../fixtures/mount";
import type { Windowless } from "../fixtures/mount";
import { Element } from "../fixtures/elements";
import { expect, test } from "bun:test";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";

const main = "mods/machine-add/main.js";
type MachineFixture = Omit<MachineAdd, "herd"> & { herd?: Windowless<HerdAdd, object> };
function setup(result: { code: number; stdout?: string; stderr?: string }) {
  const calls: Array<Array<string>> = [];
  const overlays: Array<unknown> = [];
  const machines: Array<{ target: string; name: string }> = [];
  const probes: Array<unknown> = [];
  const timers: Array<(cx: object) => void> = [];
  let task: Promise<void>;
  let input = "";
  const values = {
    ScrollHandle: { new: () => ({}) },
    View: class {},
    div() {},
    svg() {},
    TextView: {},
    v_flex() {},
    h_flex() {},
    InputState: {
      new: () => ({
        on() {},
        focus() {},
        value: () => input,
        set_value(next: string) {
          input = next;
        },
      }),
    },
    Input: {},
    home: () => "/home/test",
    readTextFile: async () => null,
    shared: () => false,
    theme() {},
    props: () => ({ tab: "ssh" }),
    closeOverlay() {},
    openOverlay: (...args: Array<unknown>) => overlays.push(args),
    exec: async (_cmd: string, _args: Array<string>, options: { on: string }) => {
      probes.push(options.on);
      return { stdout: "Darwin\n/remote/herdr-core\n" };
    },
    hc: async (args: Array<string>) => {
      calls.push(args);
      if (args[1] === "add") {
        if (result.code === 0) {
          machines.push({ target: args[2], name: args[2] });
        }
        return result;
      }
      return { code: 0, stdout: JSON.stringify({ machines }) };
    },
  };
  const cx = {
    notify() {},
    focus_handle: () => ({ focus() {} }),
    spawn(fn: (cx: object) => Promise<void>) {
      task = fn(cx);
    },
    timer: {
      after() {},
      every(_ms: number, fn: (cx: object) => void) {
        timers.push(fn);
      },
    },
  };
  const view = mountInstalled<MachineAdd, typeof cx>(main, values, { methods: ["init", "add"] });
  view.init({}, cx);
  return {
    view,
    calls,
    overlays,
    machines,
    probes,
    async add(target = "my-host", next?: string) {
      await task;
      view.input.set_value(target);
      view.add(` ${target} `, cx);
      if (next) {
        view.input.set_value(next);
      }
      await task;
    },
    async poll() {
      timers.forEach((fn) => fn(cx));
      await task;
    },
  };
}

for (const kind of ["hc_missing", "incompatible", "login_needed", "auth_failed", "host_key"]) {
  test(`${kind} gives terminal instructions without starting a terminal`, async () => {
    const s = setup({ code: 1, stdout: JSON.stringify({ error: { kind, message: "needs attention" } }) });
    await s.add();
    expect(s.view.connections.status("my-host")?.message).toContain("Couldn't add my-host here");
    expect(s.view.connections.status("my-host")?.message).toContain("`hc machine add my-host`");
    expect(s.view.connections.status("my-host")?.message).toContain("`hc machine --help`");
    expect(s.view.connections.machine("my-host")).toBeUndefined();
    expect(s.calls.every((args) => args[0] === "machine")).toBe(true);
    expect(s.overlays).toEqual([]);
  });
}

for (const message of ["Enter password", "Enter passphrase", "new host key", "Permission denied", "needs a login"]) {
  test(`${message} also gives instructions`, async () => {
    const s = setup({ code: 1, stderr: JSON.stringify({ error: { kind: "other", message } }) });
    await s.add();
    expect(s.view.connections.status("my-host")?.message).toContain("`hc machine add my-host`");
  });
}

for (const [target, quoted] of [
  ["ssh://user@[::1]:2222", "'ssh://user@[::1]:2222'"],
  ["host';echo $HOME", String.raw`'host'\'';echo $HOME'`],
]) {
  test(`instructions quote ${target} as one shell argument`, async () => {
    const s = setup({ code: 1, stdout: JSON.stringify({ error: { kind: "host_key" } }) });
    await s.add(target);
    expect(s.view.connections.status(target)?.message).toContain(`\`hc machine add ${quoted}\``);
    expect(s.calls.find((args) => args[1] === "add")?.[2]).toBe(target);
    const shell = Bun.spawnSync(["sh", "-c", `printf '%s' ${quoted}`]);
    expect(shell.exitCode).toBe(0);
    expect(shell.stdout.toString()).toBe(target);
  });
}

test("pending guidance clears when another terminal adds the host and checks Mac permissions", async () => {
  const s = setup({ code: 1, stdout: JSON.stringify({ error: { kind: "host_key" } }) });
  await s.add();
  await s.poll();
  expect(s.view.connections.status("my-host")?.command).toBe("hc machine add my-host");
  expect(s.view.connections.status("my-host")?.message).toContain("hc machine add my-host");
  expect(s.probes).toEqual([]);
  s.machines.push({ target: "my-host", name: "remote" });
  await s.poll();
  expect(s.view.connections.machine("my-host")).toBeDefined();
  expect(s.view.connections.status("my-host")).toBeUndefined();
  expect(s.view.input.value()).toBe("");
  expect(s.view.macs.get("my-host")).toEqual({ name: "remote", core: "/remote/herdr-core" });
  expect(s.probes).toEqual(["remote"]);
  const count = s.calls.length;
  await s.poll();
  expect(s.calls.length).toBeGreaterThan(count);
});

test("other failures keep their message and do not poll", async () => {
  const s = setup({ code: 1, stdout: JSON.stringify({ error: { kind: "offline", message: "connection refused" } }) });
  await s.add();
  expect(s.view.connections.status("my-host")?.message).toBe("connection refused");
  const count = s.calls.length;
  await s.poll();
  expect(s.calls.length).toBe(count);
});

test("success refreshes the list and clears the typed target without opening anything", async () => {
  const s = setup({ code: 0, stdout: "{}" });
  await s.add();
  expect(s.view.connections.machine("my-host")).toBeDefined();
  expect(s.view.connections.status("my-host")).toBeUndefined();
  expect(s.view.input.value()).toBe("");
  expect(s.probes).toEqual(["my-host"]);
  expect(s.calls.filter((args) => args[1] === "ls")).toHaveLength(2);
  expect(s.calls.every((args) => args[0] === "machine")).toBe(true);
  expect(s.overlays).toEqual([]);
});

test("a completed connection keeps the target entered while it was connecting", async () => {
  const s = setup({ code: 0, stdout: "{}" });
  await s.add("my-host", "next-host");
  expect(s.view.input.value()).toBe("next-host");
});

test("a poll started before a connection cannot replace the newer machine list", async () => {
  const { connections: create } = installedFunctions<{ connections: typeof connections }>(
    "mods/machine-add/ssh/connections.js",
    {},
    "connections",
  );
  const slow = Promise.withResolvers<void>();
  let added = false;
  const ssh = create(
    async ([, action]) => {
      if (action === "add") {
        added = true;
      }
      const machines = added ? [{ name: "remote", target: "office" }] : [];
      if (!added) {
        await slow.promise;
      }
      return { code: 0, stdout: JSON.stringify({ machines }), stderr: "" };
    },
    async () => {},
  );
  const poll = ssh.refresh();
  const connect = ssh.begin("office");
  expect(ssh.begin("office")).toBeUndefined();
  await connect?.();
  slow.resolve();
  await poll;
  expect(ssh.machine("office")?.name).toBe("remote");
});

// The ssh config reading with real files and a real sh, started the way Herdr
// starts programs, so a Windows home (C:\Users\...) behaves as it does there.
async function hostsUnder(prefix: string) {
  const home = await mkdtemp(join(tmpdir(), prefix));
  try {
    await mkdir(join(home, ".ssh", "config.d"), { recursive: true });
    const config = "Include config.d/*\nHost direct\n";
    await writeFile(join(home, ".ssh", "config"), config);
    await writeFile(join(home, ".ssh", "config.d", "a-work"), "Host work\n  HostName 10.0.0.1\n");
    await writeFile(join(home, ".ssh", "config.d", "b-lab"), "Host lab\n");
    const values = {
      home: () => home,
      readTextFile: (file: string) => readFile(file, "utf8"),
      exec: async (program: string, args: Array<string>) => {
        const p = Bun.spawnSync([program, ...args]);
        return { code: p.exitCode, stdout: p.stdout.toString(), stderr: p.stderr.toString() };
      },
    };
    const configReader = installedFunctions<{ parseConfig: typeof parseConfig }>(
      "mods/machine-add/ssh/config.js",
      values,
      "parseConfig",
    );
    return (await configReader.parseConfig(config)).map((h) => [h.alias, h.hostname]);
  } finally {
    await rm(home, { recursive: true, force: true });
  }
}

test("every file a wildcard Include matches is listed", async () => {
  expect(await hostsUnder("herdr-ssh-")).toEqual([
    ["work", "10.0.0.1"],
    ["lab", null],
    ["direct", null],
  ]);
});

test("a wildcard Include is listed under a home with a space", async () => {
  expect(await hostsUnder("herdr ssh ")).toEqual([
    ["work", "10.0.0.1"],
    ["lab", null],
    ["direct", null],
  ]);
});

function herdSetup(
  respond: (args: Array<string>, options: { on?: string }) => JsonObject | Promise<JsonObject>,
  status = { joined: true, admin: true },
) {
  const calls: Array<Array<string>> = [];
  const closed: Array<string> = [];
  const returned: Array<Array<unknown>> = [];
  const saved = new Map<string, unknown>();
  const tasks: Array<Promise<void>> = [];
  const timers: Array<(cx: object) => void> = [];
  const buttons = new Map<string, () => void>();
  const polygons: Array<Array<Array<number>>> = [];
  let visible = true;
  const cx = {
    notify() {},
    stop_propagation() {},
    focus_handle: () => ({ focus() {} }),
    write_to_clipboard(_value: string) {},
    open_url() {},
    spawn(task: (cx: object) => Promise<void>) {
      tasks.push(task(cx));
    },
    timer: {
      every(_ms: number, tick: (cx: object) => void) {
        timers.push(tick);
      },
    },
  };
  function element() {
    let id = "";
    const el = new Element((name, [argument]) => {
      if (name === "id" && typeof argument === "string") {
        id = argument;
      }
      if (name === "on_click") {
        buttons.set(id, () => el.handler("on_click")({}, cx));
      }
    });
    return el;
  }
  const values = {
    View: class {},
    div: element,
    ScrollHandle: { new: () => ({}) },
    props: () => ({ overlay: "add" }),
    closeOverlay: (id: string) => closed.push(id),
    run: (command: string, args: unknown) => returned.push([command, args]),
    home: () => "/home/test",
    readTextFile: async () => null,
    hc: async () => ({ code: 0, stdout: '{"machines":[]}' }),
    shared: (key: string) => key === "herd.enabled",
    h_flex: element,
    v_flex: element,
    svg: element,
    PathBuilder: {
      fill: () => ({ add_polygon: (points: Array<Array<number>>) => polygons.push(points), build: () => polygons }),
    },
    Input: { new: element },
    InputState: {
      new: () => {
        let value = "";
        return {
          on() {},
          set_value(next: string) {
            value = next;
          },
          value: () => value,
        };
      },
    },
    setShared: (key: string, value: unknown) => saved.set(key, value),
    window: () => ({ visible }),
    exec: async (_program: string, [_, ...args]: Array<string>, options: { on?: string }) => {
      calls.push(args);
      const data: unknown = await (args.join(" ") === "network status"
        ? status
        : args.join(" ") === "server status"
          ? { core: { name: "desktop" } }
          : respond(args, options));
      return { code: isObject(data) && data.error ? 1 : 0, stdout: JSON.stringify(data) };
    },
  };
  const view = mountInstalled<MachineFixture, typeof cx>(main, values, { methods: ["init", "key"] });
  view.init({}, cx);
  if (!view.herd) {
    throw new Error("Herd tab did not initialize");
  }
  async function settled() {
    while (tasks.length) {
      await Promise.all(tasks.splice(0));
    }
  }
  return {
    view,
    herd: view.herd,
    calls,
    closed,
    returned,
    saved,
    cx,
    buttons,
    polygons,
    settled,
    setVisible(value: boolean) {
      visible = value;
    },
    tick() {
      timers.forEach((timer) => timer(cx));
    },
  };
}

const fullInvite = { id: "full", token: "herdr-invite/2:full", expires_at: 4_000_000_000, admin: true };
const herdTheme = { muted: "#ccc", accent: "#abc", foreground: "#eee" } as const;

test("dismissing waits for a slow invite to be created and cancels it before closing", async () => {
  const creation = Promise.withResolvers<typeof fullInvite>();
  const started = Promise.withResolvers<void>();
  const screen = herdSetup((args) => {
    if (args.length === 1) {
      started.resolve();
      return creation.promise;
    }
    return { cancelled: 1 };
  });
  await started.promise;
  screen.view.key({ key: "escape" }, screen.cx);
  expect(screen.closed).toEqual([]);
  expect(screen.calls).toEqual([["network", "status"], ["invite"]]);
  creation.resolve(fullInvite);
  await screen.settled();
  expect(screen.calls.at(-1)).toEqual(["invite", "--cancel", "full"]);
  expect(screen.closed).toEqual(["add"]);
});

test("dismissing waits for the temporary SSH add and removes it without joining", async () => {
  const adding = Promise.withResolvers<{ name: string }>();
  const started = Promise.withResolvers<void>();
  const screen = herdSetup((args) => {
    if (args.length === 1) {
      return fullInvite;
    }
    if (args[1] === "add") {
      started.resolve();
      return adding.promise;
    }
    return {};
  });
  await screen.settled();
  screen.herd.invite(screen.cx, false, { name: "lab", target: "lab" });
  await started.promise;
  screen.view.key({ key: "escape" }, screen.cx);
  expect(screen.closed).toEqual([]);
  expect(screen.calls).not.toContainEqual(["machine", "rm", "--ssh", "herd-setup-full"]);
  adding.resolve({ name: "herd-setup-full" });
  await screen.settled();
  expect(screen.calls.filter((args) => args[0] === "machine")).toEqual([
    ["machine", "add", "--temp", "--name", "herd-setup-full", "--", "lab"],
    ["machine", "rm", "--ssh", "herd-setup-full"],
  ]);
  expect(screen.calls.some((args) => args[0] === "join")).toBe(false);
  expect(screen.closed).toEqual(["add"]);
});

test("failed SSH joining removes the temporary route and retains a copyable fallback", async () => {
  const screen = herdSetup((args, options) => {
    if (args.length === 1) {
      return fullInvite;
    }
    if (args[0] === "join") {
      expect(options.on).toBe("herd-setup-full");
      return { error: { message: "unreachable" } };
    }
    return {};
  });
  await screen.settled();
  screen.herd.invite(screen.cx, false, { name: "lab", target: "lab" });
  await screen.settled();
  expect(screen.calls.at(-1)).toEqual(["machine", "rm", "--ssh", "herd-setup-full"]);
  screen.herd.inviteSheet(herdTheme);
  let copied = "";
  screen.cx.write_to_clipboard = (value: string) => {
    copied = value;
  };
  screen.buttons.get("herd-copy")?.();
  expect(copied).toBe("hc join herdr-invite/2:full --name lab");
});

test("a limited invite replaces the old code and pauses polling while hidden", async () => {
  const screen = herdSetup((args) =>
    args[0] === "invite" && args.length === 1
      ? {
          ...fullInvite,
          qr_svg: '<svg viewBox="0 0 48 48"><path fill="black" d="M4 5h1v1h-1z"/></svg>',
        }
      : args[1] === "--no-admin"
        ? { ...fullInvite, id: "limited", admin: false }
        : { invites: [] },
  );
  await screen.settled();
  expect(screen.polygons).toEqual([
    [
      [16, 20],
      [20, 20],
      [20, 24],
      [16, 24],
    ],
  ]);
  screen.herd.scope.add("local-key");
  screen.herd.expiry = "2h";
  screen.herd.limited = true;
  // The replaced code must be cancelled before the next one is minted.
  screen.herd.invite(screen.cx, true);
  await screen.settled();
  expect(screen.calls.slice(-2)).toEqual([
    ["invite", "--cancel", "full"],
    ["invite", "--no-admin", "--outbound", "local-key", "--ttl", "2h"],
  ]);
  screen.setVisible(false);
  screen.tick();
  expect(screen.calls.at(-1)?.[1]).toBe("--no-admin");
  screen.setVisible(true);
  screen.tick();
  await screen.settled();
  expect(screen.calls.at(-1)).toEqual(["invite", "--list"]);
});

test("non-admin members dismiss discovery without starting the invite or reading the hostname", async () => {
  const screen = herdSetup(
    () => {
      throw new Error("unexpected command");
    },
    { joined: true, admin: false },
  );
  await screen.settled();
  screen.herd.overview(herdTheme);
  expect(screen.buttons.has("herd-invite")).toBe(false);
  screen.herd.invite(screen.cx);
  expect(screen.calls).toEqual([["network", "status"]]);
  expect(screen.saved.get("herd.discoveryDismissed")).toBe(true);
});

test("failed login cancellation clears the pending approval and permits another login", async () => {
  const wait = Promise.withResolvers<{ error: { message: string } }>();
  const waiting = Promise.withResolvers<void>();
  const screen = herdSetup(
    (args) => {
      if (args[2] === "start") {
        return { url: "http://127.0.0.1/approve", user_code: "TEST" };
      }
      if (args[2] === "wait") {
        waiting.resolve();
        return wait.promise;
      }
      return { error: { message: "no pending login" } };
    },
    { joined: false, admin: false },
  );
  await screen.settled();
  expect(screen.herd.startName.value()).toBe("desktop");
  screen.herd.login(screen.cx);
  await waiting.promise;
  screen.herd.cancelApproval(screen.cx);
  wait.resolve({ error: { message: "cancelled" } });
  await screen.settled();
  expect(screen.herd.loginPending).toBe(false);
  expect(screen.herd.approval).toBeNull();
  expect(screen.herd.error).toBe("no pending login");
});

test("Escape from the Settings hand-off cancels the invite and returns to Your herd", async () => {
  const cancelled = Promise.withResolvers<{ cancelled: number }>();
  const started = Promise.withResolvers<void>();
  const screen = herdSetup((args) => {
    if (args.length === 1) {
      return fullInvite;
    }
    started.resolve();
    return cancelled.promise;
  });
  screen.view.fromSettings = true;
  await screen.settled();
  screen.view.key({ key: "escape" }, screen.cx);
  await started.promise;
  expect(screen.calls.at(-1)).toEqual(["invite", "--cancel", "full"]);
  expect(screen.closed).toEqual([]);
  expect(screen.returned).toEqual([]);
  cancelled.resolve({ cancelled: 1 });
  await screen.settled();
  expect(screen.closed).toEqual(["add"]);
  expect(screen.returned).toEqual([["app.settings", { section: "machines" }]]);
});
