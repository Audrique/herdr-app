// Local previews always use pipes and a fresh profile. Only a web session
// with Herdr's explicit opt-in can request a live Chrome connection.
import { connectChrome, liveMailbox, useChrome } from "./chrome.mjs";
import type { AddressInfo, Socket } from "node:net";
import type { Readable, Writable } from "node:stream";
import { spawn } from "node:child_process";
import type { ChildProcess } from "node:child_process";
import { lookup } from "node:dns/promises";
import { once } from "node:events";
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  renameSync,
  rmSync,
  unlinkSync,
  writeFileSync,
} from "node:fs";
import { BlockList, connect, createServer, isIPv4 } from "node:net";
import { networkInterfaces, tmpdir } from "node:os";
import { join } from "node:path";

interface Size {
  width: number;
  height: number;
}
interface PreviewState {
  live: boolean;
  seq: number;
  frame: number;
  url: string;
  error: string;
  size?: Size;
}
type Input =
  | { action: "open"; data: string }
  | { action: "back" | "forward" | "reload"; data?: never }
  | { action: "resize"; data: Size }
  | { action: "mouse" | "key"; data: object };
interface Batch {
  seq: number;
  events: Array<Input>;
  size: Size;
}

// Only the CDP fields consumed by this helper. The child pipes and the
// approved socket use the same event and response formats.
interface Results {
  "Target.createBrowserContext": { browserContextId: string };
  "Target.createTarget": { targetId: string };
  "Target.attachToTarget": { sessionId: string };
  "Page.captureScreenshot": { data: string };
  "Page.getNavigationHistory": { entries: Array<{ id: number; url: string }>; currentIndex: number };
}
interface Frame {
  data: string;
  metadata: { deviceWidth: number; deviceHeight: number };
  sessionId: number;
}
interface Events {
  "Target.detachedFromTarget": { sessionId: string };
  "Target.targetCreated": { targetInfo: { type: string; targetId: string } };
  "Inspector.targetCrashed": unknown;
  "Inspector.detached": unknown;
  "Fetch.authRequired": { requestId: string };
  "Fetch.requestPaused": { requestId: string; request: { url: string }; resourceType: string; frameId: string };
  "Page.javascriptDialogOpening": unknown;
  "Page.frameNavigated": {
    frame: { id: string; parentId?: string; url: string; urlFragment?: string; unreachableUrl?: string };
  };
  "Page.navigatedWithinDocument": { frameId: string; url: string };
  "Page.loadEventFired": unknown;
  "Page.screencastFrame": Frame;
}
type BrowserEvent = {
  [M in keyof Events]: { method: M; params: Events[M]; sessionId?: string; id?: never };
}[keyof Events];
type Reply = { id: number; error?: { code: number; message: string }; result?: unknown };
type Chrome = ChildProcess & { stdio: [null, null, null, Writable, Readable] };

const [, , home, id, mode] = process.argv;
if (process.platform !== "linux" || Number.parseInt(process.versions.node, 10) < 22 || !/^[0-9a-f]{24}$/.test(id)) {
  process.exit(2);
}
process.umask(0o077);
const mailbox = join(home, `.nix-browser-${id}`);
const owned: Array<string> = [];
let live: boolean;
try {
  live = mode === "web" && useChrome(home);
} catch {
  process.exit(6);
}
const state: PreviewState = { live, seq: 0, frame: 0, url: "", error: "" };
let chrome: Chrome,
  session: string | undefined,
  origin: string | undefined,
  target: string,
  main: string | undefined,
  lastFrame: Frame | null,
  closing: boolean | undefined,
  viewport: Size,
  recovery: NodeJS.Timeout;
let socket: WebSocket, creating: Promise<Results["Target.createTarget"]> | undefined, connecting: boolean | undefined;
let opening: Array<Input> | undefined;
let heartbeat = Date.now();
const pending = new Map<number, { resolve: (result: unknown) => void; reject: (error: Error) => void }>();
const inactivePage = new Error("Page is changing");
const acks: Array<number> = [];
let nextId = 0;

function publish() {
  if (closing) {
    return;
  }
  writeFileSync(join(mailbox, "next"), JSON.stringify(state));
  renameSync(join(mailbox, "next"), join(mailbox, "state"));
}

function stop(code: number) {
  if (closing) {
    return;
  }
  closing = true;
  process.exitCode = code;
  if (live) {
    // Never close Chrome or another tab. If stopped during creation, wait
    // briefly for our own ID. A lost connection cannot be safely resumed.
    if (!creating || socket.readyState !== WebSocket.OPEN) {
      return process.exit(code);
    }
    setTimeout(() => process.exit(code), 1500);
    return creating
      .then(({ targetId }) => call("Target.closeTarget", { targetId }, null))
      .catch(() => {})
      .finally(() => process.exit(code));
  }
  if (!chrome?.pid || chrome.exitCode !== null || chrome.signalCode !== null) {
    return process.exit(code);
  }
  // Closing the debugging pipe also terminates Chrome if the helper dies.
  chrome.stdio[3].end();
  setTimeout(() => chrome.kill("SIGTERM"), 300).unref();
  setTimeout(() => chrome.kill("SIGKILL"), 1200).unref();
}

process.on("exit", () => {
  for (const dir of owned) {
    try {
      rmSync(dir, { recursive: true, force: true, maxRetries: 3 });
    } catch {
      /* Never sweep another session. */
    }
  }
});
for (const signal of ["SIGTERM", "SIGINT", "SIGHUP"]) {
  process.on(signal, () => stop(0));
}
process.on("uncaughtException", () => stop(3));
// Shorter than herdr.exec's hard 10-minute deadline. A lost View needs no
// final callback: it stops renewing the lease, including during startup.
setTimeout(() => stop(4), 540_000);
setInterval(() => {
  if (closing) {
    return;
  }
  const file = join(mailbox, "stop");
  if (live ? readFileSync(file, "utf8") : existsSync(file)) {
    stop(0);
  } else if (Date.now() - heartbeat > 5000) {
    stop(4);
  }
}, 100);

function call<M extends keyof Results>(method: M, params?: object, sessionId?: string | null): Promise<Results[M]>;
function call(method: string, params?: object, sessionId?: string | null): Promise<unknown>;
function call(method: string, params: object = {}, sessionId: string | null | undefined = session) {
  return new Promise((resolve, reject) => {
    if (method !== "Target.closeTarget" && (closing || pending.size >= 256)) {
      return reject(new Error("Preview unavailable"));
    }
    const id = ++nextId;
    pending.set(id, { resolve, reject });
    const message = JSON.stringify({ id, method, params, sessionId: sessionId ?? undefined });
    if (live) {
      socket.send(message);
    } else {
      chrome.stdio[3].write(`${message}\0`);
    }
  });
}

function webHost(host: string) {
  return (
    host.length <= 253 &&
    /\.[a-z]{2,}$/.test(host) &&
    !/\.(localhost|local|internal|home\.arpa)$/.test(host) &&
    host.split(".").every((label) => /^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$/.test(label))
  );
}

function allowed(value: string) {
  try {
    const url = new URL(value);
    if (!/^https?:\/\/[^/?#@\\]+(?:[/?#]|$)/i.test(value) || url.username || url.password) {
      return false;
    }
    if (live) {
      return url.protocol === "https:" && webHost(url.hostname) && !url.port;
    }
    if (origin) {
      return url.origin === origin;
    }
    return webHost(url.hostname) && (!url.port || url.port === "80" || url.port === "443");
  } catch {
    return false;
  }
}

// A URL allowlist or DNS preflight at Fetch.requestPaused is insufficient:
// Chrome could resolve again, and workers, subframes and sockets can bypass
// page interception. Resolve at the proxy, reject mixed answers and connect
// to the checked numeric address. IPv4 only; no fallback to direct routing.
const reserved = new BlockList();
for (const range of [
  "0.0.0.0/8",
  "10.0.0.0/8",
  "100.64.0.0/10",
  "127.0.0.0/8",
  "169.254.0.0/16",
  "172.16.0.0/12",
  "192.0.0.0/24",
  "192.0.2.0/24",
  "192.88.99.0/24",
  "192.168.0.0/16",
  "198.18.0.0/15",
  "198.51.100.0/24",
  "203.0.113.0/24",
  "224.0.0.0/3",
]) {
  const [ip, bits] = range.split("/");
  reserved.addSubnet(ip, Number(bits));
}

// Don't provide a general proxy to other local processes or to Chrome's
// own speculative/background traffic. Only unlock endpoints seen at Fetch.
const routes = new Set<string>();
function endpoint(url: URL) {
  return `${url.hostname}:${url.port || (url.protocol === "https:" ? 443 : 80)}`;
}

async function tunnel(client: Socket, host: string, port: number) {
  if (!routes.has(`${host}:${port}`)) {
    return client.destroy();
  }
  // Absolute DNS names only: never apply the machine's private search list.
  const answers = await lookup(`${host}.`, { family: 4, all: true });
  const local = Object.values(networkInterfaces()).flat();
  if (
    !answers.length ||
    answers.some(
      ({ address }) => !isIPv4(address) || reserved.check(address) || local.some((nic) => nic!.address === address),
    )
  ) {
    return client.destroy();
  }
  if (client.destroyed) {
    return;
  }
  const remote = connect({ host: answers[0].address, port });
  client.on("close", () => remote.destroy());
  remote.on("error", () => client.destroy());
  remote.on("connect", () => {
    client.setTimeout(0);
    client.write(Buffer.from([5, 0, 0, 1, 0, 0, 0, 0, 0, 0]));
    client.pipe(remote).pipe(client);
  });
}

// Only Chrome's SOCKS5 handshake: no auth, CONNECT by name, no UDP or
// binding. The ephemeral loopback listener cannot read or control CDP.
async function webProxy() {
  const server = createServer((client) => {
    client.on("error", () => client.destroy());
    client.setTimeout(15_000, () => client.destroy());
    let greeting = true;
    let bytes = Buffer.alloc(0);
    client.on("data", function handshake(chunk) {
      bytes = Buffer.concat([bytes, chunk]);
      if (greeting) {
        if (bytes.length < 3) {
          return;
        }
        if (!bytes.equals(Buffer.from([5, 1, 0]))) {
          return client.destroy();
        }
        greeting = false;
        bytes = Buffer.alloc(0);
        client.write(Buffer.from([5, 0]));
        return;
      }
      if (bytes.length < 5 || bytes.length < 7 + bytes[4]) {
        return;
      }
      if (bytes.length !== 7 + bytes[4] || !bytes.subarray(0, 4).equals(Buffer.from([5, 1, 0, 3]))) {
        return client.destroy();
      }
      client.pause();
      client.off("data", handshake);
      const end = bytes.length - 2;
      tunnel(client, bytes.toString("latin1", 5, end), bytes.readUInt16BE(end)).catch(() => client.destroy());
    });
  });
  server.maxConnections = 128;
  await once(server.listen(0, "127.0.0.1"), "listening");
  return `127.0.0.1:${(server.address() as AddressInfo).port}`;
}

function committed(value: string) {
  const url = new URL(value);
  if (!origin) {
    return url.href.slice(0, 4096);
  }
  return `${url.protocol}//${endpoint(url)}${url.pathname}${url.search}${url.hash}`.slice(0, 4096);
}

function event({ method, params: p, sessionId }: BrowserEvent) {
  if (live) {
    if (method === "Target.detachedFromTarget" && session && p.sessionId === session) {
      return stop(5);
    }
    if (!session) {
      return;
    }
  } else if (method === "Target.targetCreated" && p.targetInfo.type === "page" && p.targetInfo.targetId !== target) {
    return call("Target.closeTarget", { targetId: p.targetInfo.targetId }, null);
  }
  if (sessionId !== session) {
    return;
  }
  if (method === "Inspector.targetCrashed" || method === "Inspector.detached") {
    return stop(3);
  }
  if (!live && method === "Fetch.authRequired") {
    return call("Fetch.continueWithAuth", {
      requestId: p.requestId,
      authChallengeResponse: { response: "CancelAuth" },
    });
  }
  if (!live && method === "Fetch.requestPaused") {
    const requestId = p.requestId;
    if (allowed(p.request.url)) {
      if (!origin && routes.size < 1024) {
        routes.add(endpoint(new URL(p.request.url)));
      }
      return call("Fetch.continueRequest", { requestId });
    }
    if (p.resourceType === "Document" && p.frameId === main) {
      state.error = origin ? "Only this preview origin is allowed." : "Only public web addresses are allowed.";
      publish();
    }
    return call("Fetch.failRequest", { requestId, errorReason: "BlockedByClient" });
  }
  if (method === "Page.javascriptDialogOpening" && !live) {
    return call("Page.handleJavaScriptDialog", { accept: false });
  }
  if (method === "Page.frameNavigated" && !p.frame.parentId) {
    main = p.frame.id;
    if (live && !allowed(p.frame.url) && (state.url || p.frame.url !== "about:blank")) {
      return stop(7);
    }
    if (p.frame.unreachableUrl) {
      state.error = origin ? "Cannot load this page. Check the local server." : "Cannot load this public web page.";
    } else if (allowed(p.frame.url)) {
      state.url = committed(p.frame.url + (p.frame.urlFragment ?? ""));
      state.error = "";
    } else if (state.url || p.frame.url !== "about:blank") {
      return stop(3);
    }
    publish();
  }
  if (method === "Page.navigatedWithinDocument" && p.frameId === main) {
    if (!allowed(p.url)) {
      return live ? stop(7) : undefined;
    }
    state.url = committed(p.url);
    publish();
  }
  if (method === "Page.loadEventFired") {
    recoverFrame();
  }
  if (method === "Page.screencastFrame") {
    // Limit both Chrome's in-flight frames and GPUI asset churn. Only
    // publish the newest frame; retire stale sizes after a resize.
    lastFrame = p;
    if (acks.push(p.sessionId) === 1) {
      setTimeout(() => {
        if (closing) {
          return;
        }
        const { metadata, data } = lastFrame!;
        lastFrame = null;
        if (metadata.deviceWidth === viewport.width && metadata.deviceHeight === viewport.height) {
          paint(data);
        }
        for (const sessionId of acks.splice(0)) {
          call("Page.screencastFrameAck", { sessionId }).catch(() => stop(3));
        }
      }, 75);
    }
  }
}

function paint(data: string) {
  if (closing || (!state.url && !state.error)) {
    return;
  }
  if (data.length > 6 * 1024 * 1024) {
    return stop(3);
  }
  clearTimeout(recovery);
  // GPUI caches by path. Reusing slots can show old pixels until the mods
  // watcher evicts both visible layers together. Use immutable mailbox paths
  // and let GPUI's bounded image cache retire idle frames.
  const frame = ++state.frame;
  writeFileSync(join(mailbox, "frame"), Buffer.from(data, "base64"));
  if (frame > 6) {
    unlinkSync(join(mailbox, `${frame - 6}.jpg`));
  }
  renameSync(join(mailbox, "frame"), join(mailbox, `${frame}.jpg`));
  state.size = viewport;
  publish();
}

// A resize during navigation can drop the final screencast frame. Repair
// that single still frame without polling idle pages for screenshots.
function recoverFrame() {
  clearTimeout(recovery);
  const size = viewport;
  recovery = setTimeout(async () => {
    if (closing) {
      return;
    }
    const frame = state.frame;
    const image = await call("Page.captureScreenshot", { format: "jpeg", quality: 78 }).catch((error) => {
      // A renderer swap can invalidate this still. The next screencast
      // frame or loadEventFired will paint the new page.
      if (error !== inactivePage) {
        stop(3);
      }
    });
    if (image && size === viewport && frame === state.frame) {
      paint(image.data);
    }
  }, 250);
}

function receive(message: BrowserEvent | Reply) {
  if (!message.id) {
    if (!closing) {
      event(message as BrowserEvent)?.catch(() => stop(3));
    }
    return;
  }
  const request = pending.get(message.id)!;
  pending.delete(message.id);
  if (message.error?.code === -32_000 && message.error.message === "Not attached to an active page") {
    request.reject(inactivePage);
  } else if (message.error) {
    request.reject(new Error("Chromium refused the request"));
  } else {
    request.resolve(message.result);
  }
}

function readPipe(stream: Readable) {
  let buffer = "";
  stream.setEncoding("utf8");
  stream.on("data", (chunk) => {
    buffer += chunk;
    if (buffer.length > 9 * 1024 * 1024) {
      return stop(3);
    }
    for (let at = buffer.indexOf("\0"); at >= 0 && !closing; at = buffer.indexOf("\0")) {
      const message = JSON.parse(buffer.slice(0, at));
      buffer = buffer.slice(at + 1);
      receive(message);
    }
  });
}

async function resize({ width, height }: Size) {
  if (!(width > 0 && width <= 1280 && height > 0 && height <= 1440)) {
    return stop(3);
  }
  viewport = { width, height };
  await call("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 1, mobile: false });
  recoverFrame();
}

async function startLive(value: string, size: Size) {
  if (!allowed(value)) {
    return stop(7);
  }
  const deadline = setTimeout(() => stop(5), 45_000);
  socket = connectChrome(receive, () => stop(5));
  await once(socket, "open");
  if (closing || readFileSync(join(mailbox, "stop"), "utf8")) {
    return stop(0);
  }
  // Use only the default context of the approved browser, never attach
  // to a pre-existing page. A separate window keeps the page renderable.
  creating = call("Target.createTarget", { url: "about:blank", newWindow: true, background: true });
  target = (await creating).targetId;
  if (closing) {
    return;
  }
  await attach(size);
  clearTimeout(deadline);
  await dispatch({ action: "open", data: value });
  connecting = false;
}

async function start(value: string, size: Size) {
  const url = new URL(value);
  if (/^https?:\/\/(localhost|127\.0\.0\.1|\[::1\]):[1-9]\d{0,4}([/?#]|$)/i.test(value)) {
    origin = url.origin;
  }
  if (!allowed(value)) {
    return stop(3);
  }
  const temp = mkdtempSync(join(tmpdir(), "herdr-preview-"));
  owned.push(temp);
  const proxy = origin ? null : await webProxy();
  if (closing) {
    return;
  }
  const args = [
    "--headless=new",
    "--remote-debugging-pipe",
    `--user-data-dir=${join(temp, "profile")}`,
    "--incognito",
    "--no-first-run",
    "--no-default-browser-check",
    "--disable-extensions",
    "--disable-sync",
    "--disable-background-networking",
    "--disable-component-update",
    "--disable-default-apps",
    "--disable-breakpad",
    "--disable-gpu",
    "--mute-audio",
    "--no-pings",
    "--force-webrtc-ip-handling-policy=disable_non_proxied_udp",
    "--disable-quic",
    // No browser-wide egress (including background Chrome services).
    // Only the disposable page context below gets a working route.
    "--proxy-server=http://blocked.invalid:9",
    "--proxy-bypass-list=<-loopback>",
    `--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE ${proxy ? "127.0.0.1" : url.hostname}`,
    "about:blank",
  ];
  chrome = spawn("google-chrome", args, {
    cwd: temp,
    // A long TMPDIR can overflow Chrome's Unix socket path. cwd is our fresh profile parent.
    env: {
      PATH: process.env.PATH,
      HOME: temp,
      TMPDIR: temp.length > 48 ? "/proc/self/cwd" : temp,
      XDG_RUNTIME_DIR: temp,
      LANG: "C.UTF-8",
      FONTCONFIG_FILE: "/etc/fonts/fonts.conf",
    },
    stdio: ["ignore", "ignore", "ignore", "pipe", "pipe"],
  }) as Chrome;
  chrome.on("error", (e: NodeJS.ErrnoException) => stop(e.code === "ENOENT" ? 2 : 3));
  chrome.on("exit", () => process.exit(closing ? process.exitCode : 3));
  if (!chrome.pid) {
    return stop(2);
  }
  readPipe(chrome.stdio[4]);
  // Remove Chrome's implicit bypass of *all* loopback ports in both
  // modes. Local previews get exactly one exception and no web proxy.
  const { browserContextId } = await call("Target.createBrowserContext", {
    disposeOnDetach: true,
    proxyServer: proxy ? `socks5://${proxy}` : "http://blocked.invalid:9",
    proxyBypassList: proxy ? "<-loopback>" : `<-loopback>;${endpoint(url)}`,
  });
  await call("Browser.setDownloadBehavior", { browserContextId, behavior: "deny" });
  await call("Browser.grantPermissions", { browserContextId, permissions: [] });
  target = (await call("Target.createTarget", { browserContextId, url: "about:blank" })).targetId;
  await call("Target.setDiscoverTargets", { discover: true });
  await attach(size);
}

async function attach(size: Size) {
  session = (await call("Target.attachToTarget", { targetId: target, flatten: true })).sessionId;
  await call("Page.enable");
  await call("Page.setInterceptFileChooserDialog", { enabled: true });
  if (!live) {
    await call("Network.setBypassServiceWorker", { bypass: true });
    await call("Fetch.enable", { handleAuthRequests: true });
  }
  await resize(size);
  await call("Page.startScreencast", { format: "jpeg", quality: 78 });
}

// Chrome can publish frameNavigated before the new renderer can answer a
// history query. Retry only that read, never the navigation or a connection.
async function navigationHistory() {
  for (let delay = 25; ; delay *= 2) {
    try {
      return await call("Page.getNavigationHistory");
    } catch (error) {
      if (closing || error !== inactivePage || delay > 400) {
        throw error;
      }
      await new Promise((resolve) => setTimeout(resolve, delay));
    }
  }
}

async function dispatch({ action, data }: Input) {
  if (action === "open") {
    if (!allowed(data)) {
      return live ? stop(7) : undefined;
    }
    state.error = "";
    // A slow origin must not block lease renewals or the next navigation.
    call("Page.navigate", { url: data }).catch(() => stop(3));
  } else if (action === "back" || action === "forward") {
    const { entries, currentIndex } = await navigationHistory();
    const entry = entries[currentIndex + (action === "back" ? -1 : 1)];
    if (entry && allowed(entry.url)) {
      await call("Page.navigateToHistoryEntry", { entryId: entry.id });
    }
  } else if (action === "reload") {
    await call("Page.reload");
  } else if (action === "mouse") {
    await call("Input.dispatchMouseEvent", data);
  } else if (action === "key") {
    await call("Input.dispatchKeyEvent", data);
  } else if (action === "resize") {
    await resize(data);
  }
}

// A cold Chrome launch can outlast the five-second owner lease. Keep polling
// for renewals and stop requests while opening, with one bounded input queue.
// Drain in batch order before switching to ordinary synchronous dispatch.
async function openDisposable(url: string, size: Size, events: Array<Input>) {
  const deadline = setTimeout(() => stop(3), 45_000);
  await start(url, size);
  while (events.length && !closing) {
    await dispatch(events.shift()!);
  }
  clearTimeout(deadline);
  opening = undefined;
  publish();
}

// One outstanding batch. A partial write has no newline and is retried.
// Acks keep clicks and keystrokes ordered, without an open control port.
async function poll() {
  if (closing || !existsSync(join(mailbox, "input"))) {
    return;
  }
  const input = readFileSync(join(mailbox, "input"), "utf8");
  if (!input.endsWith("\n")) {
    return;
  }
  const batch: Batch = JSON.parse(input);
  if (batch.seq !== state.seq + 1 || batch.events.length > 128) {
    return stop(3);
  }
  if (live) {
    writeFileSync(join(mailbox, "input"), "");
  } else {
    unlinkSync(join(mailbox, "input"));
  }
  heartbeat = Date.now();
  if (live && !socket) {
    // Keep acknowledging the View's lease while Chrome asks permission.
    const first = batch.events[0];
    if (first?.action !== "open") {
      return stop(7);
    }
    connecting = true;
    startLive(first.data, batch.size).catch(() => stop(5));
  } else if (opening) {
    if (opening.length + batch.events.length > 128) {
      return stop(3);
    }
    opening.push(...batch.events);
  } else if (!live && !chrome) {
    const first = batch.events[0];
    if (first?.action !== "open") {
      return stop(3);
    }
    opening = batch.events;
    openDisposable(first.data, batch.size, opening).catch(() => stop(3));
  } else if (!connecting) {
    for (const e of batch.events) {
      await dispatch(e);
    }
  }
  state.seq = batch.seq;
  publish();
}

if (live) {
  try {
    liveMailbox(mailbox, owned);
  } catch {
    process.exit(6);
  }
} else {
  mkdirSync(mailbox);
  owned.push(mailbox);
}
publish();
while (!closing) {
  await new Promise((resolve) => setTimeout(resolve, 20));
  await poll();
}
