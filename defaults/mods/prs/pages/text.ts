import type { Detail, Stack } from "../../../types/pulls.js";
import { shared } from "herdr";

export const prose = (text: string) => ({ text });

// Short blocks keep long descriptions and reviews reachable with row motions.
export function paragraphs(body: string, id: string) {
  return body
    .trim()
    .split(/\n\s*\n/)
    .flatMap((p) => p.match(/[\s\S]{1,280}(?:\s|$)|[\s\S]{1,280}/gu) ?? [])
    .map((text, i) => ({ text: text.trim(), id: `${id}:${i}` }));
}

export function commentRows(
  id: string,
  author: string | undefined,
  tag: string,
  body: string | undefined,
  reply = false,
) {
  const [first, ...rest] = paragraphs(body || "", id);
  return [{ id, author: author || "unknown", tag, text: first?.text, reply }, ...rest];
}

export const summary = (pr: Detail) => `${pr.headRefName} → ${pr.baseRefName}  ·  @${pr.author?.login ?? "unknown"}`;

export const label = (pr: Detail) => `#${pr.number}  ${pr.title}`;

export function editHint(text: string) {
  const key = shared("whistle")?.welcome?.type ?? "i";
  return key ? `${text} · ${key} to edit` : text;
}

export function stackCount({ layers, size }: Stack, noun: string) {
  return layers.length < size ? `${layers.length} of ${size} loaded` : `${size} ${noun}${size === 1 ? "" : "s"}`;
}
