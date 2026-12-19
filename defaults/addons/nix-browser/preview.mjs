// Local Node helper. Never listen on a socket, discover an existing browser,
// or pass the page URL through a shell. Only this process holds the CDP pipes.
import { spawn } from "node:child_process";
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
import { tmpdir } from "node:os";
import { join } from "node:path";

const [, , home, id] = process.argv;
if (process.platform !== "linux" || Number.parseInt(process.versions.node, 10) < 22 || !/^[0-9a-f]{24}$/.test(id))
  process.exit(2);
process.umask(0o077);
const mailbox = join(home, `.nix-browser-${id}`);
// Only watched assets are evicted from GPUI's cache. Never write into a
// shipped mod (that would reload it and mark the installation as edited).
const frames = join(home, "mods", `nix-browser-frames-${id}`);
const owned = [];
const state = { seq: 0, frame: 0, url: "", error: "" };
let chrome, session, origin, target, main, lastFrame, closing, viewport, recovery;
let heartbeat = Date.now();
const pending = new Map();
const acks = [];
let nextId = 0;

function publish() {
  if (closing) return;
  writeFileSync(join(mailbox, "next"), JSON.stringify(state));
  renameSync(join(mailbox, "next"), join(mailbox, "state"));
}

function stop(code) {
  if (closing) return;
  closing = true;
  process.exitCode = code;
  if (!chrome?.pid || chrome.exitCode !== null || chrome.signalCode !== null) return process.exit(code);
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
for (const signal of ["SIGTERM", "SIGINT", "SIGHUP"]) process.on(signal, () => stop(0));
process.on("uncaughtException", () => stop(3));
// Shorter than herdr.exec's hard 10-minute deadline. A lost View needs no
// final callback: it stops renewing the lease, including during startup.
setTimeout(() => stop(4), 540000);
setInterval(() => {
  if (existsSync(join(mailbox, "stop"))) stop(0);
  else if (Date.now() - heartbeat > 5000) stop(4);
}, 100);

function call(method, params = {}, sessionId = session) {
  return new Promise((resolve, reject) => {
    if (closing || pending.size >= 256) return reject(new Error("Preview unavailable"));
    const id = ++nextId;
    pending.set(id, { resolve, reject });
    chrome.stdio[3].write(`${JSON.stringify({ id, method, params, sessionId: sessionId ?? undefined })}\0`);
  });
}

function allowed(value) {
  try {
    const url = new URL(value);
    return url.origin === origin && /^https?:$/.test(url.protocol) && !url.username && !url.password;
  } catch {
    return false;
  }
}

function committed(value) {
  const url = new URL(value);
  const port = url.port || (url.protocol === "https:" ? 443 : 80);
  return `${url.protocol}//${url.hostname}:${port}${url.pathname}${url.search}${url.hash}`.slice(0, 4096);
}

function event({ method, params: p, sessionId }) {
  if (method === "Target.targetCreated" && p.targetInfo.type === "page" && p.targetInfo.targetId !== target)
    return call("Target.closeTarget", { targetId: p.targetInfo.targetId }, null);
  if (sessionId !== session) return;
  if (method === "Inspector.targetCrashed" || method === "Inspector.detached") return stop(3);
  if (method === "Fetch.authRequired")
    return call("Fetch.continueWithAuth", {
      requestId: p.requestId,
      authChallengeResponse: { response: "CancelAuth" },
    });
  if (method === "Fetch.requestPaused") {
    const requestId = p.requestId;
    if (allowed(p.request.url)) return call("Fetch.continueRequest", { requestId });
    if (p.resourceType === "Document") {
      state.error = "Only this preview origin is allowed.";
      publish();
    }
    return call("Fetch.failRequest", { requestId, errorReason: "BlockedByClient" });
  }
  if (method === "Page.javascriptDialogOpening") return call("Page.handleJavaScriptDialog", { accept: false });
  if (method === "Page.frameNavigated" && !p.frame.parentId) {
    main = p.frame.id;
    if (p.frame.unreachableUrl) state.error = "Cannot load this page. Check the local server.";
    else if (allowed(p.frame.url)) {
      state.url = committed(p.frame.url + (p.frame.urlFragment ?? ""));
      state.error = "";
    } else if (p.frame.url !== "about:blank") return stop(3);
    publish();
  }
  if (method === "Page.navigatedWithinDocument" && p.frameId === main && allowed(p.url)) {
    state.url = committed(p.url);
    publish();
  }
  if (method === "Page.loadEventFired") recoverFrame();
  if (method === "Page.screencastFrame") {
    // Limit both Chrome's in-flight frames and GPUI asset churn. Only
    // publish the newest frame; retire stale sizes after a resize.
    lastFrame = p;
    if (acks.push(p.sessionId) === 1)
      setTimeout(() => {
        if (closing) return;
        const { metadata, data } = lastFrame;
        lastFrame = null;
        if (metadata.deviceWidth === viewport.width && metadata.deviceHeight === viewport.height) paint(data);
        for (const sessionId of acks.splice(0)) call("Page.screencastFrameAck", { sessionId }).catch(() => stop(3));
      }, 75);
  }
}

function paint(data) {
  if (closing || (!state.url && !state.error)) return;
  if (data.length > 6 * 1024 * 1024) return stop(3);
  clearTimeout(recovery);
  const path = join(frames, `${++state.frame % 6}.jpg`);
  writeFileSync(join(mailbox, "frame"), Buffer.from(data, "base64"));
  renameSync(join(mailbox, "frame"), path);
  state.size = viewport;
  publish();
}

// A resize during navigation can drop the final screencast frame. Repair
// that single still frame without polling idle pages for screenshots.
function recoverFrame() {
  clearTimeout(recovery);
  const size = viewport;
  recovery = setTimeout(async () => {
    if (closing) return;
    const frame = state.frame;
    const { data } = await call("Page.captureScreenshot", { format: "jpeg", quality: 78 });
    if (size === viewport && frame === state.frame) paint(data);
  }, 250);
}

function readPipe(stream) {
  let buffer = "";
  stream.setEncoding("utf8");
  stream.on("data", (chunk) => {
    buffer += chunk;
    if (buffer.length > 9 * 1024 * 1024) return stop(3);
    for (let at = buffer.indexOf("\0"); at >= 0 && !closing; at = buffer.indexOf("\0")) {
      const message = JSON.parse(buffer.slice(0, at));
      buffer = buffer.slice(at + 1);
      if (!message.id) {
        event(message)?.catch(() => stop(3));
        continue;
      }
      const request = pending.get(message.id);
      pending.delete(message.id);
      if (message.error) request.reject(new Error("Chromium refused the request"));
      else request.resolve(message.result);
    }
  });
}

async function resize({ width, height }) {
  if (!(width > 0 && width <= 1280 && height > 0 && height <= 1440)) return stop(3);
  viewport = { width, height };
  await call("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 1, mobile: false });
  recoverFrame();
}

async function start(value, size) {
  const url = new URL(value);
  if (
    !/^https?:$/.test(url.protocol) ||
    !["localhost", "127.0.0.1", "[::1]"].includes(url.hostname) ||
    url.username ||
    url.password
  )
    return stop(3);
  origin = url.origin;
  const temp = mkdtempSync(join(tmpdir(), "herdr-preview-"));
  owned.push(temp);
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
    // Remove Chrome's implicit bypass of *all* loopback ports. Fetch also
    // rejects cross-origin requests, including redirects, at the page level.
    "--proxy-server=http://blocked.invalid:9",
    `--proxy-bypass-list=<-loopback>;${url.hostname}:${url.port || (url.protocol === "https:" ? 443 : 80)}`,
    `--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE ${url.hostname}`,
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
  });
  chrome.on("error", (e) => stop(e.code === "ENOENT" ? 2 : 3));
  chrome.on("exit", () => process.exit(closing ? process.exitCode : 3));
  if (!chrome.pid) return stop(2);
  readPipe(chrome.stdio[4]);
  const { targetInfos } = await call("Target.getTargets");
  target = targetInfos.find((t) => t.type === "page" && t.url === "about:blank").targetId;
  await call("Browser.setDownloadBehavior", { behavior: "deny" });
  await call("Target.setDiscoverTargets", { discover: true });
  session = (await call("Target.attachToTarget", { targetId: target, flatten: true })).sessionId;
  await call("Page.enable");
  await call("Page.setInterceptFileChooserDialog", { enabled: true });
  await call("Network.setBypassServiceWorker", { bypass: true });
  await call("Fetch.enable", { handleAuthRequests: true });
  await resize(size);
  await call("Page.startScreencast", { format: "jpeg", quality: 78 });
}

async function dispatch({ action, data }) {
  if (action === "open" && allowed(data)) {
    state.error = "";
    await call("Page.navigate", { url: data });
  } else if (action === "back" || action === "forward") {
    const { entries, currentIndex } = await call("Page.getNavigationHistory");
    const entry = entries[currentIndex + (action === "back" ? -1 : 1)];
    if (entry && allowed(entry.url)) await call("Page.navigateToHistoryEntry", { entryId: entry.id });
  } else if (action === "reload") await call("Page.reload");
  else if (action === "mouse") await call("Input.dispatchMouseEvent", data);
  else if (action === "key") await call("Input.dispatchKeyEvent", data);
  else if (action === "resize") await resize(data);
}

// One outstanding batch. A partial write has no newline and is retried.
// Acks keep clicks and keystrokes ordered, without an open control port.
async function poll() {
  if (closing || !existsSync(join(mailbox, "input"))) return;
  const input = readFileSync(join(mailbox, "input"), "utf8");
  if (!input.endsWith("\n")) return;
  const batch = JSON.parse(input);
  if (batch.seq !== state.seq + 1 || batch.events.length > 128) return stop(3);
  unlinkSync(join(mailbox, "input"));
  heartbeat = Date.now();
  if (!chrome) await start(batch.events[0].data, batch.size);
  for (const e of batch.events) await dispatch(e);
  state.seq = batch.seq;
  publish();
}

for (const dir of [mailbox, frames]) {
  mkdirSync(dir);
  owned.push(dir);
}
publish();
while (!closing) {
  await new Promise((resolve) => setTimeout(resolve, 20));
  await poll();
}
