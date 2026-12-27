import { ok, rejects } from "node:assert/strict";
import { expect, test } from "bun:test";
import { setImmediate as nextTurn } from "node:timers/promises";
import { Rules, command } from "../../../../defaults/shared/automations/rules.ts";
import { Runner } from "../../../../defaults/mods/automation-runner/runner.ts";
import { before, daily, day, due, fields, fixture, later, pr, pull, result, watch } from "./fixtures";

test("unreadable or corrupt records cannot hang the calendar or overwrite the shared file", async () => {
  const { store, data } = fixture();
  const valid = await store.save(undefined, fields, before);
  for (const patch of [
    { id: null },
    { revision: [] },
    { since: 1e30 },
    { last: "60000" },
    { last: 1e30 },
    { last: -1 },
    { trigger: { ...daily, kind: "weekly", days: [] } },
    { history: [null] },
    { active: { id: "run", started: "never" } },
  ]) {
    data.raw = JSON.stringify({ version: 1, rules: [{ ...valid, ...patch }] });
    await rejects(store.read());
  }
  for (const bad of ["{", "[]", JSON.stringify({ version: 1, rules: [valid, valid] })]) {
    data.raw = bad;
    await rejects(store.toggle(valid, later));
    expect(data.raw).toBe(bad);
  }
  expect(data.writes).toBe(1);
});

test("edits from either panel preserve a concurrent run and reject stale edits, deletes and manual launches", async () => {
  const { store, host, runner, read } = fixture();
  const other = new Rules(host);
  const rule = await store.save(undefined, fields, before);
  await runner.tick(rule, due);
  const active = await read();
  const edited = await other.save(rule, { ...rule, name: "New name" }, later);
  ok(active.active);
  expect(edited.active).toEqual(active.active);
  expect(edited.last).toBe(day(daily.start));
  await rejects(store.save(rule, fields, later), /changed/);
  await rejects(store.remove(rule), /changed/);
  await rejects(runner.launch(rule, null, later), /changed/);
  await rejects(store.remove(edited), /finish/);
  await runner.finish(active, "Finished", "t1");
  const done = await read();
  expect(done.name).toBe("New name");
  expect(done.history[0].id).toBe(active.active.id);
  const reset = await store.save(done, { ...done, trigger: { ...daily, every: 3 } }, later);
  expect(reset).toMatchObject({ since: later, last: null, history: done.history });
  await other.remove(reset);
  expect(await read()).toBeUndefined();
});

test("manual runs work while paused, leave the schedule alone and cannot overlap", async () => {
  const { store, runner, read, data } = fixture();
  const paused = await store.toggle(await store.save(undefined, fields, before), before);
  await runner.check(() => later);
  expect(data.core).toEqual([]);
  await runner.launch(paused, null, later);
  await rejects(runner.launch(paused, null, later), /Already running/);
  const run = await read();
  ok(run.active);
  expect(run).toMatchObject({ enabled: false, last: null, active: { reason: "Manual" } });
  expect(data.core).toEqual([
    [
      "run",
      "--json",
      "--bg",
      "--no-parent",
      "--no-notify",
      "--name",
      "auto-" + run.active.id,
      "--cwd",
      fields.cwd,
      "--label",
      "herdr.automation=" + run.active.id,
      "--",
      "/bin/node",
      "/fixture/app/mods/automation-runner/artifacts.mjs",
      "run",
      JSON.stringify({
        root: "/fixture/agent-artifacts",
        run: { taskId: run.id, task: fields.name, id: run.active.id, started: later },
      }),
      ...command(fields, undefined, "Brief for " + run.active.id),
    ],
  ]);
  await runner.finish(run, "Finished", "t1");
  const resumed = await store.toggle(await read(), later);
  await runner.tick(resumed, later);
  expect(data.core).toHaveLength(1);
  expect((await read()).history[0].reason).toBe("Manual");
});

test("concurrent due clocks serialize claims and catch up only their latest slots", async () => {
  const { host, store, runner, read, data } = fixture();
  const first = await store.save(undefined, fields, before);
  const second = await store.save(undefined, { ...fields, name: "Other" }, before);
  await Promise.all([runner.tick(first, later), runner.tick(second, later), runner.tick(first, later)]);
  expect(data.core).toHaveLength(2);
  for (const index of [0, 1]) {
    const running = await read(index);
    expect(running.last).toBe(day("2026-01-08"));
    await runner.finish(running, "Finished", "t" + index);
    await new Runner(host, store).tick(await read(index), later);
  }
  expect(data.core).toHaveLength(2);
  expect(data.raw).not.toContain("private task output");
});

test("competing owners cannot launch before an accepted stale-snapshot write", async () => {
  const { store, runner, host, data } = fixture();
  const rule = await store.save(undefined, fields, before);
  const another = new Runner(host, new Rules(host));
  const result = await Promise.allSettled([runner.tick(rule, due), another.tick(rule, due)]);
  expect(result.filter((r) => r.status === "rejected")).toHaveLength(1);
  await another.tick(rule, due);
  expect(data.core).toHaveLength(1);
});

test("a pause or layout switch while persisting a claim cancels before Core launch", async () => {
  for (const pause of [true, false]) {
    const { store, host, runner, data, read } = fixture();
    const rule = await store.save(undefined, fields, before);
    const write = host.writeTextFile;
    host.writeTextFile = async (...args) => {
      await write(...args);
      host.writeTextFile = write;
      if (pause) {
        await new Rules(host).toggle(rule, due + 1);
      } else {
        data.layout = "away";
      }
    };
    await runner.tick(rule, due);
    expect(data.core).toEqual([]);
    expect(await read()).toMatchObject({ enabled: !pause, active: null, last: null });
  }
});

test("a late Core result can complete a paused run, never a replacement run", async () => {
  const { store, runner, host, data, read } = fixture();
  const rule = await store.save(undefined, fields, before);
  await runner.tick(rule, due);
  const original = await read();
  ok(original.active);
  const pending = Promise.withResolvers<ReturnType<typeof result>>();
  const hc = host.hc;
  host.hc = () => pending.promise;
  const tick = runner.tick(original, later);
  await store.toggle(original, later);
  pending.resolve(
    result({ terminals: [{ name: "auto-" + original.active.id, state: "finished", address: "t5", exit_code: 3 }] }),
  );
  await tick;
  const paused = await read();
  expect(paused).toMatchObject({ enabled: false, active: null });
  expect(paused.history[0].status).toContain("Failed");
  host.hc = hc;
  await runner.launch(paused, null, later);
  await runner.finish(original, "Finished", "t6");
  const replacement = await read();
  ok(replacement.active);
  expect(replacement.active.id).not.toBe(original.active.id);
  expect(data.notices).toHaveLength(1);
});

test("a concurrent panel write cannot strand a cancelled PR claim", async () => {
  const { host, store, runner, read, data } = fixture();
  const rule = await store.save(undefined, watch, before);
  const other = await store.save(undefined, fields, before);
  data.pulls = [pull(42)];
  const write = host.writeTextFile;
  host.writeTextFile = async (...args) => {
    const next = JSON.parse(args[1]).rules[0];
    if (next.active) {
      data.branch = "elsewhere";
    } else {
      host.writeTextFile = write;
      await new Rules(host).toggle(other, due);
    }
    await write(...args);
  };
  await runner.tick(rule, due);
  expect(await read()).toMatchObject({ last: null, active: null });
  expect((await read(1)).enabled).toBe(false);
  data.branch = pr.branch;
  await runner.tick(await read(), due + 60_000);
  expect(data.core).toHaveLength(1);
});

test("sleep during a claim cannot replay an older occurrence on wake", async () => {
  const { host, store, data, read } = fixture();
  let now = due;
  const runner = new Runner(host, store);
  await store.save(undefined, { ...fields, trigger: { ...daily, every: 2 } }, before);
  const write = host.writeTextFile;
  host.writeTextFile = async (...args) => {
    await write(...args);
    now = later;
  };
  for (let i = 0; i < 2; i++) {
    await runner.check(() => now);
    await nextTurn();
  }
  expect((await read()).last).toBe(day("2026-01-07"));
  expect((await read()).active?.started).toBe(later);
  expect(data.core).toHaveLength(1);
});
