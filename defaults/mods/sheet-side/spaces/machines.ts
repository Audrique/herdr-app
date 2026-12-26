import { readMachine } from "../shared/desktop/machines.js";
import { parseJson, preferenceMap, isArray, isObject } from "../shared/json.js";
import type { Repair } from "../../../types/spaces.js";

export function readFolded() {
  const raw = localStorage.getItem("machines.folded");
  try {
    const names = raw && parseJson(raw);
    return new Set(isArray(names) ? names.filter((name) => name === null || typeof name === "string") : []);
  } catch {
    return new Set<string | null>();
  }
}

export function readRepairs() {
  const repairs: Record<string, Repair> = {};
  for (const [name, state] of Object.entries(preferenceMap(localStorage.getItem("machines.reconnecting")))) {
    if (!isObject(state) || typeof state.removed !== "boolean") {
      continue;
    }
    try {
      const machine = readMachine(state.machine);
      if (machine.name === name && machine.target) {
        repairs[name] = {
          machine,
          removed: state.removed,
          busy: false,
          error: typeof state.error === "string" ? state.error : null,
        };
      }
    } catch {
      // One unreadable target should never block recovery of another.
      continue;
    }
  }
  return repairs;
}
