// Client preferences change keys, never commands, their arguments or the
// identities captured by a menu. Read this file independently of whistle.json
// so the settings dialog never rewrites a file managed by the client.
import type { keys as desktopKeys } from "herdr";
import { isObject } from "../shared/json.js";
import { utilities } from "../shared/whistle/utilities.js";
import { canonicalKey, keyLabel, keyParts } from "../shared/whistle/keys.js";

export const KEYBINDINGS = "keybindings.json";
// The own keys built into whistle's code, for when there are no defaults at all (mappings.json
// missing or broken, with no last good version): WHISTLE never traps the keyboard.
export const SAFETY = {
  keys: {
    "field-left": ["ctrl-h"],
    "field-down": ["ctrl-j"],
    "field-up": ["ctrl-k"],
    "field-right": ["ctrl-l"],
    left: ["h", "left"],
    down: ["j", "down"],
    up: ["k", "up"],
    right: ["l", "right"],
    pick: ["enter"],
    type: ["i"],
    cancel: ["escape"],
  },
  map: {},
};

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
    fullscreen: ["f"],
    visual: ["v", "V"],
    skip: ["space"],
    fold: ["tab"],
    expand: ["shift-tab"],
  },
  review: {
    comment: ["c"],
    "previous-file": ["["],
    "next-file": ["]"],
    "previous-hunk": ["{"],
    "next-hunk": ["}"],
    "browse-files": ["f"],
    "merge-options": ["m"],
    review: ["r"],
    refresh: ["R"],
    back: ["backspace"],
  },
};

export type ClientKeys = { [S in keyof typeof defaults]: Record<keyof (typeof defaults)[S], Array<string>> };
export interface ClientFile {
  text: string;
  keys: ClientKeys;
}

export function actionFor<T extends Record<string, Array<string>>>(keys: T, key: string) {
  return (Object.keys(keys) as Array<keyof T>).find((action) => keys[action].includes(key));
}

function parse(text: string, platform: string | null): ClientFile {
  const json: unknown = JSON.parse(text);
  if (!isObject(json)) {
    throw new Error("expected an object");
  }
  for (const section of Object.keys(json)) {
    // Desktop validates these sections and keeps its last installed keys.
    if (["desktop", "terminal", "dialog", "widgets", "browser"].includes(section)) {
      continue;
    }
    if (!Object.hasOwn(defaults, section)) {
      throw new Error(`unknown section ${section}`);
    }
  }
  const keys = { ...defaults };
  // Top-level strokes share a scope. Menu second strokes and Resize
  // are independent. The PR view can claim Resize and Fullscreen.
  const main = new Map<string, string>();
  for (const [section, group] of Object.entries(defaults)) {
    const used = ["movement", "normal", "review", "actions"].includes(section) ? main : new Map<string, string>();
    const overrides = Object.hasOwn(json, section) ? json[section] : {};
    if (!isObject(overrides)) {
      throw new Error(`${section} must be an object`);
    }
    for (const action of Object.keys(overrides)) {
      if (!Object.hasOwn(group, action)) {
        throw new Error(`unknown action ${section}.${action}`);
      }
    }
    const resolved: Record<string, Array<string>> = {};
    for (const [action, initial] of Object.entries(group)) {
      const path = `${section}.${action}`;
      const value = Object.hasOwn(overrides, action) ? overrides[action] : initial;
      if (!Array.isArray(value)) {
        throw new Error(`${path} expects a list of keys`);
      }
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
        ) {
          throw new Error(`${path} contains an invalid key`);
        }
        const other = used.get(key);
        const local = section === "review" && (other === "normal.resize" || other === "actions.fullscreen");
        if (other && !local) {
          throw new Error(`${key} is assigned to both ${other} and ${path}`);
        }
        used.set(key, path);
        return key;
      });
    }
    Object.assign(keys, { [section]: resolved });
  }
  if (!keys.movement.type.length) {
    throw new Error("movement.type needs a key to resume typing");
  }
  for (const section of ["spaces", "tabs", "panes", "agents", "utilities", "resize"] as const) {
    const reserved = section === "resize" ? [...keys.movement.type, ...keys.actions.guide] : keys.movement.cancel;
    for (const [action, aliases] of Object.entries(keys[section])) {
      const conflict = aliases.find((key) => reserved.includes(key));
      if (conflict) {
        throw new Error(`${conflict} would hide ${section}.${action}`);
      }
    }
  }
  return { text, keys };
}

// A broken native section can leave the old Desktop shortcuts active.
// Keep only first strokes here. Never copy a personal command into a diagnostic.
export function nativeStrokes(keys: ReturnType<typeof desktopKeys>, platform: string | null) {
  return keys.flatMap(({ section, keys, action }) => {
    if (!["global", "layout:main", "mod:nix-whistle", "terminal"].includes(section)) {
      return [];
    }
    if (["terminal", "nix-whistle.mode:type", "nix-whistle.switch-mode"].includes(action)) {
      return [];
    }
    const key = canonicalKey(keys.trim().split(/\s+/)[0], platform);
    return key ? [key] : [];
  });
}

// The converse can happen too. Desktop installed a new entry shortcut
// but a malformed Whistle section kept the old, now shadowed TYPE key.
// Reuse the full parser so a temporary exit cannot steal another action.
function recoverTyping(
  keys: ClientKeys,
  text: string,
  platform: string | null,
  taken: Array<string>,
  previous?: Array<string>,
) {
  const available = (key: string) => !taken.includes(key);
  const remaining = keys.movement.type.filter(available);
  if (remaining.length) {
    return { ...keys, movement: { ...keys.movement, type: remaining } };
  }
  let requested: unknown;
  try {
    const data: unknown = JSON.parse(text);
    if (isObject(data) && isObject(data.movement)) {
      requested = data.movement.type;
    }
  } catch {
    // Invalid JSON has no new aliases to try.
  }
  // A second incomplete save should not change an already working exit.
  for (const type of [previous, requested, defaults.movement.type]) {
    if (!Array.isArray(type)) {
      continue;
    }
    try {
      const proposed = { ...keys, movement: { ...keys.movement, type } };
      const recovered = parse(JSON.stringify(proposed), platform).keys;
      const free = recovered.movement.type.filter(available);
      if (free.length) {
        return { ...recovered, movement: { ...recovered.movement, type: free } };
      }
    } catch {
      // The requested aliases are invalid or clash with retained keys.
    }
  }
}

export function readBindings(
  good: ClientFile | null,
  text: string | null | undefined,
  platform: string | null,
  {
    nativeStrokes: taken = [],
    bindingsProblem: problem,
  }: { nativeStrokes?: Array<string>; bindingsProblem?: string } = {},
  previous?: Array<string>,
) {
  if (text === null) {
    return { good: null };
  }
  try {
    if (problem) {
      throw new Error(problem);
    }
    if (text === undefined) {
      return { good };
    }
    const next = good?.text === text ? good : parse(text, platform);
    if (next.keys.movement.type.some((key) => taken.includes(key))) {
      throw new Error("An active Desktop shortcut would block movement.type");
    }
    return { good: next };
  } catch (error) {
    const reason =
      error instanceof SyntaxError ? "invalid JSON" : error instanceof Error ? error.message : String(error);
    let broken = `${reason}. Using ${good ? "the last good version" : "the defaults"}.`;
    const keys = good?.keys ?? defaults;
    if (!keys.movement.type.some((key) => taken.includes(key))) {
      return { good, broken };
    }
    const recovery = recoverTyping(keys, text ?? "{}", platform, taken, previous);
    if (recovery) {
      broken += ` Use ${recovery.movement.type.map(keyLabel).join(" / ")} for TYPE until you repair the file.`;
      return { good, broken, recovery };
    }
    // Never advertise a blocked key, capture a different action or
    // silently switch modes. The terminal bar can offer an explicit exit.
    broken += " Free a movement.type shortcut or click Resume typing under the terminal.";
    return { good, broken, recovery: { ...keys, movement: { ...keys.movement, type: [] } } };
  }
}
