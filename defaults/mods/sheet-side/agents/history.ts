import type { AgentInfo } from "herdr";
import { isObject, preferenceMap } from "../shared/json.js";

interface Change {
  s: string;
  at: number;
}

function readChanges() {
  const changes = new Map<string, Change>();
  for (const [id, entry] of Object.entries(preferenceMap(localStorage.getItem("agents.changed")))) {
    if (isObject(entry) && typeof entry.s === "string" && typeof entry.at === "number" && Number.isFinite(entry.at)) {
      changes.set(id, { s: entry.s, at: entry.at });
    }
  }
  return changes;
}

export function helperChoices() {
  const choices = new Map<string, boolean>();
  for (const [id, fold] of Object.entries(preferenceMap(localStorage.getItem("helpers.folded")))) {
    if (typeof fold === "boolean") {
      choices.set(id, fold);
    }
  }
  return choices;
}

function saveChoices(choices: Map<string, boolean>) {
  localStorage.setItem("helpers.folded", JSON.stringify(Object.fromEntries(choices)));
}

// Several views can share this store. Merge a click into the latest choices.
export function setHelperFold(address: string, folded: boolean) {
  saveChoices(helperChoices().set(address, folded));
}

export class AgentHistory {
  readonly changes = readChanges();

  track(list: Array<Pick<AgentInfo, "address" | "status">>, now: number, persist: boolean) {
    let dirty = false;
    for (const { address, status } of list) {
      const s = status === "done" ? "idle" : status;
      if (this.changes.get(address)?.s !== s) {
        this.changes.set(address, { s, at: now });
        dirty = true;
      }
    }
    if (!dirty) {
      return;
    }
    const live = new Set(list.map((a) => a.address));
    for (const [address, change] of this.changes) {
      if (!live.has(address) && now - change.at > 30 * 86_400_000) {
        this.changes.delete(address);
      }
    }
    if (!persist) {
      return;
    }
    const choices = helperChoices();
    const previous = choices.size;
    for (const address of choices.keys()) {
      if (!this.changes.has(address)) {
        choices.delete(address);
      }
    }
    if (choices.size !== previous) {
      saveChoices(choices);
    }
    localStorage.setItem("agents.changed", JSON.stringify(Object.fromEntries(this.changes)));
  }
}
