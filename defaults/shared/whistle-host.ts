import { props } from "herdr";
import { isObject } from "./json.js";

// Older hosts lack the optional Whistle exports. Importing those by name
// would prevent even a passive copy from loading and reporting compatibility.
export * as herdr from "herdr";

export function call<T>(read: () => T) {
  try {
    return read();
  } catch {
    return null;
  }
}

export function blockOptions() {
  const value: unknown = call(props);
  return isObject(value) ? value : {};
}
