import { RuleList } from "../../../../defaults/shared/automations/panel/rule-list.ts";
import { ok, rejects } from "node:assert/strict";
import { expect, test } from "bun:test";
import { listBriefs, readBrief } from "../../../../defaults/shared/automations/archive.ts";
import { Rules } from "../../../../defaults/shared/automations/rules.ts";
import { Runner } from "../../../../defaults/mods/automation-runner/runner.ts";
import { before, daily, day, due, fields, fixture, later, panel, panelTasks, result, time } from "./fixtures";

test("a missing archive releases the slot, waits one minute and retries only the affected task", async () => {
  const { store, data, runner, read } = fixture();
  const rule = await store.save(undefined, fields, before);
  data.checkoutError = "Missing agent-artifacts";
  await rejects(runner.tick(rule, due), /agent-artifacts/);
  expect(await read()).toMatchObject({
    active: null,
    last: null,
    history: [],
    error: "Error: Missing agent-artifacts",
  });
  expect(data.core).toEqual([]);
  await runner.tick(await read(), due + 59_999);
  expect(data.helpers).toHaveLength(1);
  data.checkoutError = "";
  await runner.tick(await read(), due + 60_000);
  expect(data.helpers).toHaveLength(2);
  expect(data.core).toHaveLength(1);
  const saved = await read();
  expect(saved).toMatchObject({ error: null, last: day(daily.start), active: { reason: "Scheduled" } });
  const { run } = JSON.parse(data.helpers[1][3]);
  ok(saved.active);
  expect(run).toEqual({ taskId: rule.id, task: fields.name, id: saved.active.id, started: due + 60_000 });
  expect(data.core[0].at(-1)).toBe(fields.prompt + "\n\nBrief for " + run.id);
});

test("a malformed Brief launch cannot choose a Core command or consume the slot", async () => {
  const { store, host, data, runner, read } = fixture();
  const rule = await store.save(undefined, fields, before);
  host.exec = async () => result({ prefix: ["unrelated"], instructions: "unexpected" });
  await rejects(runner.tick(rule, due), /Invalid Brief launch/);
  expect(data.core).toEqual([]);
  expect(await read()).toMatchObject({ active: null, last: null });
});

test("incomplete reports are rejected before watch registration or rendering", async () => {
  const { host } = fixture();
  host.exec = async () => result({ root: "/unrelated", items: [{}], path: "foo" });
  await rejects(listBriefs(host, undefined, 0), /Invalid Brief list/);
  await rejects(readBrief(host, "foo"), /Invalid Brief/);
});

test("a live labelled terminal skips one missed slot, including on restart, without polling Core", async () => {
  const { store, runner, host, read, data } = fixture();
  await runner.tick(await store.save(undefined, fields, before), due);
  const { active } = await read();
  ok(active);
  data.live = [{ address: "t1", state: "live", name: "auto-" + active.id, labels: { "herdr.automation": active.id } }];
  for (let i = 0; i < 2; i++) {
    await new Runner(host, new Rules(host)).tick(await read(), later);
  }
  const skipped = await read();
  expect(skipped.last).toBe(day("2026-01-08"));
  expect(skipped.history).toHaveLength(1);
  expect(skipped.history[0].status).toContain("Skipped");
  expect(skipped.active).toEqual(active);
  expect(data.core).toHaveLength(1);
});

test("reopening uses a verified Core finish time to skip overlaps and still catch up a later slot", async () => {
  for (const [finished, launches] of [
    [time("2026-01-08"), 1],
    [time("2026-01-07", "10:00"), 2],
    [0, 1],
  ]) {
    const { store, runner, host, read, data } = fixture();
    await runner.tick(await store.save(undefined, fields, before), due);
    const { active } = await read();
    ok(active);
    const name = "auto-" + active.id;
    data.found = [{ name, state: "finished", address: "t9", exit_code: 0 }];
    data.info = { name, finished_ms: finished, labels: { "herdr.automation": active.id } };
    await new Runner(host, new Rules(host)).tick(await read(), later);
    const done = await read();
    expect(done.history[0]).toMatchObject({ id: active.id, address: "t9", status: "Finished" });
    expect(done.history[1].status).toContain("Skipped");
    expect(done.last).toBe(day("2026-01-08"));
    expect(data.core.slice(1, 3)).toEqual([
      ["ls", "--all", "--json", "--label", "herdr.automation=" + active.id],
      ["get", "--json", "t9"],
    ]);
    expect(data.core.filter(([cmd]) => cmd === "run")).toHaveLength(launches);
  }
});

test("a timeout retains the claim until the missing-terminal grace period expires", async () => {
  const { store, runner, host, read, data } = fixture();
  const hc = host.hc;
  host.hc = async (args) => {
    const response = await hc(args);
    if (args[0] === "run") {
      throw new Error("timeout");
    }
    return response;
  };
  await rejects(runner.tick(await store.save(undefined, fields, before), due), /confirm/);
  await runner.tick(await read(), due + 30_000);
  expect((await read()).active).toBeTruthy();
  await runner.tick(await read(), due + 61_000);
  expect((await read()).history[0].status).toBe("Run unavailable");
  expect(data.core.filter(([cmd]) => cmd === "run")).toHaveLength(1);
});

test("failed launches keep only the latest ten run records and never copy command output", async () => {
  const { store, runner, host, read, data } = fixture();
  host.hc = async () => ({ code: 1, stdout: "private output", stderr: "private diagnostic" });
  const rule = await store.save(undefined, fields, before);
  for (let i = 0; i < 12; i++) {
    await runner.launch(rule, null, due + i);
  }
  const { history, active } = await read();
  expect(active).toBeNull();
  expect(history).toHaveLength(10);
  expect(history[0].started).toBe(due + 11);
  expect(history[9].started).toBe(due + 2);
  expect(history[0].status).toContain("Start failed");
  expect(data.raw).not.toContain("private");
});

test("a missing terminal during launch grace does not prove a schedule overlap", async () => {
  const { store, runner, host, read, data } = fixture();
  const rule = await store.save(undefined, fields, before);
  await runner.launch(rule, null, due - 20_000);
  const { active } = await read();
  ok(active);
  const reopened = new Runner(host, new Rules(host));
  await reopened.tick(await read(), due);
  expect((await read()).last).toBeNull();
  const name = "auto-" + active.id;
  data.found = [{ name, state: "finished", address: "t5", exit_code: 0 }];
  data.info = { name, finished_ms: due - 1000, labels: { "herdr.automation": active.id } };
  await reopened.tick(await read(), due + 5000);
  expect(data.core.filter(([cmd]) => cmd === "run")).toHaveLength(2);
  expect((await read()).active?.reason).toBe("Scheduled");
});

test("a signalled Core helper leaves an uncertain launch claimed across restart", async () => {
  const { store, runner, host, read, data } = fixture();
  const hc = host.hc;
  host.hc = async (args) => ({ ...(await hc(args)), code: -1 });
  await rejects(runner.tick(await store.save(undefined, fields, before), due), /confirm/);
  const rule = await read();
  ok(rule.active);
  host.hc = hc;
  data.live = [
    { address: "t1", name: "auto-" + rule.active.id, state: "live", labels: { "herdr.automation": rule.active.id } },
  ];
  await new Runner(host, new Rules(host)).tick(rule, later);
  await rejects(runner.launch(await read(), null, later), /Already running/);
  expect(data.core).toHaveLength(1);
});

test("incomplete Core listings keep the running claim and never start another terminal", async () => {
  const { store, runner, data, read } = fixture();
  await runner.tick(await store.save(undefined, fields, before), due);
  const rule = await read();
  ok(rule.active);
  data.found = [{ address: "t2" }];
  await rejects(runner.tick(rule, later), /terminal record/);
  expect((await read()).active).toEqual(rule.active);
  expect(data.core.filter(([op]) => op === "run")).toHaveLength(1);
});

test("a renamed local run still blocks overlap and exposes output after restart", async () => {
  const { store, runner, host, read, data } = fixture();
  await runner.tick(await store.save(undefined, fields, before), due);
  const rule = await read();
  ok(rule.active);
  const labels = { "herdr.automation": rule.active.id };
  const local = { address: "t9", state: "live", name: "renamed", labels };
  data.found = [local];
  await new Runner(host, new Rules(host)).tick(rule, later);
  expect((await read()).active).toEqual(rule.active);
  await rejects(runner.launch(await read(), null, later), /Already running/);
  data.live = [local];
  const view = panel(host);
  view.list = new RuleList([rule]);
  const live = view.rows({ ...view.home(), kind: "detail", id: rule.id }).find((row) => row.tag === "Output ›");
  expect(live?.action).toBeFunction();
  data.live = [];
  data.found = [{ ...local, state: "finished", exit_code: 0 }];
  await runner.tick(await read(), later);
  expect((await read()).history[0]).toMatchObject({ status: "Finished", address: "t9" });
  expect(data.core.filter(([cmd]) => cmd === "run")).toHaveLength(1);
});

test("a matching remote terminal cannot mask a finished local run or consume its next slot", async () => {
  const { store, runner, read, data } = fixture();
  await runner.tick(await store.save(undefined, fields, before), due);
  const rule = await read();
  ok(rule.active);
  const name = "auto-" + rule.active.id;
  const labels = { "herdr.automation": rule.active.id };
  data.live = [{ address: "peer/t9", name, labels, state: "live" }];
  data.found = [...data.live, { address: "t9", name, labels, state: "finished", exit_code: 0 }];
  data.info = { name, labels, finished_ms: due + 1000 };
  await runner.tick(rule, later);
  expect((await read()).history[0]).toMatchObject({ status: "Finished", address: "t9" });
  expect(data.core.filter(([cmd]) => cmd === "run")).toHaveLength(2);
});

test("a reused local address with another run label never supplies output", async () => {
  const view = panel({
    hc: async (args: Array<string>) => {
      expect(args).toEqual(["get", "--json", "t7"]);
      return result({ name: "auto-run", labels: { "herdr.automation": "different" } });
    },
  });
  const cx = panelTasks();
  view.output(cx, { address: "t7", id: "run" });
  await cx.next();
  expect(view.page.error).toContain("no longer available");
});
