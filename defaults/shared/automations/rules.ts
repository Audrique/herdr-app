import type { Host, Calendar, Trigger, Fields, Run, Rule, LocalTerminal } from "../../types/automations.js";

type ChangeResult = Rule | null | undefined;
type Change = (current: Rule | undefined) => ChangeResult;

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
const ordinal = (day: string) => Date.parse(day + "T00:00:00Z") / DAY;
function at(day: number, time: string) {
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
    const pending = (last == null || last < first) && when > since;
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

export function command(r: Fields, url?: string, brief?: string) {
  const { agent, model, effort, prompt, stop } = r;
  const task = [prompt, url && `Pull request: ${url}`, stop && `Stop when: ${stop}`, brief]
    .filter(Boolean)
    .join("\n\n");
  if (agent === "custom") {
    let argv: unknown;
    try {
      if (typeof r.command === "string") {
        argv = JSON.parse(r.command);
      }
    } catch {}
    if (
      !Array.isArray(argv) ||
      !argv.length ||
      argv.some((a) => typeof a !== "string" || a.includes("\0")) ||
      !argv[0].trim()
    ) {
      throw new Error('Use a JSON argument list, e.g. ["my-agent", "--print", "{prompt}"].');
    }
    const [program, ...args] = argv as Array<string>;
    if (!args.some((a) => a.includes("{prompt}"))) {
      throw new Error("Include {prompt} in an argument.");
    }
    if (model && !args.some((a) => a.includes("{model}"))) {
      throw new Error("Include {model} in an argument or clear Model.");
    }
    if (effort && !args.some((a) => a.includes("{effort}"))) {
      throw new Error("Include {effort} in an argument or clear Reasoning.");
    }
    return [
      program,
      ...args.map((a) =>
        a.replaceAll(
          /\{(prompt|model|effort)\}/g,
          (_, key: "prompt" | "model" | "effort") => ({ prompt: task, model, effort })[key],
        ),
      ),
    ];
  }
  const argv = { codex: ["codex", "--no-daemon", "exec"], pi: ["pi", "--print"], claude: ["claude", "--print"] }[agent];
  if (!Array.isArray(argv)) {
    throw new Error("Choose an agent.");
  }
  if (model) {
    argv.push("--model", model);
  }
  if (effort) {
    if (agent === "codex") {
      argv.push("-c", "model_reasoning_effort=" + JSON.stringify(effort));
    } else {
      argv.push(agent === "pi" ? "--thinking" : "--effort", effort);
    }
  }
  // Pi parses "--" as an unknown option and @path as a file attachment.
  // Codex treats a lone dash as a request to read stdin.
  if (agent === "pi") {
    return [...argv, /^[-@]/.test(task) ? " " + task : task];
  }
  return [...argv, "--", agent === "codex" && task === "-" ? " -" : task];
}

export function validate(r: Fields) {
  for (const key of ["name", "cwd", "prompt", "model", "effort", "stop", "agent"] as const) {
    if (typeof r[key] !== "string" || r[key].includes("\0")) {
      throw new Error("Invalid " + key);
    }
  }
  if (!r.name.trim() || !r.prompt.trim()) {
    throw new Error("Enter a name and instructions.");
  }
  if (!/^(?:\/|[a-z]:[\\/])/i.test(r.cwd)) {
    throw new Error("Choose an absolute local folder.");
  }
  command(r);
  const t = r.trigger;
  if (!t) {
    throw new Error("Unknown trigger.");
  }
  if (t.kind === "pr") {
    if (
      [t.space, t.branch, t.repo].some((s) => typeof s !== "string" || !s.trim() || s.includes("\0")) ||
      !/^[a-z0-9-]+\/[a-z0-9_.-]+$/i.test(t.repo) ||
      /\/\.{1,2}$/.test(t.repo)
    ) {
      throw new Error("Select a local session on a GitHub branch.");
    }
    return;
  }
  if (
    t.kind === "weekly" &&
    (!Array.isArray(t.days) || !t.days.length || t.days.some((n) => !Number.isInteger(n) || !weekdays[n]))
  ) {
    throw new Error("Choose at least one weekday.");
  }
  if (!["once", "days", "weekly"].includes(t.kind)) {
    throw new Error("Unknown trigger.");
  }
  if (
    typeof t.start !== "string" ||
    !/^\d{4}-\d\d-\d\d$/.test(t.start) ||
    !Number.isFinite(ordinal(t.start)) ||
    new Date(ordinal(t.start) * DAY).toISOString().slice(0, 10) !== t.start ||
    t.start < "1970"
  ) {
    throw new Error("Enter a date as YYYY-MM-DD.");
  }
  if (typeof t.time !== "string" || !/^([01]\d|2[0-3]):[0-5]\d$/.test(t.time)) {
    throw new Error("Enter local time as HH:MM.");
  }
  if (t.kind === "days" && (!Number.isInteger(t.every) || t.every < 1 || t.every > 3650)) {
    throw new Error("Enter 1 to 3650 days.");
  }
}

export const token = () => Date.now().toString(36) + "-" + Math.random().toString(36).slice(2, 12);

// Core names can change. Only a local terminal carrying this run's label
// can block another launch or supply output to the panel.
export function localRun(t: LocalTerminal, id: string, labelFiltered = false) {
  if (!/^t[0-9a-z]+$/.test(t.address)) {
    return false;
  }
  // A filtered ls can omit the label map. Keep the original name check
  // for those records only, never for the unfiltered desktop snapshot.
  if (labelFiltered && t.labels == null) {
    return t.name === "auto-" + id;
  }
  return t.labels?.["herdr.automation"] === id;
}

const validId = (id: string) => typeof id === "string" && /^[a-z0-9-]{1,24}$/.test(id);
const timestamp = (ms: number) => Number.isSafeInteger(ms) && ms >= 0 && ms < Date.UTC(10_000, 0, 1);
function validRun(run: Run) {
  return validId(run?.id) && timestamp(run.started) && typeof run.reason === "string";
}

export class RuleChanged extends Error {}

export class Rules {
  declare host: Host;
  declare path: string;
  declare queue?: Promise<ChangeResult>;

  constructor(host: Host) {
    this.host = host;
    this.path = host.appHome() + "/data/automations/rules.json";
  }
  async read(): Promise<{ raw: string | null; rules: Array<Rule> }> {
    const raw = await this.host.readTextFile(this.path);
    if (raw === null) {
      return { raw, rules: [] };
    }
    const data = JSON.parse(raw) as { version: number; rules: Array<Rule> };
    if (data?.version !== 1 || !Array.isArray(data.rules)) {
      throw new Error("Unknown rules file format.");
    }
    const ids = new Set<string>();
    for (const r of data.rules) {
      if (
        !validId(r?.id) ||
        ids.has(r.id) ||
        !validId(r.revision) ||
        !timestamp(r.since) ||
        (r.last != null &&
          (!Number.isSafeInteger(r.last) ||
            (r.trigger?.kind === "pr" ? r.last < 1 : r.last < 0 || r.last > ordinal("9999-12-31")))) ||
        typeof r.enabled !== "boolean" ||
        (r.error != null && typeof r.error !== "string") ||
        (r.active != null && !validRun(r.active)) ||
        !Array.isArray(r.history) ||
        r.history.some(
          (run) =>
            !validRun(run) ||
            typeof run.status !== "string" ||
            (run.address != null && !/^t[0-9a-z]+$/.test(run.address)),
        )
      ) {
        throw new Error("Invalid rule record.");
      }
      ids.add(r.id);
      validate(r);
    }
    return { raw, rules: data.rules };
  }

  // Read again at the moment of mutation. A launch or a pause may have
  // changed the record while a user was editing or GitHub was answering.
  update(expected: Rule, change: (current: Rule) => ChangeResult, runId?: string): Promise<ChangeResult>;
  update(expected: Rule | null | undefined, change: Change, runId?: string): Promise<ChangeResult>;
  update(expected: Rule | null | undefined, change: Change | ((current: Rule) => ChangeResult), runId?: string) {
    // Independent clocks can be due together. Serialize just the short
    // read-modify-write step within this owner, never the network or agent.
    const save = () => this.commit(expected, change as Change, runId);
    this.queue = (this.queue ?? Promise.resolve()).then(save, save);
    return this.queue;
  }

  async commit(expected: Rule | null | undefined, change: Change, runId?: string, retries = 2): Promise<ChangeResult> {
    const { rules, raw } = await this.read();
    const current = rules.find((r) => r.id === expected?.id);
    // Completing a run belongs to that run even if a concurrent edit or
    // pause changed its rule. A late reply cannot finish a replacement.
    if (runId != null) {
      if (current?.active?.id !== runId) {
        return;
      }
    } else if (expected && (!current || current.revision !== expected.revision)) {
      throw new RuleChanged("Rule changed. Reopen it and try again.");
    }
    const result = change(current);
    if (result === undefined) {
      return;
    }
    if (current) {
      rules.splice(rules.indexOf(current), 1, ...(result ? [result] : []));
    } else {
      rules.push(result!);
    }
    try {
      await this.host.writeTextFile(this.path, JSON.stringify({ version: 1, rules }, null, 2), raw);
    } catch (error) {
      // Cancellation and completion have no next tick to retry them. Rebase
      // only these run-scoped writes, checking the active id again each time.
      if (runId == null || !retries || (await this.host.readTextFile(this.path)) === raw) {
        throw error;
      }
      return this.commit(expected, change, runId, retries - 1);
    }
    return result;
  }

  save(previous: Rule | undefined, fields: Fields, now: number) {
    validate(fields);
    return this.update(previous, (current) => {
      const { name, cwd, agent, model, effort, prompt, stop, command, trigger } = fields;
      const reset = JSON.stringify(current?.trigger) !== JSON.stringify(trigger);
      if (reset && trigger.kind === "once" && at(ordinal(trigger.start), trigger.time) <= now) {
        throw new Error("Choose a future time for a one-time task.");
      }
      return {
        ...(current ?? { id: token(), enabled: true, history: [] }),
        name,
        cwd,
        agent,
        model,
        effort,
        prompt,
        stop,
        command,
        trigger,
        revision: token(),
        error: null,
        ...(reset ? { since: now, last: null } : {}),
      } as Rule;
    });
  }

  toggle(expected: Rule, now: number) {
    return this.update(expected, (r) => ({ ...r, enabled: !r.enabled, revision: token(), since: now, error: null }));
  }

  remove(expected: Rule) {
    return this.update(expected, (r) => {
      if (r.active) {
        throw new Error("Wait for the current run to finish.");
      }
      return null;
    });
  }
}
