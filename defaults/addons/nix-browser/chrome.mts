// Only for an opted-in web session. No profile scanning, browser launch,
// tab enumeration, credential access, or saved debugging authorizations.
import { lstatSync, mkdtempSync, readFileSync, statfsSync, symlinkSync, writeFileSync } from "node:fs";
import { isAbsolute, join } from "node:path";

// Read once per new web session, never while rendering or on each frame.
// A settings edit must not switch the profile underneath an active page.
export function useChrome(home: string) {
  try {
    return JSON.parse(readFileSync(join(home, "settings.json"), "utf8")).browser_use_chrome === true;
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === "ENOENT") {
      return false;
    }
    throw error;
  }
}

// AppAssets follows links, but fs/promises is confined to the app directory.
// Herdr's compare-and-swap writer replaces only pre-existing empty files.
// Never fall back to writing a signed-in frame, URL or input batch to disk.
export function liveMailbox(path: string, owned: Array<string>) {
  if (statfsSync("/dev/shm").type !== 0x01_02_19_94) {
    throw new Error("Expected tmpfs");
  }
  const dir = mkdtempSync("/dev/shm/herdr-browser-");
  owned.push(dir);
  for (const file of ["input", "stop"]) {
    writeFileSync(join(dir, file), "");
  }
  symlinkSync(dir, path);
  owned.unshift(path);
}

export function connectChrome<Message>(receive: (message: Message) => void, disconnected: () => void) {
  const userDataDir = process.env.CHROME_USER_DATA_DIR!;
  if (!isAbsolute(userDataDir)) {
    throw new Error("Invalid Chrome data directory");
  }
  const file = join(userDataDir, "DevToolsActivePort");
  const info = lstatSync(file);
  if (!info.isFile() || info.uid !== process.getuid!() || info.size > 256) {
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
    receive(JSON.parse(data));
  };
  socket.onerror = socket.onclose = disconnected;
  return socket;
}
