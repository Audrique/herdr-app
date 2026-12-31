import type { Args } from "../../../../defaults/mods/prs/control/target.ts";
import { Review } from "../../../../defaults/mods/prs/review/drafts.ts";
import { expect, test } from "bun:test";
import { rejects } from "node:assert/strict";
import { result, snapshotResult } from "../fixtures/github";
import { place, tasks, view, visiblePage } from "../fixtures/panel";
import { file, pr, repo, rest, store } from "../fixtures/pulls";

const pin = { space: "s", pane: "p", repo, number: pr.number, head: pr.headRefOid, base: pr.baseRefOid };
const diff = { view: "file", path: file.filename };
function fixture() {
  const localStorage = store();
  const calls: Array<string> = [];
  const host = { visible: true, changed: false, late: false, reads: 0 };
  const pull = { ...pr, changedFiles: 101 };
  const { panel, actions } = view({
    localStorage,
    spaces: () => [{ id: "s", tabs: [{ id: "tab" }], active: true }],
    window: () => ({ visible: host.visible }),
    terminals: () => [],
    exec: async (cmd: string, args: Array<string>) => {
      if (cmd === "git") {
        return { code: 0, stdout: args[0] === "branch" ? "topic" : "git@github.com:" + repo + ".git", stderr: "" };
      }
      expect(cmd).toBe("gh");
      expect(args.includes("--method")).toBeFalse();
      const path = args[3];
      calls.push(path);
      if (path === "graphql") {
        return snapshotResult({
          ...pull,
          id: "pr",
          timelineItems: { nodes: [], pageInfo: { hasPreviousPage: false } },
          commits: { nodes: [] },
        });
      }
      if (path.includes("/files?")) {
        return result(path.endsWith("page=2") ? [file] : [{ ...file, filename: "other" }]);
      }
      if (path.includes("/comments?")) {
        return result([]);
      }
      host.reads++;
      if (host.late) {
        panel.typing = true;
      }
      return result({
        ...rest(host.changed && host.reads > 1 ? { ...pull, baseRefOid: "another" } : pull),
        stack: null,
      });
    },
  });
  const { cx } = tasks();
  panel.session.checkout = new Review(localStorage, "s", repo);
  const list = place(panel, { kind: "list", title: "Pull requests" });
  const show = (args: Args = {}) =>
    panel.requests.execute({ name: "prs.open", id: "1", deadline: Date.now() + 60_000, args: { ...pin, ...args } }, cx);
  return { panel, calls, host, actions, show, list };
}

test("open by ID creates the ordinary comparison history and preserves a repeated view", async () => {
  const { panel, calls, actions, show, list } = fixture();
  expect(await show()).toMatchObject({ view: "overview", changed: true });
  const overview = visiblePage(panel, "detail");
  expect(overview.parent).toBe(list);
  expect(overview.pr?.number).toBe(pin.number);
  expect(await show({ view: "changes", page: 2 })).toMatchObject({ page: 2, changed: true });
  expect(visiblePage(panel, "files").files[0].filename).toBe(file.filename);
  expect(await show(diff)).toMatchObject({ view: "file", page: 2, path: file.filename, changed: true });
  const current = visiblePage(panel, "diff");
  expect(current.parent.parent.kind).toBe("detail");
  expect(current.parent.n).toBe(2);
  Object.assign(current, { at: 3, pan: 18, top: 2 });
  const before = calls.length;
  expect(await show(diff)).toMatchObject({ changed: false });
  expect(calls.slice(before)).toEqual([`repos/${repo}/pulls/${pr.number}`]);
  expect(panel.page).toBe(current);
  expect(current).toMatchObject({ at: 3, pan: 18, top: 2 });
  expect(actions).toHaveLength(0);
});

test("bad file, incorrect page and changing comparisons never replace a review", async () => {
  const { panel, host, list, actions, show } = fixture();
  await rejects(show({ ...diff, path: "missing" }), /not found/);
  await rejects(show({ ...diff, page: 1 }), /not found/);
  await rejects(show({ ...diff, page: 3 }), /out of range/);
  await rejects(show({ view: "file" }), /path/);
  await rejects(show({ view: "merge" }), /overview/);
  await rejects(show({ ...diff, head: "old" }), /changed/);
  host.reads = 0;
  host.changed = true;
  await rejects(show(diff), /changed/);
  expect(panel.page).toBe(list);
  expect(actions).toHaveLength(0);
});

test("showing a review cannot displace an editor, confirmation or hidden workspace", async () => {
  const { panel, host, actions, show, list } = fixture();
  host.visible = false;
  await rejects(show(), /hidden/);
  host.visible = true;
  host.late = true;
  await rejects(show(), /interaction/);
  expect(panel.page).toBe(list);
  panel.typing = false;
  const merge = place(panel, { kind: "merge", layers: [pr], pr, parent: list });
  await rejects(show(), /interaction/);
  expect(panel.page).toBe(merge);
  expect(actions).toHaveLength(0);
});
