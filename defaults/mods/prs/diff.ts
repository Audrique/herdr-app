import type { PullRow } from "../../types/pulls.js";

export type PatchLine = PullRow & { text: string; emphasis?: [string, string, string] };

// Pair adjacent deletion/addition runs before inserting discussion rows.
// Compare only short lines and keep the original patch intact for comments.
export function emphasize(rows: Array<PatchLine>) {
  for (let i = 0; i < rows.length; ) {
    const start = i;
    if (!rows[i].anchor || rows[i].text[0] !== "-") {
      i++;
      continue;
    }
    while (rows[i]?.anchor && rows[i].text[0] === "-") {
      i++;
    }
    const added = i;
    while (rows[i]?.anchor && rows[i].text[0] === "+") {
      i++;
    }
    for (let j = 0; j < Math.min(added - start, i - added); j++) {
      const pair = [rows[start + j], rows[added + j]];
      if (pair.some((line) => line.text.length > 512)) {
        continue;
      }
      const [a, b] = pair.map((line) => Array.from(line.text.slice(1)));
      let left = 0;
      let right = 0;
      const length = Math.min(a.length, b.length);
      while (left < length && a[left] === b[left]) {
        left++;
      }
      while (right < length - left && a.at(-1 - right) === b.at(-1 - right)) {
        right++;
      }
      if (!left && !right) {
        continue;
      }
      for (const [index, chars] of [a, b].entries()) {
        const end = chars.length - right;
        if (left < end) {
          pair[index].emphasis = [
            chars.slice(0, left).join(""),
            chars.slice(left, end).join(""),
            chars.slice(end).join(""),
          ];
        }
      }
    }
  }
  return rows;
}

// Recover the saved top line with a centered request. After a resize the
// old viewport may be too tall. Always fit the selected line first.
export function readingCenter(at: number, top: number, count: number, viewport: number, height: number) {
  const visible = viewport / height;
  // A bottom-aligned viewport usually starts partway through a row.
  // Center the last row to let native clamping restore that exact edge.
  if (count - top <= Math.ceil(visible) && count - at <= visible) {
    return count - 1;
  }
  const radius = Math.max(0, Math.floor((visible - 1) / 2));
  return Math.min(count - 1, Math.max(at - radius, Math.min(at, Math.round(top)) + radius));
}
