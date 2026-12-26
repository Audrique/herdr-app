import { shared, setShared } from "herdr";

import { V, entryKey, fieldKey, requestKey } from "./whistle-protocol.js";

export function announce(mod: string, props: unknown, label: string, keys: Record<string, string> = {}) {
  const key = fieldKey(mod, props);
  const want = { v: V, label, keys };
  if (JSON.stringify(shared(entryKey(key))) !== JSON.stringify(want)) {
    setShared(entryKey(key), want);
  }
  return key;
}

// Whether the driver has this field selected now.
export const isActive = (key: string) => shared("keynav")?.active === key;

// The move a command asks for: "up", "down", "left", "right", "pick"; null for any other.
const MOVES = new Set(["up", "down", "left", "right", "pick"]);
export const move = (c: unknown) =>
  typeof c === "string" && c.startsWith("keynav-") && MOVES.has(c.slice(7)) ? c.slice(7) : null;

export const toTerminal = (key: string) => setShared(requestKey(key), { after: "terminal", at: Date.now() });
