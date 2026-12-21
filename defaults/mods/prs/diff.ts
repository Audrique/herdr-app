import type { PullRow } from "../../types/pulls.js";

export type PatchLine = PullRow & { text: string; emphasis?: [string, string, string] };

// Pair adjacent deletion/addition runs before inserting discussion rows.
// Compare only short lines and keep the original patch intact for comments.
export function emphasize(rows: PatchLine[]) {
  for (let i = 0; i < rows.length; ) {
    const start = i;
    if (!rows[i].anchor || rows[i].text[0] !== "-") {
      i++;
      continue;
    }
    while (rows[i]?.anchor && rows[i].text[0] === "-") i++;
    const added = i;
    while (rows[i]?.anchor && rows[i].text[0] === "+") i++;
    for (let j = 0; j < Math.min(added - start, i - added); j++) {
      const pair = [rows[start + j], rows[added + j]];
      if (pair.some((line) => line.text.length > 512)) continue;
      const [a, b] = pair.map((line) => Array.from(line.text.slice(1)));
      let left = 0;
      let right = 0;
      const length = Math.min(a.length, b.length);
      while (left < length && a[left] === b[left]) left++;
      while (right < length - left && a.at(-1 - right) === b.at(-1 - right)) right++;
      if (!left && !right) continue;
      for (const [index, chars] of [a, b].entries()) {
        const end = chars.length - right;
        if (left < end)
          pair[index].emphasis = [
            chars.slice(0, left).join(""),
            chars.slice(left, end).join(""),
            chars.slice(end).join(""),
          ];
      }
    }
  }
  return rows;
}

// Keep the cursor in view without moving the entire patch on every j/k.
export function firstLine(at: number, top: number, viewport: number, height: number) {
  const count = Math.max(1, Math.floor(viewport / height));
  return Math.min(at, Math.max(top, at - count + 1));
}
