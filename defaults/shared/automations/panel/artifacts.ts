import type { Context } from "gpui-kit";
import { appHome, exec, watchFolder } from "herdr";
import { listBriefs, readBrief } from "../archive.js";
import { summaryLine } from "../brief-view.js";
import type { Archive, PageOwner, Work, Row } from "./pages.js";
import { page, row, readPage } from "./pages.js";

interface ArchivePanel extends PageOwner {
  reveal?: boolean;
  request(cx: Context, work: Work): void;
}

export function leaveArchive(p: Archive) {
  p.watch?.cancel();
  p.watch = undefined;
}

function watchArchive(p: Archive, cx: Context, root: string) {
  try {
    const watch = watchFolder(root);
    p.watch = watch;
    cx.spawn(async () => {
      const paths = await watch.catch(() => []);
      if (watch === p.watch && paths.length) {
        p.dirty = true;
      }
    });
  } catch {
    // A manual refresh remains available on systems without a watcher.
  }
}

export function reload(panel: ArchivePanel, p: Archive, cx: Context, offset: number) {
  if (p !== panel.page) {
    return;
  }
  readPage(panel, cx, {
    read: () => {
      leaveArchive(p);
      p.dirty = false;
      p.error = null;
      return listBriefs({ appHome, exec }, p.taskId, offset);
    },
    ready(data, cx) {
      if (!p.data || p.data.offset !== data.offset || !p.data.items.length) {
        p.at = 0;
        p.selection.resetList();
        panel.reveal = true;
      }
      p.data = data;
      watchArchive(p, cx, data.root);
      return true;
    },
    failed() {
      p.data = undefined;
      p.selection.resetList();
      p.at = 0;
    },
  });
}

export function archiveRows(panel: ArchivePanel, p: Archive): Array<Row> {
  const data = p.data;
  if (!data) {
    if (p.loading || p.dirty) {
      return [];
    }
    if (p.readError) {
      return [row("retry", "Try again", (cx) => reload(panel, p, cx, 0))];
    }
    // Selecting or restoring a utility alone must not start a helper.
    return [row("load", "Load Briefs", (cx) => reload(panel, p, cx, 0), "All scheduled tasks in agent-artifacts")];
  }
  const rows: Array<Row> = data.items.map((item) => ({
    id: item.path,
    draw: (t) => summaryLine(t, item),
    action: (cx) =>
      panel.request(cx, async () => ({
        ...page("brief", "Brief", p),
        report: await readBrief({ appHome, exec }, item.path),
      })),
  }));
  const next = data.offset + data.items.length + data.skipped;
  if (next < data.total) {
    rows.push(row("older", "Older Briefs", (cx) => reload(panel, p, cx, next)));
  }
  if (data.offset > 0) {
    rows.push(row("newer", "Newer Briefs", (cx) => reload(panel, p, cx, Math.max(0, data.offset - data.pageSize))));
  }
  if (!data.total) {
    rows.push({ id: "empty", text: "No Briefs yet. Completed scheduled tasks will appear here." });
  }
  if (data.skipped) {
    rows.push({ id: "skipped", text: "Skipped " + data.skipped + " invalid or unreadable report(s) on this page." });
  }
  rows.push(row("refresh", "Refresh", (cx) => reload(panel, p, cx, 0)));
  return rows;
}
