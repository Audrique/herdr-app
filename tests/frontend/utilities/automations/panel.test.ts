import { RuleList } from "../../../../defaults/shared/automations/panel/rule-list.ts";
import { amount, difference } from "../../../../defaults/shared/automations/metrics.ts";
import { ok } from "node:assert/strict";
import { expect, test } from "bun:test";
import type AutomationRunner from "../../../../defaults/mods/automation-runner/main.ts";
import type { Panel } from "../../../../defaults/shared/automations/panel/view.ts";
import { mountInstalled } from "../../fixtures/mount";
import { before, due, fields, fixture, panel, panelTasks, pr, result } from "./fixtures";

test("checks and ordinary view copies never mount the owner, and an unavailable local layout cannot launch", async () => {
  const { host, store, runner, data } = fixture();
  for (const [checking, background] of [
    [true, true],
    [false, false],
    [false, true],
  ]) {
    const instance = { ...host, checking: () => checking, props: () => ({ background }) };
    let spawns = 0;
    const cx = {
      spawn: () => {
        spawns++;
      },
    };
    const owner = mountInstalled<AutomationRunner, typeof cx>(
      "mods/automation-runner/main.js",
      { View: class {}, ...instance },
      { methods: ["init"] },
    );
    owner.init({}, cx);
    expect(spawns).toBe(checking || !background ? 0 : 2);
  }
  const task = await store.save(undefined, fields, before);
  data.ready = false;
  await runner.check(() => due);
  await runner.launch(task, null, due);
  data.ready = true;
  data.layout = "other";
  await runner.check(() => due);
  await runner.launch(task, null, due);
  expect(data.core).toEqual([]);
  expect(data.helpers).toEqual([]);
  expect(data.writes).toBe(1);
});

test("a poll from a previous visit cannot delay a new read or publish an error over it", async () => {
  const { host, store } = fixture();
  const task = await store.save(undefined, fields, before);
  const view = panel({ spaces: () => [], home: () => fields.cwd });
  view.store = store;
  const cx = panelTasks();
  const read = host.readTextFile;
  const stale = Promise.withResolvers<string | null>();
  host.readTextFile = () => stale.promise;
  view.refresh(cx);
  const old = cx.next();
  view.edit(cx);
  view.back(cx);
  host.readTextFile = read;
  view.refresh(cx);
  stale.reject(new Error("old rules file"));
  await old;
  expect(view.page.readError).toBeFalsy();
  await cx.next();
  expect(view.list.items).toEqual([task]);
});

test("restoring the previous file after a toggle restores the original rule", async () => {
  const { data, store } = fixture();
  const task = await store.save(undefined, fields, before);
  const original = data.raw;
  const view = panel({ terminals: () => [] });
  view.store = store;
  const cx = panelTasks();
  view.refresh(cx);
  await cx.next();
  const pick = (id: string) => {
    const p = view.page;
    p.selection.reconcile(view.rows(p), p.at);
    view.pick(p, cx, id);
  };
  pick(task.id);
  pick("pause");
  await cx.next();
  expect(view.list.items[0].enabled).toBe(false);
  data.raw = original;
  view.refresh(cx);
  await cx.next();
  expect(view.list.items).toEqual([task]);
});

test("Brief comparisons show absolute differences, including percentage points for rates", () => {
  const rate = { label: "Coverage", unit: "%", value: 72 };
  expect(amount(rate)).toBe("72%");
  expect(difference(rate, 72 - 60)).toBe("+12 percentage points");
  expect(difference(rate, -1)).toBe("−1 percentage point");
  expect(difference({ ...rate, unit: "percent" }, 0)).toBe("0 percentage points");
  expect(difference({ label: "Fare", unit: "EUR", value: 136 }, -32)).toBe("−€32");
  expect(difference({ label: "Incidents", unit: "count", value: 5 }, 2)).toBe("+2");
});

test("the archive is idle on selection, watches only while shown and follows the selected path across refreshes", async () => {
  const calls: Array<object> = [];
  const item = {
    taskId: "prices",
    task: "Prices",
    id: "before",
    time: before,
    title: "Results",
    conclusion: "Nothing changed",
    path: "old.md",
  };
  let items = [item];
  const watches: Array<{ cancel: () => void; change: () => void }> = [];
  let cancelled = 0;
  const view = panel({
    appHome: () => "/fixture/app",
    exec: async (program: string, args: Array<string>) => {
      expect(program).toBe("node");
      calls.push(JSON.parse(args[2]));
      return result({
        root: "/fixture/agent-artifacts",
        items,
        offset: 0,
        total: items.length,
        skipped: 0,
        pageSize: 30,
      });
    },
    watchFolder: (directory: string) => {
      expect(directory).toBe("/fixture/agent-artifacts");
      const { promise, resolve } = Promise.withResolvers<Array<string>>();
      const watch = Object.assign(promise, {
        cancel: () => {
          cancelled++;
          resolve([]);
        },
        change: () => resolve([directory]),
      });
      watches.push(watch);
      return watch;
    },
  });
  const cx = panelTasks();
  view.id = "artifacts";
  const p = view.home();
  view.page = p;
  const paint = () => {
    const rows = view.rows(view.page);
    view.page.at = view.page.selection.reconcile(rows, view.page.at);
    return rows;
  };
  view.refresh(cx);
  expect(calls).toEqual([]);
  expect(paint()[0].id).toBe("load");
  view.pick(p, cx, "load");
  await cx.next();
  expect(calls).toEqual([{ action: "list", offset: 0 }]);
  expect(paint()[p.at].id).toBe("old.md");
  items = [{ ...item, id: "next", path: "new.md" }, ...items];
  watches[0].change();
  await cx.next();
  view.refresh(cx);
  await cx.next();
  expect(paint()[p.at].id).toBe("old.md");
  expect(p.at).toBe(1);
  expect(watches).toHaveLength(2);
  const previous = cancelled;
  view.shown = () => false;
  view.refresh(cx);
  await cx.next();
  expect(cancelled).toBe(previous + 1);
  expect(p).toMatchObject({ watch: undefined });
  ok(view.page.kind === "archive");
  expect(view.page.data).toBeUndefined();
  view.shown = () => true;
  view.refresh(cx);
  expect(calls).toHaveLength(2);
});

test("returning to the same archive starts a fresh read and ignores the earlier result", async () => {
  const first = Promise.withResolvers<ReturnType<typeof result>>();
  const page = { root: "/fixture/agent-artifacts", items: [], offset: 0, total: 0, skipped: 0, pageSize: 30 };
  let reads = 0;
  const view = panel({
    appHome: () => "/fixture/app",
    exec: async () => (++reads === 1 ? first.promise : result(page)),
  });
  const cx = panelTasks();
  const home = view.page;
  view.id = "artifacts";
  const archive = view.home();
  view.show(archive, cx);
  const old = cx.next();
  view.show(home, cx);
  view.show(archive, cx);
  first.resolve({ code: 1, stderr: "abandoned read", stdout: "" });
  await old;
  expect(archive.readError).toBeFalsy();
  await cx.next();
  expect(archive).toMatchObject({ data: page });
});

test("PR rules have no archive and scheduled history opens by immutable task ID even after a rename", async () => {
  const view = panel({});
  const task = {
    ...fields,
    revision: "first",
    since: before,
    id: "one",
    name: "New name",
    enabled: false,
    history: [],
  };
  view.list = new RuleList([task]);
  const detail: Panel["page"] = { ...view.home(), kind: "detail", id: "one" };
  view.page = detail;
  detail.selection.reconcile(view.rows(detail), 0);
  view.show = (next) => {
    view.page = next;
  };
  view.pick(detail, { notify() {} }, "artifacts");
  expect(view.page).toMatchObject({ kind: "archive", taskId: "one", parent: { kind: "detail", id: "one" } });
  view.list = new RuleList([{ ...task, trigger: pr }]);
  expect(view.rows(detail).some((row) => row.id === "artifacts")).toBeFalse();
});

test("output reads the verified Core address even if the terminal name changed", async () => {
  const calls: Array<Array<string>> = [];
  const view = panel({
    hc: async (args: Array<string>) => {
      calls.push(args);
      return result({ name: "renamed", labels: { "herdr.automation": "run" }, text: "fixture" });
    },
  });
  const cx = panelTasks();
  view.output(cx, { address: "t7", id: "run" });
  await cx.next();
  expect(calls).toEqual([
    ["get", "--json", "t7"],
    ["read", "--json", "--lines", "320", "t7"],
  ]);
  ok(view.page.kind === "result");
  expect(view.page.text).toBe("fixture");
});
