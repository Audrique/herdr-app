// Client preferences change keys, never commands, their arguments or the
// identities captured by a menu. Read this file independently of whistle.json
// so the settings dialog never rewrites a file managed by the client.
import { isObject, SAFETY } from "./config.js";
import { utilities } from "./utilities.js";
import { canonicalKey, keyParts } from "./keynames.js";

export const KEYBINDINGS = "keybindings.json";
export const defaults = {
  movement: { ...SAFETY.keys, cancel: ["escape", "ctrl-["] },
  normal: {
    picker: [":"],
    "focus-spaces": ["s"],
    "focus-tabs": ["t"],
    "focus-panes": ["p"],
    "focus-agents": ["a"],
    "focus-utilities": ["u"],
    "menu-spaces": ["S"],
    "menu-tabs": ["T"],
    "menu-panes": ["P"],
    "menu-agents": ["A"],
    "menu-utilities": ["U"],
    "page-up": ["ctrl-u"],
    "page-down": ["ctrl-d"],
    first: ["g"],
    last: ["G"],
    "row-start": ["0", "^"],
    "row-end": ["$"],
    resize: ["r"],
  },
  resize: { left: ["h"], down: ["j"], up: ["k"], right: ["l"] },
  spaces: { create: ["n"], edit: ["e"], "rename-session": ["r"], remove: ["x"] },
  tabs: { create: ["n"], close: ["x"], rename: ["r"] },
  panes: {
    "split-right": ["v"],
    "split-down": ["s"],
    close: ["x"],
    rename: ["r"],
    zoom: ["z"],
    "swap-left": ["H"],
    "swap-down": ["J"],
    "swap-up": ["K"],
    "swap-right": ["L"],
  },
  agents: { create: ["n"], close: ["x"], rename: ["r"] },
  utilities: Object.fromEntries(utilities.map(({ id, key }) => [id, [key]])),
  actions: {
    guide: ["?"],
    create: ["n"],
    close: ["x"],
    rename: [],
    edit: ["e", "E"],
    visual: ["v", "V"],
    skip: ["space"],
    fold: ["tab"],
    expand: ["shift-tab"],
  },
  review: {
    comment: ["c", "C"],
    "previous-file": ["["],
    "next-file": ["]"],
    "previous-hunk": ["{"],
    "next-hunk": ["}"],
    "browse-files": ["f"],
    "merge-options": ["m"],
    review: ["r"],
    back: ["backspace"],
  },
};

export type ClientKeys = { [S in keyof typeof defaults]: Record<keyof (typeof defaults)[S], string[]> };
export interface ClientFile {
  text: string;
  keys: ClientKeys;
}

export function actionFor<T extends Record<string, string[]>>(keys: T, key: string) {
  return (Object.keys(keys) as (keyof T)[]).find((action) => keys[action].includes(key));
}

function parse(text: string, platform: string | null): ClientFile {
  const json: unknown = JSON.parse(text);
  if (!isObject(json)) throw new Error("expected an object");
  for (const section of Object.keys(json)) {
    // Desktop validates these sections and keeps its last installed keys.
    if (["desktop", "terminal", "dialog", "widgets", "browser"].includes(section)) continue;
    if (!Object.hasOwn(defaults, section)) throw new Error(`unknown section ${section}`);
  }
  const keys = { ...defaults };
  // Top-level strokes share a scope. Menu second strokes and Resize
  // are independent. In PRs the Resize key is available for review.
  const main = new Map<string, string>();
  for (const section of Object.keys(defaults) as (keyof ClientKeys)[]) {
    const used = ["movement", "normal", "review", "actions"].includes(section) ? main : new Map<string, string>();
    const overrides = Object.hasOwn(json, section) ? json[section] : {};
    if (!isObject(overrides)) throw new Error(`${section} must be an object`);
    const group = defaults[section];
    for (const action of Object.keys(overrides)) {
      if (!Object.hasOwn(group, action)) throw new Error(`unknown action ${section}.${action}`);
    }
    const resolved: Record<string, string[]> = {};
    for (const [action, initial] of Object.entries(group)) {
      const path = `${section}.${action}`;
      const value = Object.hasOwn(overrides, action) ? overrides[action] : initial;
      if (!Array.isArray(value)) throw new Error(`${path} expects a list of keys`);
      resolved[action] = value.map((written) => {
        const key = canonicalKey(written, platform);
        const name = key && keyParts(key).at(-1);
        if (
          !key ||
          !name ||
          (name.length > 1 &&
            !/^(?:space|tab|escape|enter|backspace|delete|insert|home|end|pageup|pagedown|up|down|left|right|f[1-9]|f1\d|f2[0-4])$/.test(
              name,
            ))
        )
          throw new Error(`${path} contains an invalid key`);
        const other = used.get(key);
        if (other && !(section === "review" && other === "normal.resize"))
          throw new Error(`${key} is assigned to both ${other} and ${path}`);
        used.set(key, path);
        return key;
      });
    }
    Object.assign(keys, { [section]: resolved });
  }
  if (!keys.movement.type.length) throw new Error("movement.type needs a key to resume typing");
  for (const section of ["spaces", "tabs", "panes", "agents", "utilities", "resize"] as const) {
    const reserved = section === "resize" ? [...keys.movement.type, ...keys.actions.guide] : keys.movement.cancel;
    for (const [action, aliases] of Object.entries(keys[section])) {
      const conflict = aliases.find((key) => reserved.includes(key));
      if (conflict) throw new Error(`${conflict} would hide ${section}.${action}`);
    }
  }
  return { text, keys };
}

export function readBindings(good: ClientFile | null, text: string | null | undefined, platform: string | null) {
  if (text === null) return { good: null };
  if (text === undefined || good?.text === text) return { good };
  try {
    return { good: parse(text, platform) };
  } catch (error) {
    const reason = error instanceof SyntaxError ? "invalid JSON" : (error as Error).message;
    return { good, broken: `${reason}. Using ${good ? "the last good version" : "the defaults"}.` };
  }
}
