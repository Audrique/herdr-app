import { ok, rejects } from "node:assert/strict";
import { expect, test } from "bun:test";
import { setImmediate as nextTurn } from "node:timers/promises";
import { urlFor } from "../../../../defaults/shared/projects/checkout.ts";
import { Runner } from "../../../../defaults/mods/automation-runner/runner.ts";
import {
  before,
  daily,
  day,
  due,
  fields,
  fixture,
  later,
  panel,
  panelTasks,
  pr,
  pull,
  result,
  watch,
} from "./fixtures";

test("only new matching open PRs with a canonical URL trigger, once each, in number order", async () => {
  const { host, store, runner, data, read } = fixture();
  const rule = await store.save(undefined, watch, before);
  data.pulls = [
    { ...pull(1), created_at: new Date(before).toISOString() },
    { ...pull(2), state: "closed" },
    { ...pull(3), head: { ...pull(3).head, ref: "other" } },
    { ...pull(4), head: { ...pull(4).head, repo: { full_name: "fork/Repo" } } },
    { ...pull(5), html_url: "https://github.com.evil/Example/Repo/pull/5" },
    { ...pull(6), html_url: urlFor(pr.repo, 7) },
    pull(43),
    pull(42),
  ];
  await rejects(runner.launch(rule, null, due), /PR/);
  await runner.tick(rule, due);
  const first = await read();
  expect(first).toMatchObject({ last: 42, active: { reason: "#42" } });
  expect(data.helpers[2]).toEqual([
    "gh",
    "api",
    "--hostname",
    "github.com",
    "repos/Example/Repo/pulls?state=open&head=Example%3Atopic%2Ffix%2Btest&per_page=100",
  ]);
  expect(data.core[0].at(-1)).toBe(
    "Compare prices\n\nPull request: https://github.com/Example/Repo/pull/42\n\nStop when: Report the findings",
  );
  expect(JSON.stringify(data.core)).not.toContain("never use PR prose");
  await runner.finish(first, "Finished", "t1");
  await runner.tick(await read(), due + 59_000);
  expect(data.helpers.filter(([cmd]) => cmd === "gh")).toHaveLength(1);
  await runner.tick(await read(), due + 60_000);
  expect((await read()).last).toBe(43);
  await runner.finish(await read(), "Finished", "t2");
  await new Runner(host, store).tick(await read(), later);
  expect(data.core).toHaveLength(2);
});

test("an absent, remote or paused session never polls, and a terminal label alone cannot launch", async () => {
  const { store, runner, data } = fixture();
  const rule = await store.save(undefined, watch, before);
  data.live = [{ name: "fixture", address: "t2", state: "live", labels: { "herdr.pr.42": urlFor(pr.repo, 42) } }];
  data.session = "elsewhere";
  await runner.tick(rule, due);
  data.session = pr.space;
  data.remote = true;
  await runner.tick(rule, due);
  data.remote = false;
  await runner.tick({ ...rule, enabled: false }, due);
  expect(data.helpers).toEqual([]);
  await runner.tick(rule, due);
  expect(data.helpers.filter(([cmd]) => cmd === "gh")).toHaveLength(1);
  expect(data.core).toEqual([]);
});

test("closing the session during discovery prevents the next helper call", async () => {
  const { store, runner, host, data } = fixture();
  const exec = host.exec;
  host.exec = async (...args) => {
    const response = await exec(...args);
    data.session = "other";
    return response;
  };
  await runner.tick(await store.save(undefined, watch, before), due);
  expect(data.helpers).toHaveLength(1);
  expect(data.core).toEqual([]);
});

test("session, layout, origin or branch changes during GitHub prevent dispatch and preserve the event", async () => {
  for (const change of [{ session: "other" }, { layout: "other" }, { branch: "other" }, { repo: "Other/Repo" }]) {
    const { store, runner, host, data, read } = fixture();
    data.pulls = [pull(42)];
    const exec = host.exec;
    host.exec = async (...args) => {
      const response = await exec(...args);
      if (args[0] === "gh") {
        Object.assign(data, change);
      }
      return response;
    };
    await runner.tick(await store.save(undefined, watch, before), due);
    const blocked = await read();
    expect(data.core).toEqual([]);
    expect(blocked.active).toBeFalsy();
    expect(blocked.last).toBeNull();
    host.exec = exec;
    Object.assign(data, { layout: "main", session: pr.space, branch: pr.branch, repo: pr.repo });
    await runner.tick(blocked, due + 60_000);
    expect(data.core).toHaveLength(1);
    expect((await read()).last).toBe(42);
  }
});

test("a slow GitHub request does not stall other clocks or queue another copy, and a pause wins", async () => {
  const { store, runner, host, data, read } = fixture();
  const pending = Promise.withResolvers<ReturnType<typeof result>>();
  const exec = host.exec;
  host.exec = async (...args) => {
    const response = await exec(...args);
    return args[0] === "gh" ? pending.promise : response;
  };
  const event = await store.save(undefined, watch, before);
  await store.save(undefined, fields, before);
  await runner.check(() => due);
  await nextTurn();
  expect(data.core).toHaveLength(1);
  const scheduled = await read(1);
  expect(scheduled.last).toBe(day(daily.start));
  await runner.finish(scheduled, "Finished", "t3");
  await runner.check(() => due + 61_000);
  await store.toggle(event, due + 62_000);
  pending.resolve(result([pull(42)]));
  await nextTurn();
  expect(data.helpers.filter(([cmd]) => cmd === "gh")).toHaveLength(1);
  expect(data.core).toHaveLength(1);
  expect(await read()).toMatchObject({ enabled: false, last: null, error: null });
  expect(runner.pending.size).toBe(0);
  expect(data.notices).toHaveLength(1);
});

test("a layout terminal outside the session cannot supply the PR checkout", () => {
  const view = panel({
    spaces: () => [{ active: true, id: "s1" }],
    focused: () => ({ space: "s1", pane: null, terminal: "remote/t1", cwd: fields.cwd }),
  });
  view.newPR({
    notify() {},
    spawn() {
      throw new Error("unexpected discovery");
    },
  });
  expect(view.page.error).toContain("local terminal");
});

test("discovery stops if the session's fallback folder changes between Git calls", async () => {
  const { host, data } = fixture();
  const space = { id: pr.space, active: true, folder: fields.cwd };
  const view = panel({
    spaces: () => [space],
    focused: () => ({ space: pr.space, pane: "p1", terminal: "t1", tab: "tab1", cwd: null }),
    panes: () => [{ pane: "p1", terminal: "t1", tab: "tab1", cwd: null }],
    exec: async (...args: Parameters<typeof host.exec>) => {
      space.folder = "/elsewhere";
      return host.exec(...args);
    },
  });
  const cx = panelTasks();
  view.newPR(cx);
  await cx.next();
  expect(data.helpers).toHaveLength(1);
  expect(view.page.error).toContain("Session changed");
});

test("PR discovery and save use the pane's exact folder even when another agent supplies focus cwd", async () => {
  const { host, store, read } = fixture();
  const cwd = fields.cwd + " ";
  const pane = { pane: "p1", tab: "tab1", terminal: "t1", cwd, branch: pr.branch };
  const view = panel({
    spaces: () => [{ id: pr.space, active: true }],
    focused: () => ({ ...pane, space: pr.space, cwd: "/different" }),
    panes: () => [pane],
    exec: (program: string, args: Array<string>, options: { cwd: string }) => {
      expect(options.cwd).toBe(cwd);
      return host.exec(program, args, { cwd: fields.cwd });
    },
  });
  view.store = store;
  const cx = panelTasks();
  view.newPR(cx);
  await cx.next();
  ok(view.page.kind === "form");
  expect(view.page.branch).toEqual(pr);
  view.inputs.name.state.set_value("Review");
  view.inputs.prompt.state.set_value("Review changes");
  view.save(cx, view.page);
  await cx.next();
  expect(await read()).toMatchObject({ cwd, trigger: pr });
});
