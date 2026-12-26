// Copy the emitted whistle.js into a personal mod to read the v1 shared
// state and offer mappings. Write only the entry belonging to that mod.
import type { JsonObject } from "../../shared/json.js";
import type { EventFilter } from "../../types/whistle.js";
import { shared, setShared } from "herdr";
import { configOf, eventsSince, hintsOf, readState } from "./whistle-protocol.js";

export { configOf, eventsSince, hintsOf, matches, readState } from "./whistle-protocol.js";

export const readWhistle = () => readState(shared("whistle"));
export const readHints = () => hintsOf(shared("whistle.hints"));
export const readEvents = (last = 0, filter?: EventFilter) => eventsSince(shared("whistle.events"), last, filter);
export const readConfig = () => configOf(shared("whistle.config"));

export function offerMappings(mod: string, map: JsonObject) {
  const all = shared("whistle.mappings");
  const others = all && typeof all === "object" && !Array.isArray(all) ? all : {};
  const want = { v: 1, map };
  if (JSON.stringify(others[mod]) === JSON.stringify(want)) {
    return;
  }
  setShared("whistle.mappings", { ...others, [mod]: want });
}
