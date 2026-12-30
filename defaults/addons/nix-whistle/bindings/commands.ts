import type { Filter } from "../../../types/whistle.js";
import { isObject } from "../shared/json.js";

// While disabled, only settings and mode switches still work. An inert copy
// retains its subscriptions so another driver can take over.
export const ANY_TIME = "any-time";
export const KEPT_INERT = "kept-inert";

const nonEmpty = (value: unknown) => typeof value === "string" && value !== "";
const strings = (value: unknown) => Array.isArray(value) && value.every((item) => typeof item === "string");

function flag<N extends string>(name: N, when?: string) {
  return {
    name,
    parse(raw: string | null) {
      return raw === null ? { name, when } : null;
    },
  };
}

function argument<N extends string>(name: N, when?: string, choices?: Array<string>) {
  return {
    name,
    parse(raw: string | null) {
      return raw && (!choices || choices.includes(raw)) ? { name, when, arg: raw } : null;
    },
  };
}

function json<N extends string, T>(name: N, valid: (value: unknown) => value is T, when?: string) {
  return {
    name,
    parse(raw: string | null) {
      if (!raw) {
        return null;
      }
      let arg: unknown;
      try {
        arg = JSON.parse(raw);
      } catch {
        return null;
      }
      return valid(arg) ? { name, when, arg } : null;
    },
  };
}

const grammar = [
  flag("switch-mode"),
  argument("mode", undefined, ["type", "whistle"]),
  flag("agents-up"),
  flag("utilities-left"),
  argument("utility-input"),
  argument("utility-blur"),
  argument("utility-release"),
  flag("shortcuts"),
  flag("first"),
  flag("last"),
  flag("row-start"),
  flag("row-end"),
  json("resize", (px): px is number => typeof px === "number" && Number.isFinite(px) && px > 0),
  flag("on", ANY_TIME),
  flag("off", ANY_TIME),
  argument("field"),
  argument("focus"),
  argument("toggle"),
  argument("toggle-keep-mode"),
  argument("mappings-on", ANY_TIME),
  argument("mappings-off", ANY_TIME),
  json(
    "keep-mapping",
    (v): v is { mod: string; keys: Array<string> } =>
      isObject(v) && nonEmpty(v.mod) && Array.isArray(v.keys) && v.keys.length > 0 && v.keys.every(nonEmpty),
    ANY_TIME,
  ),
  json(
    "subscribe",
    (v): v is Filter & { mod: string } =>
      isObject(v) &&
      nonEmpty(v.mod) &&
      (v.groups === undefined || strings(v.groups)) &&
      (v.kinds === undefined || strings(v.kinds)),
    KEPT_INERT,
  ),
  argument("unsubscribe", KEPT_INERT),
];
const commands = new Map<string, (typeof grammar)[number]>(grammar.map((entry) => [entry.name, entry]));

// A mod receives one string. Only the first colon separates the command
// from its payload, so JSON and ordinary arguments can both contain colons.
export function parseCommand(command: unknown) {
  if (typeof command !== "string") {
    return null;
  }
  const colon = command.indexOf(":");
  const name = colon < 0 ? command : command.slice(0, colon);
  return commands.get(name)?.parse(colon < 0 ? null : command.slice(colon + 1)) ?? null;
}
