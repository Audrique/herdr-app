import type { Calendar, Trigger } from "../../types/automations.js";
// The two panels and the background view share one file. Keep dates as local
// calendar days. Adding 24 hours to an instant shifts the hour across DST.
const DAY = 86_400_000;
const pad = (n: number) => String(n).padStart(2, "0");
export function date(ms: number) {
  const d = new Date(ms);
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}
export function stamp(ms: number) {
  const d = new Date(ms);
  return `${date(ms)} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}
export const ordinal = (day: string) => Date.parse(day + "T00:00:00Z") / DAY;
export function validDate(day: string) {
  return (
    /^\d{4}-\d\d-\d\d$/.test(day) &&
    day >= "1970" &&
    Number.isFinite(ordinal(day)) &&
    new Date(ordinal(day) * DAY).toISOString().slice(0, 10) === day
  );
}

export function at(day: number, time: string) {
  const d = new Date(day * DAY);
  const [h, m] = time.split(":").map(Number);
  return new Date(d.getUTCFullYear(), d.getUTCMonth(), d.getUTCDate(), h, m).getTime();
}

function selected(t: Calendar, day: number, direction: number) {
  if (t.kind !== "weekly") {
    return day;
  }
  for (let i = 0; i < 7; i++, day += direction) {
    if (t.days.includes(new Date(day * DAY).getUTCDay())) {
      return day;
    }
  }
  throw new Error("Choose at least one weekday.");
}

export function schedule(t: Calendar, since: number, last: number | null | undefined, now: number) {
  const first = ordinal(t.start);
  if (t.kind === "once") {
    const when = at(first, t.time);
    const pending = (last ?? -1) < first && when > since;
    return { due: pending && when <= now ? first : null, next: pending && when > now ? when : null };
  }
  const today = ordinal(date(now));
  const step = t.kind === "days" ? t.every : 1;
  let day = first + Math.floor((today - first) / step) * step;
  if (at(day, t.time) > now) {
    day -= step;
  }
  day = selected(t, day, -1);
  const due = day >= first && day > (last ?? -1) && at(day, t.time) > since ? day : null;

  // Jump directly to the lower bound, even after a clock rollback. Never
  // walk the calendar to reach a timestamp read from disk.
  const after = Math.max(now, since);
  const from = Math.max(first, (last ?? -1) + 1, ordinal(date(after)));
  let next = first + Math.ceil((from - first) / step) * step;
  if (at(next, t.time) <= after) {
    next += step;
  }
  return { due, next: at(selected(t, next, 1), t.time) };
}

export const weekdays = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
export function describe(t: Trigger) {
  if (t.kind === "pr") {
    return `${t.repo} · ${t.branch}`;
  }
  if (t.kind === "weekly") {
    return t.days.map((i) => weekdays[i]).join(", ") + " at " + t.time;
  }
  if (t.kind === "once") {
    return `${t.start} at ${t.time}`;
  }
  return `${t.every === 1 ? "Daily" : "Every " + t.every + " days"} at ${t.time}`;
}
