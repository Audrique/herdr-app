import { RuleList } from "../../../defaults/shared/automations/panel/rule-list.ts";
import { fields as formFields, draft, readForm } from "../../../defaults/shared/automations/rule-form.ts";
import { amount, difference } from "../../../defaults/shared/automations/metrics.ts";
import { ok, rejects } from "node:assert/strict";
import { expect, test } from "bun:test";
import { setImmediate as nextTurn } from "node:timers/promises";
import type AutomationRunner from "../../../defaults/mods/automation-runner/main.ts";
import type { Panel } from "../../../defaults/shared/automations/panel/view.ts";
import { mountInstalled } from "../fixtures/mount";
import { urlFor } from "../../../defaults/shared/projects/checkout.ts";
import { listBriefs, readBrief } from "../../../defaults/shared/automations/archive.ts";
import { Rules, validate, command } from "../../../defaults/shared/automations/rules.ts";
import { schedule } from "../../../defaults/shared/automations/calendar.ts";
import { Runner } from "../../../defaults/mods/automation-runner/runner.ts";
import type { Fields, LocalTerminal } from "../../../defaults/types/automations.ts";

const day = (date: string) => Date.parse(date + "T00:00:00Z") / 86_400_000;
const time = (date: string, hour = "09:00") => Date.parse(date + "T" + hour + ":00");
const daily = { kind: "days" as const, start: "2026-01-05", every: 1, time: "09:00" };
const pr = { kind: "pr" as const, space: "s1", repo: "Example/Repo", branch: "topic/fix+test" };
const fields: Fields = {
  name: "Prices",
  cwd: "/fixture/my project",
  agent: "codex",
  prompt: "Compare prices",
  model: "",
  effort: "",
  command: "",
  stop: "",
  trigger: daily,
};
const before = time(daily.start, "08:00");
const due = time(daily.start);
const later = time("2026-01-08", "11:00");

test("one-time tasks run at their local minute or catch up just once", async () => {
  const trigger = { kind: "once" as const, start: daily.start, time: daily.time };
  expect(schedule(trigger, before, null, due - 1)).toEqual({ due: null, next: due });
  for (const now of [due, later]) {
    expect(schedule(trigger, before, null, now)).toEqual({ due: day(daily.start), next: null });
    expect(schedule(trigger, before, day(daily.start), now)).toEqual({ due: null, next: null });
    expect(schedule(trigger, due, null, now)).toEqual({ due: null, next: null });
  }
  const { store } = fixture();
  await rejects(store.save(undefined, { ...fields, trigger }, due), /future/);
  const rule = await store.save(undefined, { ...fields, trigger }, before);
  const updated = await store.save(rule, { ...fields, trigger, name: "Edited" }, later);
  expect(updated.since).toBe(before);
});

test("intervals stay anchored across leap day, long gaps, future starts and clock rollback", () => {
  const every = { ...daily, start: "2024-02-27", every: 2 };
  const initial = time("2024-02-01");
  const leap = day("2024-02-29");
  expect(schedule(every, initial, null, initial)).toEqual({ due: null, next: time(every.start) });
  expect(schedule(every, initial, null, time("2024-03-02", "08:59"))).toEqual({ due: leap, next: time("2024-03-02") });
  expect(schedule(every, initial, leap, time("2024-02-28"))).toEqual({ due: null, next: time("2024-03-02") });
  expect(schedule(every, time("2024-03-03"), null, initial)).toEqual({ due: null, next: time("2024-03-04") });
  const result = schedule(every, initial, leap, later);
  ok(result.due !== null);
  expect((result.due - day(every.start)) % 2).toBe(0);
  expect(day("2026-01-08") - result.due).toBeLessThan(2);
});

test("weekly schedules honor the start, selected days and the resume boundary", () => {
  const weekly = { ...daily, kind: "weekly" as const, days: [2, 4] };
  expect(schedule(weekly, before, null, due)).toEqual({ due: null, next: time("2026-01-06") });
  expect(schedule(weekly, before, null, later - 3 * 3_600_000)).toEqual({
    due: day("2026-01-06"),
    next: time("2026-01-08"),
  });
  expect(schedule(weekly, before, null, later)).toEqual({ due: day("2026-01-08"), next: time("2026-01-13") });
  expect(schedule(weekly, later, null, later)).toEqual({ due: null, next: time("2026-01-13") });
  expect(() => schedule({ ...weekly, days: [] }, before, null, later)).toThrow("weekday");
});

test("local clock time survives DST, including the missing and repeated hour", () => {
  // Bun's test runner may use UTC without an explicit TZ. Keep this
  // timezone change in a separate Bun VM, away from other suites.
  const inputs = [
    [daily, before, null, Date.parse("2026-03-07T09:00:00-05:00")],
    [daily, before, null, Date.parse("2026-10-31T09:00:00-04:00")],
    [{ ...daily, time: "02:30" }, before, null, Date.parse("2026-03-07T09:00:00-05:00")],
    [{ ...daily, time: "01:30" }, before, null, Date.parse("2026-11-01T01:30:00-04:00")],
    [{ ...daily, time: "01:30" }, before, day("2026-11-01"), Date.parse("2026-11-01T01:30:00-05:00")],
  ];
  const url = new URL("../../../defaults/shared/automations/calendar.ts", import.meta.url);
  const code =
    "import {schedule} from " +
    JSON.stringify(url.href) +
    ";console.log(JSON.stringify(" +
    JSON.stringify(inputs) +
    ".map(args=>schedule(...args))))";
  const child = Bun.spawnSync([process.execPath, "-e", code], { env: { ...process.env, TZ: "America/New_York" } });
  expect(child.exitCode).toBe(0);
  const [march, november, missing, first, second] = JSON.parse(child.stdout.toString());
  expect(march.next).toBe(Date.parse("2026-03-08T09:00:00-04:00"));
  expect(november.next).toBe(Date.parse("2026-11-01T09:00:00-05:00"));
  expect(missing.next).toBe(Date.parse("2026-03-08T03:30:00-04:00"));
  expect(first.due).toBe(day("2026-11-01"));
  expect(second).toEqual({ due: null, next: Date.parse("2026-11-02T01:30:00-05:00") });
});

test("bad calendar, checkout and agent fields fail before writing", () => {
  for (const trigger of [
    null,
    { kind: "unknown" },
    { ...daily, start: "2025-02-29" },
    { ...daily, time: "24:00" },
    { ...daily, time: ["09:00"] },
    { ...daily, every: 0 },
    { ...daily, every: 1.5 },
    { ...daily, every: 3651 },
    { ...daily, kind: "weekly", days: [] },
    { ...daily, kind: "weekly", days: [7] },
    { ...pr, space: "" },
    { ...pr, branch: [] },
    { ...pr, repo: "a/.." },
    { ...pr, repo: "a/b?other" },
  ]) {
    expect(() => validate({ ...fields, trigger })).toThrow();
  }
  for (const invalid of [
    { agent: "unknown" },
    { agent: ["pi"] },
    { cwd: "relative" },
    { prompt: " " },
    { stop: "\0" },
  ]) {
    expect(() => validate({ ...fields, ...invalid })).toThrow();
  }
});

test("presets pass model, effort, canonical URL and stop instructions as literal arguments", () => {
  const options = { ...fields, prompt: "-flag $(never run)", model: "model", effort: "high", stop: "Report once" };
  const url = "https://github.com/Example/Repo/pull/42";
  const task = options.prompt + "\n\nPull request: " + url + "\n\nStop when: " + options.stop;
  expect(command(fields)).toEqual(["codex", "--no-daemon", "exec", "--", fields.prompt]);
  expect(command(options, url)).toEqual([
    "codex",
    "--no-daemon",
    "exec",
    "--model",
    "model",
    "-c",
    'model_reasoning_effort="high"',
    "--",
    task,
  ]);
  expect(command({ ...options, agent: "pi" }, url)).toEqual([
    "pi",
    "--print",
    "--model",
    "model",
    "--thinking",
    "high",
    " " + task,
  ]);
  expect(command({ ...options, agent: "claude" }, url)).toEqual([
    "claude",
    "--print",
    "--model",
    "model",
    "--effort",
    "high",
    "--",
    task,
  ]);
});

test("custom argv substitutes once without a shell and requires placeholders for configured options", () => {
  const options = {
    ...fields,
    agent: "custom" as const,
    model: "a {effort}",
    effort: "high",
    prompt: "{model}\n$&",
    command: JSON.stringify(["local-tool", "--model={model}", "{effort}", "{prompt}"]),
  };
  expect(command(options)).toEqual(["local-tool", "--model=a {effort}", "high", "{model}\n$&"]);
  for (const argv of [
    [],
    [""],
    [1],
    ["run", 2],
    ["run", "a\0b"],
    ["{prompt}"],
    ["run", "{prompt}"],
    ["run", "{prompt}", "{model}"],
  ]) {
    expect(() => validate({ ...options, command: JSON.stringify(argv) })).toThrow();
  }
  expect(() => validate({ ...options, command: "program {prompt}" })).toThrow("JSON");
});

const result = (data: unknown) => ({ code: 0, stdout: JSON.stringify(data), stderr: "" });
const file = "/fixture/app/data/automations/rules.json";
function fixture() {
  const data = {
    raw: null as string | null,
    layout: "main",
    ready: true,
    session: pr.space,
    remote: false,
    branch: pr.branch,
    repo: pr.repo,
    pulls: [] as Array<object>,
    live: Array<LocalTerminal>(),
    found: [] as Array<object>,
    info: {} as object,
    writes: 0,
    helpers: [] as Array<Array<string>>,
    checkoutError: "",
    core: [] as Array<Array<string>>,
    notices: [] as Array<object>,
  };
  const host = {
    appHome: () => "/fixture/app",
    shared: () => data.layout,
    machines: () => [
      { name: null, layout: data.ready ? "ready" : "loading" },
      { name: "remote", layout: "ready" },
    ],
    spaces: () => [{ id: data.session, machine: data.remote ? "remote" : null }],
    terminals: () => data.live,
    notify: (notice: object) => data.notices.push(notice),
    readTextFile: async (path: string) => {
      expect(path).toBe(file);
      return data.raw;
    },
    writeTextFile: async (path: string, text: string, expected: string | null) => {
      expect(path).toBe(file);
      if (expected !== data.raw) {
        throw new Error("stale snapshot");
      }
      data.writes++;
      data.raw = text;
    },
    hc: async (args: Array<string>) => {
      data.core.push(args);
      if (args[0] === "run") {
        return result({ text: "private task output" });
      }
      if (args[0] === "ls") {
        return result({ terminals: data.found });
      }
      if (args[0] === "get") {
        return result(data.info);
      }
      throw new Error("unexpected Core request");
    },
    exec: async (program: string, args: Array<string>, options?: { cwd?: string }) => {
      data.helpers.push([program, ...args]);
      if (program === "node") {
        expect(args.slice(0, 2)).toEqual(["/fixture/app/mods/automation-runner/artifacts.mjs", "query"]);
        const request = JSON.parse(args[2]);
        expect(request.action).toBe("prepare");
        if (data.checkoutError) {
          return { code: 78, stdout: "", stderr: data.checkoutError };
        }
        return result({
          runtime: "/bin/node",
          root: "/fixture/agent-artifacts",
          instructions: "Brief for " + request.run.id,
        });
      }
      if (program === "git") {
        expect(options).toEqual({ cwd: fields.cwd });
        const origin = args.join(" ") === "remote get-url origin";
        if (!origin) {
          expect(args).toEqual(["branch", "--show-current"]);
        }
        return { code: 0, stdout: origin ? "git@github.com:" + data.repo + ".git\n" : data.branch + "\n", stderr: "" };
      }
      expect(program).toBe("gh");
      expect(options).toBeUndefined();
      return result(data.pulls);
    },
  };
  const store = new Rules(host);
  const read = async (index = 0) => (await store.read()).rules[index];
  return { data, host, store, read, runner: new Runner(host, store) };
}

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

const watch = { ...fields, trigger: pr, stop: "Report the findings" };
function pull(number: number) {
  return {
    number,
    state: "open",
    created_at: new Date(due).toISOString(),
    title: "never use PR prose",
    body: "never use PR prose",
    html_url: urlFor(pr.repo, number),
    head: { ref: pr.branch, repo: { full_name: pr.repo } },
  };
}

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

test("Pi receives a message, never a flag or file reference, and Codex never waits for stdin", () => {
  for (const prompt of ["plain", "--continue", "@private.txt", "-"]) {
    const argv = command({ ...fields, agent: "pi", prompt });
    expect(argv).toEqual(["pi", "--print", /^[-@]/.test(prompt) ? " " + prompt : prompt]);
  }
  expect(command({ ...fields, prompt: "-" }).at(-1)).toBe(" -");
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

function panel(host: object) {
  const view = mountInstalled<Panel, { notify(): void; spawn?(fn: (cx: object) => Promise<void>): void }>(
    "mods/automations/shared/automations/panel/view.js",
    { View: class {}, ...host },
    { name: "Panel", methods: ["home", "rows", "pick"] },
  );
  view.page = view.home();
  view.list = new RuleList();
  const inputs = Object.fromEntries(
    Object.keys(formFields).map((key) => {
      let text = "";
      return [
        key,
        {
          state: {
            value: () => text,
            set_value: (s: string) => {
              text = s;
            },
          },
        },
      ];
    }),
  );
  Object.assign(view, { inputs, nav: { select() {} } });
  view.shown = () => true;
  return view;
}

function panelTasks() {
  const work: Array<Promise<void>> = [];
  return {
    notify() {},
    spawn(fn: (cx: object) => Promise<void>) {
      work.push(fn(this));
    },
    next() {
      const job = work.shift();
      ok(job, "Expected a queued panel task");
      return job;
    },
  };
}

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

test("a new schedule defaults to the local pane folder even when focus reports a different cwd", () => {
  const pane = { pane: "p1", tab: "tab1", terminal: "t1", cwd: fields.cwd };
  const view = panel({
    spaces: () => [{ id: pr.space, active: true, folder: "/project" }],
    focused: () => ({ ...pane, space: pr.space, cwd: "/different" }),
    panes: () => [pane],
  });
  view.edit({ notify() {} });
  expect(view.inputs.cwd.state.value()).toBe(fields.cwd);
});

test("a remote pane cannot supply a local PR checkout or schedule folder", () => {
  const pane = { pane: "p1", tab: "tab1", terminal: "peer/t1", cwd: "/remote" };
  const view = panel({
    spaces: () => [{ id: pr.space, active: true, folder: "/project" }],
    focused: () => ({ ...pane, space: pr.space }),
    panes: () => [pane],
  });
  const cx = { notify() {} };
  view.newPR(cx);
  expect(view.page.error).toContain("local terminal");
  view.edit(cx);
  expect(view.inputs.cwd.state.value()).toBe("/project");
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

test("switching schedules cannot retain stale repeat options or mutate the saved rule", async () => {
  const { store } = fixture();
  const saved = await store.save(
    undefined,
    { ...fields, trigger: { kind: "weekly", start: daily.start, time: daily.time, days: [1, 4] } },
    before,
  );
  const { form, initial } = draft("/other", saved);
  form.days.push(6);
  form.mode = "once";
  const updated = readForm(form, (key) => initial[key]);
  expect(updated.trigger).toEqual({ kind: "once", start: daily.start, time: daily.time });
  expect(updated.cwd).toBe(fields.cwd);
  expect(saved.trigger).toMatchObject({ days: [1, 4] });
  form.mode = "days";
  initial.every = " 3 ";
  expect(readForm(form, (key) => initial[key]).trigger).toEqual({ ...daily, every: 3 });
});

test("cycling and choosing an option share the same rule draft", () => {
  const view = panel({ spaces: () => [], home: () => fields.cwd });
  const cx = { notify() {} };
  view.edit(cx);
  const form = view.page;
  ok(form.kind === "form");
  const pick = (id: string, key?: string) => {
    const p = view.page;
    p.selection.reconcile(view.rows(p), p.at);
    view.pick(p, cx, id, key);
  };
  pick("agent", "right");
  expect(form.agent).toBe("pi");
  pick("agent");
  expect(view.page.kind).toBe("options");
  pick("custom");
  expect(view.page).toBe(form);
  expect(form.agent).toBe("custom");
  expect(view.rows(form).some((row) => row.id === "command")).toBe(true);
  pick("mode");
  pick("weekly");
  expect(view.page).toBe(form);
  expect(form.mode).toBe("weekly");
  expect(view.rows(form).some((row) => row.id === "days")).toBe(true);
});
