import type { Branch, Calendar, Fields, Rule, Agent, Trigger } from "../../types/automations.js";
import { date } from "./calendar.js";

export interface Draft {
  rule?: Rule;
  branch?: Branch;
  mode: Calendar["kind"];
  days: Array<number>;
  agent: Agent;
}
export type Field = keyof typeof fields;
export const fields = {
  name: ["Name", "e.g. Compare computer prices"],
  prompt: ["Instructions", "What should the agent do?"],
  every: ["Repeat every (days)", "1"],
  start: ["Start date", "YYYY-MM-DD"],
  time: ["Local time", "HH:MM"],
  cwd: ["Working folder", "Absolute local path"],
  command: ["Command and arguments", '["agent", "--print", "{prompt}"]'],
  model: ["Model", "Agent default"],
  effort: ["Reasoning effort", "Agent default"],
  stop: ["Stop when", "Optional instruction for the agent"],
};

export function draft(cwd: string, rule?: Rule, trigger?: Branch) {
  const saved = rule?.trigger ?? trigger;
  const calendar = saved?.kind === "pr" ? undefined : saved;
  const form: Draft = {
    rule,
    branch: saved?.kind === "pr" ? saved : undefined,
    mode: calendar?.kind ?? "days",
    days: calendar?.kind === "weekly" ? [...calendar.days] : [1, 2, 3, 4, 5],
    agent: rule?.agent ?? "codex",
  };
  const initial: Record<Field, string> = {
    name: rule?.name ?? "",
    prompt: rule?.prompt ?? "",
    cwd: rule?.cwd ?? cwd,
    command: rule?.command ?? "",
    model: rule?.model ?? "",
    effort: rule?.effort ?? "",
    stop: rule?.stop ?? "",
    start: calendar?.start ?? date(Date.now()),
    every: String(calendar?.kind === "days" ? calendar.every : 1),
    time: calendar?.time ?? "09:00",
  };
  return { form, initial };
}

function triggerFor(form: Draft, value: (key: Field) => string): Trigger {
  if (form.branch) {
    return form.branch;
  }
  const clock = { start: value("start"), time: value("time") };
  switch (form.mode) {
    case "weekly":
      return { ...clock, kind: "weekly", days: form.days };
    case "days":
      return { ...clock, kind: "days", every: Number(value("every")) };
    case "once":
      return { ...clock, kind: "once" };
  }
}

export function readForm(form: Draft, read: (key: Field) => string): Fields {
  const value = (key: Field) => read(key).trim();
  return {
    name: value("name"),
    prompt: value("prompt"),
    cwd: read("cwd"),
    agent: form.agent,
    model: value("model"),
    effort: value("effort"),
    stop: value("stop"),
    command: form.agent === "custom" ? value("command") : "",
    trigger: triggerFor(form, value),
  };
}
