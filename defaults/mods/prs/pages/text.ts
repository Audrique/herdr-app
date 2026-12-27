import type { Detail, Draft, Stack } from "../../../types/pulls.js";

export const prose = (text: string) => ({ text });

// Parse the whole document before wrapping. Blank lines and long code
// blocks belong to the Markdown parser, even in a draft preview.
export function draftPreview({ id, body }: Draft) {
  return { id: `draft:${id}`, markdown: body };
}

export const summary = (pr: Detail) => `${pr.headRefName} → ${pr.baseRefName}  ·  @${pr.author?.login ?? "unknown"}`;

export const label = (pr: Detail) => `#${pr.number}  ${pr.title}`;

export function editHint(text: string, key = "i") {
  return key ? `${text} · ${key} to edit` : text;
}

export function stackCount({ layers, size }: Stack, noun: string) {
  return layers.length < size ? `${layers.length} of ${size} loaded` : `${size} ${noun}${size === 1 ? "" : "s"}`;
}
