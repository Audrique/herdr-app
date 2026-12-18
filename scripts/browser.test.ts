import { expect, test } from "bun:test";
import { randomBytes } from "node:crypto";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import * as panel from "../defaults/addons/nix-browser/panel.js";

const dir = join(import.meta.dir, "../defaults/addons/nix-browser");
const size = { width: 400, height: 500 };
const click = { local_position: { x: 30, y: 25 }, bounds: size, modifiers: {}, click_count: 1 };
const key = { key: "j", key_char: "j", keystroke: "j", modifiers: {} };

test("addresses require an explicit loopback port and no credentials", () => {
  expect(panel.address(" LOCALHOST:3000/Case?x=1 ")).toBe("http://localhost:3000/Case?x=1");
  expect(panel.address("https://[::1]:444/#preview")).toBe("https://[::1]:444/#preview");
  for (const value of [
    "",
    "localhost",
    "localhost:0",
    "127.0.0.1:65536",
    "localhost.example:80",
    "127.1:3000",
    "https://example.test/",
    "file:///x",
    "javascript:alert(1)",
    "http://user@localhost:80",
    "localhost:80@other",
    "localhost:80\\@other",
    "localhost:80/a\nb",
    `localhost:80/${"a".repeat(4096)}`,
  ])
    expect(panel.address(value)).toBeUndefined();
});

test("pointer respects letterboxing, scroll direction and maximum viewport; normal keys reach Chromium", () => {
  expect(panel.viewport({ width: 2560, height: 1500 })).toEqual({ width: 1280, height: 750 });
  const move = { ...click, bounds: { width: 1000, height: 1000 }, local_position: { x: 200, y: 100 } };
  expect(panel.pointer("mousePressed", move, size)).toMatchObject({ x: 50, y: 50, button: "left", buttons: 1 });
  expect(panel.pointer("mouseWheel", { ...move, delta: { x: 0, y: -40 } }, size)).toMatchObject({ deltaY: 20 });
  expect(panel.keyEvent(key, false)).toMatchObject({ code: "KeyJ", text: "j", type: "keyDown" });
  expect(panel.keyEvent(key, true)).toMatchObject({ text: "", type: "keyUp" });
  expect(panel.keyEvent({ key: "left", modifiers: { shift: true } }, false)).toMatchObject({
    key: "ArrowLeft",
    modifiers: 8,
  });
});

// Evaluate the actual View with in-memory host boundaries. No desktop, home,
// command, timer or Core access in the default Bun suite.
function harness() {
  const browser = { id: "browser", type: "block", content: { mod: "nix-browser" } };
  const stack = { type: "stack", active: "browser", children: [{ id: "files", type: "block" }, browser] };
  const root = { hidden: false, children: [stack] };
  const space = { active: true, id: "s", machine: null as string | null };
  const host = { checking: false, visible: true, platform: "linux", focus: "", back: 0 };
  const calls: unknown[][] = [];
  const writes: [string, string][] = [];
  let value = "localhost:3000",
    enter: (key: string, cx: unknown) => void,
    wake: () => void,
    exit: (result: { code: number }) => void;
  const cx = {
    focus_handle: () => ({
      focus: () => {
        host.focus = "page";
      },
      is_focused: () => host.focus === "page",
    }),
    spawn: (fn: (context: unknown) => Promise<void>) => fn(cx),
    notify() {},
    stop_propagation() {},
    sleep: () =>
      new Promise<void>((resolve) => {
        wake = resolve;
      }),
  };
  const images: string[] = [];
  const el: object = new Proxy(
    {},
    {
      get: (_, method) =>
        method === "when"
          ? (condition: boolean, apply: (node: object) => object) => (condition ? apply(el) : el)
          : () => el,
    },
  );
  const globals = {
    ...panel,
    v_flex: () => el,
    h_flex: () => el,
    div: () => el,
    Input: { new: () => el },
    theme: () => ({}),
    image: (path: string) => {
      images.push(path);
      return el;
    },
    View: class {},
    Utility: class {
      constructor(_id: string, _cx: unknown, move: typeof enter) {
        enter = move;
      }
      select() {}
      back() {
        host.back++;
      }
      frame(el: unknown) {
        return el;
      }
      mark(el: unknown) {
        return el;
      }
    },
    InputState: {
      new: () => ({
        on() {},
        set_selected_range() {},
        value: () => value,
        set_value: (s: string) => {
          value = s;
        },
        focus: () => {
          host.focus = "address";
        },
      }),
    },
    focused: () => ({ pane: "p" }),
    run: () => {
      host.focus = "pane";
    },
    checking: () => host.checking,
    window: () => host,
    layout: () => root,
    spaces: () => [space],
    shared: () => "main",
    appHome: () => "/synthetic",
    exec: (...args: unknown[]) => {
      calls.push(args);
      return new Promise((resolve) => {
        exit = resolve;
      });
    },
    readTextFile: async () => JSON.stringify({ seq: 0, frame: 1, size, url: "http://localhost:3000/" }),
    writeFile: async (path: string, text: string) => {
      writes.push([path, text]);
    },
  };
  const source = readFileSync(join(dir, "main.js"), "utf8")
    .replace(/^import [^;]+;/gm, "")
    .replace("export default class", "return class");
  const Browser = new Function(...Object.keys(globals), source)(...Object.values(globals));
  const view = new Browser();
  view.init({}, cx);
  view.size = size;
  return {
    view,
    cx,
    host,
    stack,
    root,
    space,
    calls,
    writes,
    images,
    enter: () => enter("enter", cx),
    wake: () => wake(),
    exit: (code: number) => exit({ code }),
  };
}

test("Whistle entry only focuses the address; checks, hidden copies and remote spaces never launch", () => {
  const h = harness();
  h.view.render();
  h.enter();
  expect(h.host.focus).toBe("address");
  for (const disabled of [
    { checking: true },
    { checking: false, visible: false },
    { visible: true, platform: "windows" },
  ]) {
    Object.assign(h.host, disabled);
    h.view.open(h.cx);
  }
  h.host.platform = "linux";
  h.stack.active = "files";
  h.view.open(h.cx);
  h.stack.active = "browser";
  h.root.hidden = true;
  h.view.open(h.cx);
  h.root.hidden = false;
  h.space.machine = "remote";
  h.view.open(h.cx);
  expect(h.calls).toHaveLength(0);
  expect(h.writes).toHaveLength(0);
});

test("only explicit Go launches; switch and close retire only their mailbox; Ctrl+Space restores the panel", async () => {
  const h = harness();
  h.view.open(h.cx);
  await Bun.sleep(0);
  expect(h.calls).toHaveLength(1);
  expect(JSON.stringify(h.calls)).not.toContain("localhost");
  expect(h.writes[0][1]).toContain("http://localhost:3000");
  const session = h.view.session;
  h.view.key(key, h.cx, false);
  h.view.key({ keystroke: "ctrl-space" }, h.cx, false);
  expect(session.events).toHaveLength(1);
  expect(session.events[0].data.text).toBe("j");
  expect(h.host).toMatchObject({ back: 1, focus: "pane" });
  h.view.render();
  expect(h.images).toEqual([`mods/nix-browser-frames-${session.id}/1.jpg`]);
  h.images.length = 0;
  h.space.id = "another";
  h.view.render();
  expect(h.images).toHaveLength(0);
  h.wake();
  await Bun.sleep(0);
  expect(h.view.session).toBeNull();
  expect(h.writes.at(-1)).toEqual([`${session.dir}/stop`, "1"]);
  h.view.input.set_value("localhost:4000");
  h.view.open(h.cx);
  const second = h.view.session;
  expect(second.dir).not.toBe(session.dir);
  await h.view.close();
  expect(h.writes.at(-1)).toEqual([`${second.dir}/stop`, "1"]);
});

test("missing local runtime is actionable and does not retry", async () => {
  const h = harness();
  h.view.open(h.cx);
  h.exit(127);
  await Bun.sleep(0);
  expect(h.view.warning).toContain("Node.js 22+");
  expect(h.view.warning).toContain("google-chrome");
  expect(h.view.session).toBeNull();
  expect(h.calls).toHaveLength(1);
});

// Explicit opt-in only: exercise the private CDP pipe using synthetic pages,
// no app, display, user profile, agent, or inherited browser environment.
test.if(process.env.HERDR_BROWSER_SMOKE === "1")(
  "disposable headless helper paints, interacts, navigates and cleans up",
  async () => {
    let loads = 0,
      escaped = 0;
    const other = Bun.serve({
      hostname: "127.0.0.1",
      port: 0,
      fetch() {
        escaped++;
        return new Response("other");
      },
    });
    const server = Bun.serve({
      hostname: "127.0.0.1",
      port: 0,
      fetch(req) {
        if (new URL(req.url).pathname === "/next") loads++;
        return new Response(
          `<body style="height:2000px"><input style="width:180px;height:60px" oninput="location.hash=this.value">
      <img src="${other.url}"><script>onscroll=()=>location.hash='scrolled'</script>`,
          { headers: { "Content-Type": "text/html" } },
        );
      },
    });
    const home = mkdtempSync(join(tmpdir(), "browser-test-"));
    const id = randomBytes(12).toString("hex");
    const box = join(home, `.nix-browser-${id}`);
    const frames = join(home, "mods", `nix-browser-frames-${id}`);
    mkdirSync(join(home, "mods", "unrelated"), { recursive: true });
    const child = Bun.spawn(["node", join(dir, "preview.mjs"), home, id], {
      env: { PATH: process.env.PATH, HOME: home, TMPDIR: home },
      cwd: home,
      stdin: "ignore",
      stdout: "ignore",
      stderr: "ignore",
    });
    let seq = 0;
    async function wait(ok: (s: { frame: number; url: string; size: typeof size }) => boolean) {
      for (let i = 0; i < 160; i++) {
        if (child.exitCode != null) throw new Error(`Helper exited with code ${child.exitCode}`);
        if (existsSync(join(box, "state"))) {
          const s = JSON.parse(readFileSync(join(box, "state"), "utf8"));
          if (s.seq === seq && ok(s)) return s;
        }
        await Bun.sleep(25);
      }
      throw new Error(`Timed out at batch ${seq}: ${readFileSync(join(box, "state"), "utf8")}`);
    }
    function send(...events: unknown[]) {
      writeFileSync(join(box, "input"), `${JSON.stringify({ seq: ++seq, size, events })}\n`);
    }
    try {
      const url = server.url.href;
      expect((await wait(() => true)).frame).toBe(0);
      send({ action: "open", data: url });
      const first = await wait((s) => s.frame > 0 && s.url === url);
      expect(first.size).toEqual(size);
      expect(readFileSync(join(frames, `${first.frame % 6}.jpg`)).readUInt16BE()).toBe(0xffd8);
      send(
        ...["mousePressed", "mouseReleased"].map((type) => ({
          action: "mouse",
          data: panel.pointer(type, click, size),
        })),
        ...[false, true].map((up) => ({ action: "key", data: panel.keyEvent(key, up) })),
      );
      await wait((s) => s.url.endsWith("#j"));
      send({ action: "mouse", data: panel.pointer("mouseWheel", { ...click, delta: { x: 0, y: -280 } }, size) });
      await wait((s) => s.url.endsWith("#scrolled"));
      send({ action: "open", data: `${url}next` });
      await wait((s) => s.url.endsWith("/next"));
      send({ action: "back" });
      await wait((s) => !s.url.endsWith("/next"));
      send({ action: "forward" });
      await wait((s) => s.url.endsWith("/next"));
      const before = loads;
      send({ action: "reload" });
      await wait(() => loads > before);
      send({ action: "resize", data: { width: 380, height: 470 } });
      const resized = await wait((s) => s.size.width === 380);
      const jpeg = readFileSync(join(frames, `${resized.frame % 6}.jpg`));
      const sof = jpeg.indexOf(Buffer.from([0xff, 0xc0]));
      expect(sof).toBeGreaterThan(0);
      expect(jpeg.readUInt16BE(sof + 7)).toBe(380);
      expect(escaped).toBe(0);
      expect(readdirSync(frames).length).toBeLessThanOrEqual(6);
      writeFileSync(join(box, "stop"), "1");
      expect(await child.exited).toBe(0);
      expect(readdirSync(home)).toEqual(["mods"]);
      expect(readdirSync(join(home, "mods"))).toEqual(["unrelated"]);
    } finally {
      server.stop(true);
      other.stop(true);
      if (child.exitCode == null) child.kill();
      await child.exited;
      rmSync(home, { recursive: true, force: true });
    }
  },
  20000,
);
