import { transpileModule } from "../../../../scripts/frontend/compiler";
import { afterAll, expect, test } from "bun:test";
import { randomBytes } from "node:crypto";
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  readlinkSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { keyEvent, pointer, readPreviewState } from "../../../../defaults/addons/nix-browser/panel.ts";
import assert from "node:assert/strict";
import { isObject } from "../../../../defaults/addons/nix-browser/protocol.mts";
import { click, key, size } from "./fixtures";

// Explicit opt-in only: exercise the private CDP pipe using synthetic pages,
// no app, display, user profile, agent, or inherited browser environment.
let dir: string;

if (process.env.HERDR_BROWSER_SMOKE === "1") {
  dir = mkdtempSync(join(tmpdir(), "browser-mod-"));
  afterAll(() => rmSync(dir, { recursive: true, force: true }));
  for (const name of ["chrome", "protocol", "preview"]) {
    writeFileSync(join(dir, `${name}.mjs`), transpileModule(`addons/nix-browser/${name}.mts`));
  }
}

function helper(preload = "", profile?: string, mode = "web") {
  const home = mkdtempSync(join(tmpdir(), "browser-test-"));
  const id = randomBytes(12).toString("hex");
  const box = join(home, `.nix-browser-${id}`);
  mkdirSync(join(home, "mods", "unrelated"), { recursive: true });
  const args = preload ? ["--import", `data:text/javascript,${encodeURIComponent(preload)}`] : [];
  if (profile) {
    writeFileSync(join(home, "settings.json"), JSON.stringify({ browser_use_chrome: true }));
  }
  const child = Bun.spawn(["node", ...args, join(dir, "preview.mjs"), home, id, mode], {
    env: { PATH: process.env.PATH, HOME: home, TMPDIR: home, CHROME_USER_DATA_DIR: profile },
    cwd: home,
    stdin: "ignore",
    stdout: "ignore",
    stderr: "ignore",
  });
  let seq = 0;
  let renew = 0;
  async function wait(ok: (s: ReturnType<typeof readPreviewState>) => boolean) {
    const deadline = Date.now() + 45_000;
    while (Date.now() < deadline) {
      if (child.exitCode !== null) {
        throw new Error(`Helper exited with code ${child.exitCode}`);
      }
      if (existsSync(join(box, "state"))) {
        const s = readPreviewState(readFileSync(join(box, "state"), "utf8"));
        if (s.seq === seq && ok(s)) {
          return s;
        }
        // Match the visible  Renew only an acknowledged batch, so
        // a slow startup cannot overwrite pending keystrokes or clicks.
        if (seq && s.seq === seq && Date.now() >= renew) {
          send();
        }
      }
      await Bun.sleep(25);
    }
    throw new Error(`Timed out at batch ${seq}: ${readFileSync(join(box, "state"), "utf8")}`);
  }
  function send(...events: Array<unknown>) {
    renew = Date.now() + 1000;
    writeFileSync(join(box, "input"), `${JSON.stringify({ seq: ++seq, size, events })}\n`);
  }
  async function close(code = 0) {
    try {
      if (!code && child.exitCode === null) {
        writeFileSync(join(box, "stop"), "1");
      }
      expect(await child.exited).toBe(code);
      expect(readdirSync(home).sort()).toEqual(profile ? ["mods", "settings.json"] : ["mods"]);
      expect(readdirSync(join(home, "mods"))).toEqual(["unrelated"]);
    } finally {
      if (child.exitCode === null) {
        child.kill();
      }
      await child.exited;
      rmSync(home, { recursive: true, force: true });
    }
  }
  return { box, send, wait, close };
}

test.if(process.env.HERDR_BROWSER_SMOKE === "1")(
  "live Chrome skips local previews, rejects unsafe URLs and never retries a denial",
  async () => {
    const profile = mkdtempSync(join(tmpdir(), "chrome-endpoint-"));
    const requests: Array<string> = [];
    const denied = Bun.serve({
      hostname: "127.0.0.1",
      port: 0,
      fetch(req): Response {
        requests.push(new URL(req.url).pathname);
        return new Response(null, { status: 403 });
      },
    });
    try {
      const local = helper("", profile, "local");
      expect((await local.wait(() => true)).live).toBe(false);
      await local.close();
      writeFileSync(join(profile, "DevToolsActivePort"), "9222\n//example.test");
      for (const [url, code] of [
        ["https://user@site.test/", 7],
        ["http://localhost:3000/", 7],
        ["https://site.test", 5],
      ] as const) {
        const h = helper("", profile);
        await h.wait(() => true);
        h.send({ action: "open", data: url });
        await h.close(code);
      }
      writeFileSync(join(profile, "DevToolsActivePort"), `${denied.port}\n/devtools/browser`);
      const h = helper("", profile);
      await h.wait(() => true);
      h.send({ action: "open", data: "https://site.test" });
      await h.close(5);
      expect(requests).toEqual(["/devtools/browser"]);
    } finally {
      await denied.stop(true);
      rmSync(profile, { recursive: true, force: true });
    }
  },
  45_000,
);

test.if(process.env.HERDR_BROWSER_SMOKE === "1")(
  "a new tab shares synthetic profile state and cleanup leaves the original Chrome tab alive",
  async () => {
    const home = mkdtempSync(join(tmpdir(), "chrome-live-"));
    const profile = join(home, "profile");
    const env = {
      PATH: process.env.PATH,
      HOME: home,
      TMPDIR: home,
      XDG_RUNTIME_DIR: home,
      FONTCONFIG_FILE: "/etc/fonts/fonts.conf",
    };
    const certificate = Bun.spawnSync(
      [
        "openssl",
        "req",
        "-x509",
        "-newkey",
        "rsa:2048",
        "-nodes",
        "-days",
        "1",
        "-subj",
        "/CN=site.test",
        "-keyout",
        "key",
        "-out",
        "cert",
      ],
      { cwd: home, env },
    );
    expect(certificate.exitCode).toBe(0);
    let seeded = false;
    const site = Bun.serve({
      hostname: "127.0.0.1",
      port: 0,
      tls: { key: Bun.file(join(home, "key")), cert: Bun.file(join(home, "cert")) },
      fetch(req): Response {
        const path = new URL(req.url).pathname;
        if (path === "/ready") {
          seeded = true;
        }
        if (path === "/leave") {
          return Response.redirect("https://outside.test/", 302);
        }
        return new Response(
          path === "/seed"
            ? `<script>localStorage.marker='shared';fetch('/ready')</script>`
            : `<body><input style="width:200px;height:80px" oninput="location.hash=this.value"><script>location.hash=localStorage.marker</script>`,
          { headers: { "content-type": "text/html" } },
        );
      },
    });
    // Disposable test Chrome has no approval UI. Substitute its unique test
    // endpoint only in this test process, never in the shipped connector.
    const chrome = Bun.spawn(
      [
        "google-chrome",
        "--headless=new",
        `--user-data-dir=${profile}`,
        "--remote-debugging-port=0",
        "--no-first-run",
        "--disable-background-networking",
        "--disable-gpu",
        "--ignore-certificate-errors",
        "--no-proxy-server",
        `--host-resolver-rules=MAP *.test 127.0.0.1:${site.port}, MAP * ~NOTFOUND`,
        "https://site.test/seed",
      ],
      { env, cwd: home, stdout: "ignore", stderr: "ignore" },
    );
    try {
      const deadline = Date.now() + 45_000;
      while (Date.now() < deadline && !seeded) {
        await Bun.sleep(25);
      }
      expect(seeded).toBe(true);
      const [port, path] = readFileSync(join(profile, "DevToolsActivePort"), "utf8").split("\n");
      const preload = `globalThis.WebSocket = class extends WebSocket { constructor(url) {
        if(url !== 'ws://127.0.0.1:${port}/devtools/browser') throw Error('unexpected connection');
        super(${JSON.stringify(`ws://127.0.0.1:${port}${path}`)});
      } };`;
      const h = helper(preload, profile);
      let ram: string;
      try {
        await h.wait(() => true);
        ram = readlinkSync(h.box);
        expect(ram).toStartWith("/dev/shm/herdr-browser-");
        expect(statSync(ram).mode & 0o777).toBe(0o700);
        h.send({ action: "open", data: "https://site.test/page" });
        const first = await h.wait((s) => s.frame > 0 && s.url.endsWith("#shared"));
        expect(readFileSync(join(ram, `${first.frame}.jpg`)).readUInt16BE()).toBe(0xff_d8);
        h.send(
          ...["mousePressed", "mouseReleased"].map((type) => ({
            action: "mouse",
            data: pointer(type, click, size),
          })),
          { action: "key", data: keyEvent(key, false) },
        );
        await h.wait((s) => s.url.endsWith("#j"));
        h.send({ action: "open", data: "https://site.test/leave" });
        await h.wait((s) => s.live && s.url.startsWith("https://outside.test/"));
      } finally {
        await h.close();
      }
      expect(existsSync(ram)).toBe(false);
      const pages = async () => {
        const tabs = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
        assert.ok(Array.isArray(tabs));
        return tabs.flatMap((t: unknown) =>
          isObject(t) && t.type === "page" && typeof t.url === "string" ? [t.url] : [],
        );
      };
      for (let i = 0; i < 80 && (await pages()).length > 1; i++) {
        await Bun.sleep(25);
      }
      expect(await pages()).toEqual(["https://site.test/seed"]);
    } finally {
      chrome.kill();
      await chrome.exited;
      await site.stop(true);
      rmSync(home, { recursive: true, force: true, maxRetries: 3 });
    }
  },
  120_000,
);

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
      fetch(req): Response {
        const path = new URL(req.url).pathname;
        if (path === "/next") {
          loads++;
        }
        if (path === "/animate") {
          return new Response(
            "<style>body{animation:fade 1s infinite alternate}@keyframes fade{to{background:#123}}</style>",
            {
              headers: { "Content-Type": "text/html" },
            },
          );
        }
        return new Response(
          `<body style="height:2000px"><input style="width:180px;height:60px" oninput="location.hash=this.value">
      <img src="${other.url}"><img src="http://localhost:${other.port}/"><script>onscroll=()=>location.hash='scrolled'</script>`,
          { headers: { "Content-Type": "text/html" } },
        );
      },
    });
    const { box, send, wait, close } = helper();
    try {
      const url = server.url.href.replace("127.0.0.1", "localhost");
      expect((await wait(() => true)).frame).toBe(0);
      send({ action: "open", data: url });
      const first = await wait((s) => s.frame > 0 && s.url === url);
      expect(first.size).toEqual(size);
      expect(readFileSync(join(box, `${first.frame}.jpg`)).readUInt16BE()).toBe(0xff_d8);
      send(
        ...["mousePressed", "mouseReleased"].map((type) => ({
          action: "mouse",
          data: pointer(type, click, size),
        })),
        ...[false, true].map((up) => ({ action: "key", data: keyEvent(key, up) })),
      );
      await wait((s) => s.url.endsWith("#j"));
      send({
        action: "mouse",
        data: pointer("mouseWheel", { ...click, touch_phase: "moved", delta: { x: 0, y: -280 } }, size),
      });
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
      const resized = await wait((s) => s.size?.width === 380);
      const jpeg = readFileSync(join(box, `${resized.frame}.jpg`));
      const sof = jpeg.indexOf(Buffer.from([0xff, 0xc0]));
      expect(sof).toBeGreaterThan(0);
      expect(jpeg.readUInt16BE(sof + 7)).toBe(380);
      expect(escaped).toBe(0);
      // Exercise more than a full retention window with real screencast frames.
      send({ action: "open", data: `${url}animate` });
      const animated = await wait((s) => s.frame >= resized.frame + 8 && s.url.endsWith("/animate"));
      expect(existsSync(join(box, `${resized.frame}.jpg`))).toBe(false);
      for (const n of [animated.frame - 1, animated.frame]) {
        expect(readFileSync(join(box, `${n}.jpg`)).readUInt16BE()).toBe(0xff_d8);
      }
      expect(readdirSync(box).filter((name) => name.endsWith(".jpg")).length).toBeLessThanOrEqual(6);
    } finally {
      await server.stop(true);
      await other.stop(true);
      await close();
    }
  },
  120_000,
);

test.if(process.env.HERDR_BROWSER_SMOKE === "1")(
  "web helper follows links, assets, redirects and history without reaching private destinations",
  async () => {
    const requests: Array<string> = [];
    const server = Bun.serve({
      hostname: "127.0.0.1",
      port: 0,
      fetch(req): Response {
        const path = `${req.headers.get("host")}${new URL(req.url).pathname}`;
        requests.push(path);
        if (path === "start.test/") {
          return Response.redirect("http://site.test/entry", 302);
        }
        if (path === "site.test/blocked") {
          return Response.redirect(server.url.href, 302);
        }
        if (path === "assets.test/app.js") {
          return new Response(`onload = () => location.replace('#ready')`, {
            headers: { "Content-Type": "text/javascript" },
          });
        }
        if (path === "site.test/entry") {
          return new Response(
            `<a href="http://next.test/page" style="display:block;height:80px">Next</a>
          <img src="${server.url}private"><img src="http://mixed.test/private">
          <img src="http://alias.test/private"><img src="http://site.test/blocked">
          <script src="http://assets.test/app.js"></script>`,
            { headers: { "Content-Type": "text/html" } },
          );
        }
        return new Response("synthetic");
      },
    });
    // Substitute DNS and TCP only inside the Node child. No real DNS,
    // outbound network, Chrome security override or shipped test bypass.
    const { send, wait, close } = helper(`
      import dns from 'node:dns/promises';
      import net from 'node:net';
      import { syncBuiltinESMExports } from 'node:module';
      const publicIP = '93.184.216.34';
      dns.lookup = async (host) => {
        if (host === 'mixed.test.') return [{address:publicIP}, {address:'169.254.169.254'}];
        if (host === 'alias.test.') return [{address:'127.0.0.1'}];
        return ['start.test.', 'site.test.', 'assets.test.', 'next.test.'].includes(host) ? [{address:publicIP}] : [];
      };
      const connect = net.connect;
      net.connect = ({host,port}) => {
        if (host !== publicIP || port !== 80) process.exit(6);
        return connect({host:'127.0.0.1', port:${server.port}});
      };
      syncBuiltinESMExports();
    `);
    try {
      await wait(() => true);
      send({ action: "open", data: "http://start.test" });
      const entry = "http://site.test/entry#ready";
      await wait((s) => s.frame > 0 && s.url === entry);
      expect(requests).toContain("assets.test/app.js");
      expect(requests).toContain("site.test/blocked");
      // Even if a caller gets the session switch wrong, open must not
      // reclassify this helper or forward URL credentials to a web origin.
      send({ action: "open", data: server.url.href }, { action: "open", data: "http://user@site.test/private" });
      await wait((s) => s.url === entry);
      send(
        ...["mousePressed", "mouseReleased"].map((type) => ({
          action: "mouse",
          data: pointer(type, click, size),
        })),
      );
      await wait((s) => s.url === "http://next.test/page");
      send({ action: "back" });
      await wait((s) => s.url === entry);
      send({ action: "forward" });
      await wait((s) => s.url === "http://next.test/page");
      send({ action: "open", data: "http://site.test/blocked" });
      await wait((s) => !!s.error);
      expect(requests.filter((r) => r.includes("private") || r.startsWith("127."))).toEqual([]);
    } finally {
      await server.stop(true);
      await close();
    }
  },
  120_000,
);

test.if(process.env.HERDR_BROWSER_SMOKE === "1")(
  "a missing preview owner still expires without a final callback",
  async () => {
    const idle = helper();
    await idle.wait(() => true);
    await idle.close(4);
  },
  20_000,
);
