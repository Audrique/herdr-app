// Only for an opted-in web session. No profile scanning, browser launch,
// tab enumeration, credential access, or saved debugging authorizations.
import { lstatSync, mkdtempSync, readFileSync, statfsSync, symlinkSync } from "node:fs";
import { isAbsolute, join } from "node:path";
import { isObject } from "./protocol.mjs";

// Read once per new web session, never while rendering or on each frame.
// A settings edit must not switch the profile underneath an active page.
export function chromeEnabled(home: string) {
  try {
    const settings: unknown = JSON.parse(readFileSync(join(home, "settings.json"), "utf8"));
    if (!isObject(settings)) {
      throw new Error("Invalid browser settings");
    }
    return settings.browser_use_chrome === true;
  } catch (error) {
    if (error && typeof error === "object" && "code" in error && error.code === "ENOENT") {
      return false;
    }
    throw error;
  }
}

// Never fall back to writing a signed-in frame, URL or input batch to disk.
export function liveMailbox(path: string, owned: Array<string>) {
  if (statfsSync("/dev/shm").type !== 0x01_02_19_94) {
    throw new Error("Expected tmpfs");
  }
  const dir = mkdtempSync("/dev/shm/herdr-browser-");
  owned.push(dir);
  symlinkSync(dir, path);
  owned.unshift(path);
}

export function connectChrome(receive: (message: string) => void, disconnected: () => void) {
  const userDataDir = process.env.CHROME_USER_DATA_DIR;
  if (!userDataDir || !isAbsolute(userDataDir)) {
    throw new Error("Invalid Chrome data directory");
  }
  const file = join(userDataDir, "DevToolsActivePort");
  const info = lstatSync(file);
  if (!info.isFile() || info.uid !== process.getuid?.() || info.size > 256) {
    throw new Error("Invalid Chrome endpoint");
  }
  const match = /^(\d{1,5})\n\/devtools\/browser(?:\/[a-f0-9-]+)?\n?$/.exec(readFileSync(file, "ascii"));
  if (!match || +match[1] < 1024 || +match[1] > 65_535) {
    throw new Error("Invalid Chrome endpoint");
  }
  // Chrome's approval-only listener accepts this path. Never send a GUID
  // from a debugging-flag launch, retry a denial, or cache an approval token.
  const socket = new WebSocket(`ws://127.0.0.1:${match[1]}/devtools/browser`);
  socket.onmessage = ({ data }) => {
    if (typeof data !== "string" || data.length > 9 * 1024 * 1024) {
      return disconnected();
    }
    receive(data);
  };
  socket.onerror = socket.onclose = disconnected;
  return socket;
}
