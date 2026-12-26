// keynav.js: make your mod a field that keyboard drivers (whistle is one) can select and drive.
// Copy this file into your mod's folder (a mod can't import from another's). The contract is
// the wire format in whistle's docs/contracts/keynav.md (keynav v3), not these functions,
// which may change between releases.
//
// shared("keynav.field:<fieldKey>"):   { v: 3, label, keys: { <key>: <label> } }  this field's entry
// shared("keynav.request:<fieldKey>"): { after: "terminal" | "hold", at }          its request slot
// shared("keynav"):                    { v: 3, active: fieldKey | null }           the driver's
// commands to the mod: keynav-up, -down, -left, -right, -pick, and keynav-key-<key> for a
// declared key (as the field wrote it).
//
// Without a driver nothing is ever active, and the mod works as it always does.

import { shared, setShared } from "herdr";

export const V = 3;
export const entryKey = (key: string) => `keynav.field:${key}`;
export const requestKey = (key: string) => `keynav.request:${key}`;

// Props as text with object keys sorted at every depth (objects inside arrays too; arrays keep
// their order), so the driver and the mod spell the same field the same way.
const stable = (v: unknown): string => {
  if (Array.isArray(v)) {
    return `[${v.map(stable).join(",")}]`;
  }
  if (v && typeof v === "object") {
    return `{${Object.keys(v)
      .sort()
      .map((k) => `${JSON.stringify(k)}:${stable((v as Record<string, unknown>)[k])}`)
      .join(",")}}`;
  }
  return JSON.stringify(v ?? null);
};
// A field's key: the mod's folder and the block's props.
export const fieldKey = (mod: string, props: unknown) => `${mod} ${stable(props ?? {})}`;

// A field's entry: its label for the bar and its declared keys ({ d: "Delete" }), keys without
// Ctrl, Alt or Super.
export const entry = (label: string, keys = {}) => ({ v: V, label, keys });

// Announces this copy as a field, or changes its label or declared keys. Call it from render:
// it writes only when the entry differs. Returns the field's key.
export function announce(mod: string, props: unknown, label: string, keys = {}) {
  const key = fieldKey(mod, props);
  const want = entry(label, keys);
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

// The declared key a command brings, as the field wrote it ("d"); null for any other.
export const declared = (c: unknown) =>
  typeof c === "string" && c.startsWith("keynav-key-") && c.length > 11 ? c.slice(11) : null;

// True once each time the field becomes active: put the cursor where you want it.
export function entered(self: { keynavWasActive?: boolean }, key: string) {
  const on = isActive(key);
  const first = on && !self.keynavWasActive;
  self.keynavWasActive = on;
  return first;
}

// After the field focused a terminal pane (an agent, say): the driver selects the terminal.
export const toTerminal = (key: string) => setShared(requestKey(key), { after: "terminal", at: Date.now() });
// After the field moved the keyboard elsewhere (selected another space): the driver keeps it.
export const keepKeys = (key: string) => setShared(requestKey(key), { after: "hold", at: Date.now() });
