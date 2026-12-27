import type { WhistleState, Filter, Subscriptions } from "../../../types/whistle.js";
import type { Model, World } from "../model.js";
import { matches } from "../shared/whistle/protocol.js";
import { modBlocks } from "../focus/fields.js";
import { keyLabel } from "../shared/whistle/keys.js";

const keysText = (keys: Array<string>) => keys.map(keyLabel).join(" ");

// A key sequence that started: keys so far, mappingGroup the name of the mapping group they
// reached (not an event group: those are `groups`).
export const sequenceStarted = (keys: Array<string>, mappingGroup: string | null | undefined) => ({
  kind: "sequence-started",
  keys: [...keys],
  mappingGroup,
  text: `${keysText(keys)}: ${mappingGroup ?? "group"}`,
});

// How a key sequence ends (sequence-ended's `by`), the only values it takes: a mapping ran, a
// key it doesn't map, or left (cancelled, or left another way).
export const ENDED_BY = Object.freeze({ ran: "ran", unmapped: "unmapped", left: "left" });

// A key sequence that ended, by one of ENDED_BY.
export const sequenceEnded = (keys: Array<string>, by: string) => ({
  kind: "sequence-ended",
  keys: [...keys],
  by,
  text: `${keysText(keys)}: ${by}`,
});

// The events a change of the whistle state is (state() in step.js; before: the state published
// before, null: none yet, so nothing changed): the mode switched, WHISTLE switched on or off,
// another field selected.
export function changes(before: WhistleState | null, after: WhistleState) {
  if (!before || typeof before !== "object") {
    return [];
  }
  const out = [];
  if (before.enabled !== after.enabled) {
    out.push(
      after.enabled
        ? { kind: "whistle-enabled", text: "Whistle on" }
        : { kind: "whistle-disabled", text: "Whistle off" },
    );
  }
  if (before.mode !== after.mode) {
    out.push({ kind: "mode-switched", from: before.mode, to: after.mode, text: after.mode.toUpperCase() });
  }
  if (after.field && after.field !== before.field) {
    out.push({ kind: "field-selected", block: after.field, text: `${after.field} selected` });
  }
  return out;
}

export function filterOf(value: Filter) {
  const filter: Filter = {};
  if (value.groups) {
    filter.groups = value.groups;
  }
  if (value.kinds) {
    filter.kinds = value.kinds;
  }
  return filter;
}

// The run effects that push the events raised after seq `after` to each subscriber whose filter
// passes them, only if the mod has a block that shows: a command to a mod that doesn't show is
// dropped with an error toast.
export function pushes(model: Model, after: number, subscribers: Subscriptions, world: World) {
  const fresh = (model.events ?? []).filter((e) => e.seq > after);
  if (!fresh.length) {
    return [];
  }
  const shown = new Set(modBlocks(world.layout).map((b) => b.mod));
  return Object.entries(subscribers ?? {})
    .filter(([mod]) => shown.has(mod))
    .flatMap(([mod, filter]) =>
      fresh.filter((e) => matches(filter, e)).map((e) => ({ run: `${mod}.whistle-event:${JSON.stringify(e)}` })),
    );
}
