// Inputs from the host and JSON files have no functions, classes or cyclic values.
// Check each field at its owner before using it as a command, setting or ID.
export type Json = null | boolean | number | string | Array<Json> | JsonObject;
export interface JsonObject {
  [key: string]: Json | undefined;
}

export function isObject(value: unknown): value is JsonObject {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

// JSON.parse is the only place where the whole tree is known to be JSON.
// Callers still have to validate the fields required by their own protocol.
export function parseJson(text: string): Json {
  const value: unknown = JSON.parse(text);
  if (
    value === null ||
    typeof value === "boolean" ||
    typeof value === "string" ||
    typeof value === "number" ||
    isObject(value) ||
    isArray(value)
  ) {
    return value;
  }
  throw new Error("Invalid JSON value");
}

export function isArray(value: unknown): value is Array<Json> {
  return Array.isArray(value);
}

// A corrupt preference must not stop a view from opening. Files containing
// drafts or other user work require explicit recovery at their own boundary.
export function preferenceMap(raw: string | null): JsonObject {
  if (!raw) {
    return {};
  }
  try {
    const value = parseJson(raw);
    return isObject(value) ? value : {};
  } catch {
    return {};
  }
}
