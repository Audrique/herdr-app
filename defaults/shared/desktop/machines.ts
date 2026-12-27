import type { ExecResult, hc } from "herdr";
import type { Machine, Member, HerdStatus } from "../../types/settings.js";
import type { JsonObject } from "../json.js";
import { isObject, isArray, parseJson } from "../json.js";
import { strings } from "./options.js";

const string = (value: unknown) => (typeof value === "string" ? value : undefined);

export function coreIssue(error: unknown) {
  return {
    message: (isObject(error) && string(error.message)) || String(error),
    kind: (isObject(error) && string(error.kind)) || "",
  };
}

export function unsupported(kind: string) {
  return ["usage", "unknown_method", "method_not_found"].includes(kind);
}

// Some Core commands emit JSON errors on stderr. Preserve plain CLI diagnostics
// for failures that happen before Core can format a reply.
export function checkCore(result: ExecResult) {
  if (result.code === 0) {
    return;
  }
  let detail: unknown;
  const output = result.stdout || result.stderr;
  try {
    const data = parseJson(output);
    if (isObject(data)) {
      detail = data.error;
    }
  } catch {
    detail = undefined;
  }
  const problem = isObject(detail) ? detail : {};
  const message =
    string(problem.message) || (result.stderr || result.stdout || "").trim() || "Herdr core didn't answer.";
  throw Object.assign(new Error(message), { kind: string(problem.kind) ?? "" });
}

export function coreData(result: ExecResult) {
  checkCore(result);
  const data = parseJson(result.stdout || result.stderr);
  if (!isObject(data)) {
    throw Error("Invalid Core reply.");
  }
  return data;
}

export function readMachine(value: unknown): Machine {
  if (
    !isObject(value) ||
    typeof value.name !== "string" ||
    !value.name ||
    (!value.network && (typeof value.target !== "string" || !value.target))
  ) {
    throw Error("Invalid Core machine.");
  }
  return {
    name: value.name,
    key: string(value.key),
    state: string(value.state) ?? "unknown",
    target: string(value.target) ?? "",
    version: string(value.version),
    why: string(value.why),
    session: string(value.session),
    host: string(value.host),
    via: !!value.via,
    logout_linger_user: string(value.logout_linger_user),
    shadows_network: string(value.shadows_network),
    temporary: !!value.temporary,
    network: !!value.network,
    keeps_running_after_logout:
      typeof value.keeps_running_after_logout === "boolean" ? value.keeps_running_after_logout : undefined,
  };
}

export async function listMachines(call: typeof hc) {
  const { machines } = coreData(await call(["machine", "ls", "--json"]));
  if (!isArray(machines)) {
    throw Error("Couldn't read machines.");
  }
  return machines.map(readMachine);
}

function member(item: unknown): Member {
  if (!isObject(item) || typeof item.key !== "string" || !item.key || typeof item.name !== "string") {
    throw Error("Invalid herd member.");
  }
  return {
    key: item.key,
    name: item.name,
    admin: item.admin === true,
    blocked: item.blocked === true,
    is_self: item.is_self === true,
    inbound: string(item.inbound) ?? "nobody",
    outbound: string(item.outbound) ?? "nobody",
    expires_at: typeof item.expires_at === "number" ? item.expires_at : undefined,
    fingerprint: string(item.fingerprint),
    core_id: string(item.core_id),
  };
}

export function herdStatus(data: JsonObject): HerdStatus {
  if (
    (data.members !== undefined && data.members !== null && !isArray(data.members)) ||
    (typeof data.joined !== "boolean" && typeof data.sync_state !== "string")
  ) {
    throw Error("Invalid herd status.");
  }
  return {
    joined: typeof data.joined === "boolean" ? data.joined : undefined,
    admin: data.admin === true,
    equivocated: data.equivocated === true,
    mode: string(data.mode),
    own_name: string(data.own_name),
    sync_state: string(data.sync_state) ?? "",
    relay_state: string(data.relay_state) ?? "",
    members: isArray(data.members) ? data.members.map(member) : [],
    relays: strings(data.relays) ? data.relays : undefined,
  };
}

export const herdFailure = (error: unknown): HerdStatus => ({ error: coreIssue(error) });

export function accessLabel(member: Member) {
  return member.outbound === "everyone" && !member.expires_at ? "Full access" : "Limited access";
}
