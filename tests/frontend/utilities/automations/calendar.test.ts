import { ok, rejects } from "node:assert/strict";
import { expect, test } from "bun:test";
import { schedule } from "../../../../defaults/shared/automations/calendar.ts";
import { before, daily, day, due, fields, fixture, later, time } from "./fixtures";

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
  const url = new URL("../../../../defaults/shared/automations/calendar.ts", import.meta.url);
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
