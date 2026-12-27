import type { ExecResult } from "herdr";
import type { LocalTerminal } from "../../types/automations.js";
import { isObject, isArray, parseJson } from "../json.js";

export function commandData(response: ExecResult) {
  if (response.code !== 0) {
    throw new Error(response.stderr.trim().slice(0, 200) || "Command failed.");
  }
  return parseJson(response.stdout);
}

// A malformed listing is not evidence that the previous run has ended.
export function listedTerminals(response: ExecResult): Array<LocalTerminal> {
  const data = commandData(response);
  if (!isObject(data) || !isArray(data.terminals)) {
    throw new Error("Missing Core terminal list.");
  }
  return data.terminals.map((t) => {
    if (
      !isObject(t) ||
      typeof t.address !== "string" ||
      typeof t.state !== "string" ||
      (t.labels !== null && t.labels !== undefined && !isObject(t.labels))
    ) {
      throw new Error("Invalid Core terminal record.");
    }
    const label = isObject(t.labels) ? t.labels["herdr.automation"] : undefined;
    return {
      address: t.address,
      state: t.state,
      name: typeof t.name === "string" ? t.name : "",
      labels: isObject(t.labels) ? { "herdr.automation": typeof label === "string" ? label : "" } : undefined,
      exit_code: typeof t.exit_code === "number" ? t.exit_code : undefined,
      reason: typeof t.reason === "string" ? t.reason : undefined,
    };
  });
}

// Core addresses are reusable. Only the matching label establishes ownership.
export function runInfo(response: ExecResult, id: string) {
  if (response.code !== 0) {
    return;
  }
  const info = commandData(response);
  if (isObject(info) && isObject(info.labels) && info.labels["herdr.automation"] === id) {
    return info;
  }
}
