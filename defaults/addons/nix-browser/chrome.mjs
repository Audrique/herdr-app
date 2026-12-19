// Only for an explicit Chrome action. No profile discovery, browser launch,
// tab enumeration, credential access, or saved debugging authorizations.
import { lstatSync, mkdtempSync, readFileSync, statfsSync, symlinkSync, writeFileSync } from "node:fs";
import { isAbsolute, join } from "node:path";

export function chromePolicy(home) {
  const { userDataDir, origins } = JSON.parse(readFileSync(join(home, "browser-chrome.json"), "utf8"));
  if (!isAbsolute(userDataDir) || !Array.isArray(origins) || !origins.length || origins.length > 128)
    throw new Error("Invalid Chrome configuration");
  for (const value of origins) {
    const url = new URL(value);
    if (url.protocol !== "https:" || url.port || url.origin !== value || !/\.[a-z]{2,}$/.test(url.hostname))
      throw new Error("Expected an exact HTTPS origin");
  }
  return { userDataDir, origins: new Set(origins) };
}

// AppAssets follows links, but fs/promises is confined to the app directory.
// Herdr's compare-and-swap writer replaces only pre-existing empty files.
// Never fall back to writing a signed-in frame, URL or input batch to disk.
export function liveMailbox(path, owned) {
  if (statfsSync("/dev/shm").type !== 0x01021994) throw new Error("Expected tmpfs");
  const dir = mkdtempSync("/dev/shm/herdr-browser-");
  owned.push(dir);
  for (const file of ["input", "stop"]) writeFileSync(join(dir, file), "");
  symlinkSync(dir, path);
  owned.unshift(path);
}

export function connectChrome(userDataDir, receive, disconnected) {
  const file = join(userDataDir, "DevToolsActivePort");
  const info = lstatSync(file);
  if (!info.isFile() || info.uid !== process.getuid() || info.size > 256) throw new Error("Invalid Chrome endpoint");
  const match = /^(\d{1,5})\n\/devtools\/browser(?:\/[a-f0-9-]+)?\n?$/.exec(readFileSync(file, "ascii"));
  if (!match || +match[1] < 1024 || +match[1] > 65535) throw new Error("Invalid Chrome endpoint");
  // Chrome's approval-only listener accepts this path. Never send a GUID
  // from a debugging-flag launch, retry a denial, or cache an approval token.
  const socket = new WebSocket(`ws://127.0.0.1:${match[1]}/devtools/browser`);
  socket.onmessage = ({ data }) => {
    if (typeof data !== "string" || data.length > 9 * 1024 * 1024) return disconnected();
    receive(JSON.parse(data));
  };
  socket.onerror = socket.onclose = disconnected;
  return socket;
}
