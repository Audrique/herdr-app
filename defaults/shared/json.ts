// Inputs from the host and JSON files have no functions, classes or cyclic values.
// Check each field at its owner before using it as a command, setting or ID.
export type Json = null | boolean | number | string | Array<Json> | JsonObject;
export interface JsonObject {
  [key: string]: Json | undefined;
}

export function isObject(value: unknown): value is JsonObject {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}
