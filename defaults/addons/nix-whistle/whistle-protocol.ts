// Pure wire values shared by the driver, the UI and both copyable helpers.
import type { Published, EventFilter, WhistleEvent } from "../../types/whistle.js";

export const V = 3;
export const entryKey = (key: string) => `keynav.field:${key}` as const;
export const requestKey = (key: string) => `keynav.request:${key}` as const;

// Props as text with object keys sorted at every depth (objects inside arrays too; arrays keep
// their order), so the driver and the mod spell the same field the same way.
export const stable = (v: unknown): string => {
  if (Array.isArray(v)) {
    return `[${v.map(stable).join(",")}]`;
  }
  if (v && typeof v === "object") {
    const entries: Array<[string, unknown]> = Object.entries(v);
    return `{${entries
      .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
      .map(([k, value]) => `${JSON.stringify(k)}:${stable(value)}`)
      .join(",")}}`;
  }
  return JSON.stringify(v ?? null);
};
// A field's key: the mod's folder and the block's props.
export const fieldKey = (mod: string, props: unknown) => `${mod} ${stable(props ?? {})}`;

export function readState(value: Published["whistle"]) {
  if (!v1(value)) {
    return null;
  }
  const { mode, enabled, sequence, pane, onTerminal, field, inert, utilityInput } = value;
  const state = { mode, enabled, sequence, pane, onTerminal, field, inert };
  return utilityInput ? { ...state, utilityInput } : state;
}

const v1 = (value: { v: number } | null): value is { v: number } => value?.v === 1;

// The hints of a shared("whistle.hints") value, { keys, title, items, exit }, or null: none to
// show (TYPE, no group reached), or a version this copy can't read.
export function hintsOf(value: Published["hints"]) {
  if (!v1(value)) {
    return null;
  }
  const { keys, title, items, exit } = value;
  return { keys, title, items, exit };
}

// Whether an event passes a filter: { groups, kinds } (an event in any listed group, or of any
// listed kind; with neither given, every event) or a predicate (event) => boolean. With no
// filter, every event does.
export function matches(filter: EventFilter | undefined, event: WhistleEvent) {
  if (typeof filter === "function") {
    return Boolean(filter(event));
  }
  if (!filter || typeof filter !== "object") {
    return true;
  }
  const { groups, kinds } = filter;
  if (!Array.isArray(groups) && !Array.isArray(kinds)) {
    return true;
  }
  return (
    (Array.isArray(groups) && Array.isArray(event.groups) && event.groups.some((g) => groups.includes(g))) ||
    (Array.isArray(kinds) && kinds.includes(event.kind))
  );
}

// The events in a shared("whistle.events") value that came after the last one you handled
// (last: its seq, 0 for none) and pass filter (matches), the new last, and how many fell out of
// the feed before you read them: { events, last, missed }. `last` moves past every event read,
// matched or not, so keep it between draws and handle each event once. Seqs rise for as long as
// whistle runs; when they went back (whistle started again), every event in the feed is new and
// none were missed.
export function eventsSince(value: Published["events"], last = 0, filter?: EventFilter) {
  const all = v1(value) && Array.isArray(value.events) ? value.events : [];
  const newest = all.at(-1)?.seq;
  if (newest === undefined) {
    return { events: [], last, missed: 0 };
  }
  const again = newest < last;
  const fresh = again ? all : all.filter((e) => e.seq > last);
  return {
    events: fresh.filter((e) => matches(filter, e)),
    last: newest,
    missed: again ? 0 : Math.max(0, all[0].seq - last - 1),
  };
}

// The config of a shared("whistle.config") value, { problems, mods, conflicts, overrides }, or
// null: whistle hasn't published, or a version this copy can't read.
export function configOf(value: Published["config"]) {
  if (!v1(value)) {
    return null;
  }
  const { problems, mods, conflicts, overrides } = value;
  return { problems, mods, conflicts, overrides };
}
