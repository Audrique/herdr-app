import type { PageOf } from "../../../../defaults/mods/prs/pages/navigation.ts";
import { preparePage } from "../../../../defaults/mods/prs/pages/navigation.ts";
import { Review } from "../../../../defaults/mods/prs/review/drafts.ts";
import type { result } from "../fixtures/github";
import { readPull, snapshotResult } from "../fixtures/github";
import { currentPage, view } from "../fixtures/panel";
import { draft, pr, repo, store } from "../fixtures/pulls";
import { expect, test } from "bun:test";
import { rejects } from "node:assert/strict";

test("late visit responses never replace the next session's selection", async () => {
  const { panel, switchSession } = view();
  const pending = Promise.withResolvers<{ pr: typeof pr }>();
  const page: PageOf<"detail"> = preparePage({ kind: "detail" });
  let work: Promise<void> | undefined;
  const cx = {
    notify() {},
    spawn(fn: (c: unknown) => Promise<void>) {
      work = fn(cx);
    },
  };
  panel.schedule(page, cx, () => pending.promise);
  switchSession();
  pending.resolve({ pr });
  await work;
  expect(page.pr).toBeUndefined();
  expect(panel.visit).toBeNull();
});

test("checks, hidden panels and remote sessions never start local discovery", () => {
  const block = { type: "block", id: "prs", content: { mod: "prs" } };
  for (const host of [
    { checking: () => true },
    { window: () => ({ visible: false }) },
    { spaces: () => [{ id: "remote/s", active: true, machine: "remote" }] },
    { layout: () => ({ type: "column", hidden: true, children: [block] }) },
    { layout: () => ({ type: "stack", active: "files", children: [block, { id: "files" }] }) },
  ]) {
    const { panel } = view(host);
    panel.refresh({
      notify() {},
      spawn() {
        throw new Error("unexpected helper");
      },
    });
    expect(panel.page).toBeNull();
  }
});

test("opening starts discovery automatically and a replacement pane cannot continue a request", async () => {
  let terminal = "a";
  const calls: Array<string> = [];
  const remote = Promise.withResolvers<ReturnType<typeof result>>();
  const { panel } = view({
    panes: () => [{ tab: "tab", pane: "p", terminal, cwd: "/checkout" }],
    exec: (program: string) => {
      calls.push(program);
      return remote.promise;
    },
  });
  const tasks: Array<Promise<void>> = [];
  const cx = {
    notify() {},
    spawn(fn: (c: unknown) => Promise<void>) {
      tasks.push(fn(cx));
    },
  };
  expect(panel.rows(currentPage(panel))).toEqual([]);
  panel.tick(cx);
  panel.tick(cx);
  terminal = "b";
  remote.resolve({ code: 0, stdout: "git@github.com:Owner/Repo.git", stderr: "" });
  await Promise.all(tasks);
  expect(calls).toEqual(["git"]);
  expect(panel.page).toBeNull();
});

test("a hidden PR cannot publish after async SHA verification", async () => {
  const block = { type: "block", id: "prs", content: { mod: "prs" }, hidden: false };
  const calls: Array<Array<string>> = [];
  const { panel } = view({
    layout: () => block,
    exec: async (_program: string, args: Array<string>) => {
      calls.push(args);
      block.hidden = true;
      return snapshotResult(pr);
    },
  });
  panel.session.checkout = new Review(store(), "s", repo);
  const api = panel.client(currentPage(panel));
  await rejects(
    api.post(pr, draft, () => {}),
    /no longer visible/,
  );
  expect(calls).toHaveLength(1);
  expect(readPull(calls[0])).toBeTrue();
  expect(calls[0].at(-1)).toBe("number=11");
});
