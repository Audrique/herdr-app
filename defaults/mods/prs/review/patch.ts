import type { Detail, FileChange, Comment, Anchor, PullRow } from "../../../types/pulls.js";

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

// REST patches start with a hunk, not file headers. Context uses the new
// side; deleted lines must use the old side, including in later hunks.
export function patchRows(pr: Detail, file: FileChange) {
  let hunkLines: { left: number; right: number } | undefined;
  return (file.patch || "").split("\n").map((text) => {
    const hunk = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/.exec(text);
    if (hunk) {
      hunkLines = { left: Number(hunk[1]), right: Number(hunk[2]) };
    }
    if (!hunkLines || !/^[ +-]/.test(text)) {
      return { text };
    }
    const removed = text[0] === "-";
    const anchor: Anchor = {
      path: file.filename,
      side: removed ? "LEFT" : "RIGHT",
      line: removed ? hunkLines.left : hunkLines.right,
      head: pr.headRefOid,
      base: pr.baseRefOid,
    };
    const oldLine = text[0] === "+" ? null : hunkLines.left++;
    const newLine = removed ? null : hunkLines.right++;
    return { text, anchor, oldLine, newLine };
  });
}

export function lineThreads(groups: Array<Array<Comment>>, anchor: Anchor) {
  return groups.filter(
    ([c]) =>
      !c.in_reply_to_id &&
      c.commit_id === anchor.head &&
      c.path === anchor.path &&
      c.side === anchor.side &&
      c.line === anchor.line,
  );
}

export function patchView(pr: Detail, file: FileChange, groups: Array<Array<Comment>>) {
  const rows = emphasize(patchRows(pr, file)).flatMap<PatchLine>((r) => {
    if (!r.anchor) {
      return [r];
    }
    const threads = lineThreads(groups, r.anchor);
    if (!threads.length) {
      return [r];
    }
    const first = threads[0][0];
    const count = threads.reduce((n, group) => n + group.length, 0);
    return [
      r,
      {
        text: `${count} ${count === 1 ? "comment" : "comments"}  ·  @${first.user?.login ?? "unknown"}`,
        code: r.text,
        threads,
        line: r.anchor,
      },
    ];
  });
  // Measure both sides once. Deletion-only hunks can have much larger
  // line numbers on the old side than any line in the new file.
  let maxLine = 0,
    columns = 0;
  for (const r of rows) {
    maxLine = Math.max(maxLine, r.oldLine ?? 0, r.newLine ?? 0);
    if (r.anchor) {
      columns = Math.max(columns, r.text.replaceAll("\t", "    ").replaceAll(/[\u0100-\uFFFF]/g, "  ").length);
    }
  }
  if (!file.patch) {
    rows[0] = { text: "No patch · binary or too large" };
  }
  return {
    rows,
    hunks: rows.flatMap((r, i) => (r.text.startsWith("@@ ") && !r.threads && rows[i + 1]?.anchor ? [i] : [])),
    digits: String(maxLine).length,
    columns,
    at: Math.max(
      0,
      rows.findIndex((r) => r.anchor),
    ),
  };
}
