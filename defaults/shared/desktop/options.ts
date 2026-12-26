import { isObject, isArray } from "../json.js";

type Source<T> = { props(): T; closeOverlay(id: string): void };

export function strings(value: unknown): value is Array<string> {
  return isArray(value) && value.every((item) => typeof item === "string");
}

export function readCommand(value: unknown) {
  if (!isObject(value) || typeof value.name !== "string" || !value.name) {
    return;
  }
  const { args } = value;
  if (args !== null && args !== undefined && !isObject(args)) {
    return;
  }
  return { name: value.name, args: args ?? {} };
}

// Layout options and overlay arguments are live JSON. Read on demand.
export function bindOptions<T>(host: Source<T>) {
  function blockOptions() {
    const value: unknown = host.props();
    return isObject(value) ? value : {};
  }
  function textOption(key: string) {
    const value = blockOptions()[key];
    return typeof value === "string" ? value : undefined;
  }
  function dismiss() {
    const id = textOption("overlay");
    if (id) {
      host.closeOverlay(id);
    }
  }
  return { blockOptions, textOption, dismiss };
}
