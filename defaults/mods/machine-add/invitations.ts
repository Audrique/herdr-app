import type { JsonObject } from "./shared/json.js";
import { isObject, isArray } from "./shared/json.js";

export function inviteTicket(data: JsonObject) {
  const { id, expires_at, token, qr_svg, admin } = data;
  if (
    typeof id !== "string" ||
    !id ||
    typeof expires_at !== "number" ||
    typeof token !== "string" ||
    !token ||
    typeof admin !== "boolean"
  ) {
    throw Error("Invalid Core invitation.");
  }
  return { id, expires_at, token, admin, qr_svg: typeof qr_svg === "string" ? qr_svg : "" };
}

export function inviteMember(data: JsonObject, id: string) {
  if (!isArray(data.invites)) {
    throw Error("Invalid Core invitation list.");
  }
  for (const entry of data.invites) {
    if (isObject(entry) && entry.id === id && typeof entry.joined === "string") {
      return entry.joined;
    }
  }
}

export function loginApproval(data: JsonObject) {
  const { url, user_code } = data;
  if (typeof url !== "string" || !/^https?:\/\/[^/\s]+/i.test(url) || typeof user_code !== "string") {
    throw Error("Invalid Core login approval.");
  }
  return { url, user_code };
}

export function serverName(data: JsonObject) {
  return isObject(data.core) && typeof data.core.name === "string" ? data.core.name : undefined;
}

export function sshTarget(data: unknown) {
  if (isObject(data) && typeof data.name === "string" && typeof data.target === "string") {
    return { name: data.name, target: data.target, existing: data.existing === true };
  }
}
