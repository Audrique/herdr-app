// The two panels and the background view share one file. Keep dates as local
// calendar days. Adding 24 hours to an instant shifts the hour across DST.
const DAY = 86400000;
const pad = (n) => String(n).padStart(2, "0");
export function date(ms) {
  const d = new Date(ms);
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}
export function stamp(ms) {
  const d = new Date(ms);
  return `${date(ms)} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}
const ordinal = (day) => Date.parse(day + "T00:00:00Z") / DAY;
function at(day, time) {
  const d = new Date(day * DAY);
  const [h, m] = time.split(":").map(Number);
  return new Date(d.getUTCFullYear(), d.getUTCMonth(), d.getUTCDate(), h, m).getTime();
}

export function schedule(t, since, last, now) {
  const first = ordinal(t.start);
  const today = ordinal(date(now));
  const step = t.kind === "days" ? Number(t.every) : 1;
  let day = first + Math.floor((today - first) / step) * step;
  if (at(day, t.time) > now) day -= step;
  if (t.kind === "once") day = Math.min(first, day);
  const selected = (n) => t.kind !== "weekly" || t.days.includes(new Date(n * DAY).getUTCDay());
  while (!selected(day)) day--;
  const eligible = (n) => n >= first && n > (last ?? -Infinity) && at(n, t.time) > since;
  const due = eligible(day) ? day : null;
  let next = Math.max(first, day + step);
  if (last != null && next <= last) next = last + step;
  while (!selected(next) || at(next, t.time) <= since) next += step;
  return { due, next: t.kind === "once" && next > first ? null : at(next, t.time) };
}

export const weekdays = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
export function describe(t) {
  if (t.kind === "pr") return `${t.repo} · ${t.branch}`;
  if (t.kind === "weekly") return t.days.map((i) => weekdays[i]).join(", ") + " at " + t.time;
  if (t.kind === "once") return `${t.start} at ${t.time}`;
  return `${t.every === 1 ? "Daily" : "Every " + t.every + " days"} at ${t.time}`;
}

export function command(r, url) {
  const { agent, model, effort, prompt, stop } = r;
  const task = [prompt, url && `Pull request: ${url}`, stop && `Stop when: ${stop}`].filter(Boolean).join("\n\n");
  if (agent === "custom") {
    let argv;
    try {
      argv = JSON.parse(r.command);
    } catch {}
    if (
      !Array.isArray(argv) ||
      !argv.length ||
      argv.some((a) => typeof a !== "string" || a.includes("\0")) ||
      !argv[0].trim()
    )
      throw new Error('Use a JSON argument list, e.g. ["my-agent", "--print", "{prompt}"].');
    const [program, ...args] = argv;
    if (!args.some((a) => a.includes("{prompt}"))) throw new Error("Include {prompt} in an argument.");
    if (model && !args.some((a) => a.includes("{model}")))
      throw new Error("Include {model} in an argument or clear Model.");
    if (effort && !args.some((a) => a.includes("{effort}")))
      throw new Error("Include {effort} in an argument or clear Reasoning.");
    return [
      program,
      ...args.map((a) => a.replace(/\{(prompt|model|effort)\}/g, (_, key) => ({ prompt: task, model, effort })[key])),
    ];
  }
  const argv = { codex: ["codex", "--no-daemon", "exec"], pi: ["pi", "--print"], claude: ["claude", "--print"] }[agent];
  if (!Array.isArray(argv)) throw new Error("Choose an agent.");
  if (model) argv.push("--model", model);
  if (effort) {
    if (agent === "codex") argv.push("-c", "model_reasoning_effort=" + JSON.stringify(effort));
    else argv.push(agent === "pi" ? "--thinking" : "--effort", effort);
  }
  return [...argv, "--", task];
}

export function validate(r) {
  for (const key of ["name", "cwd", "prompt", "model", "effort", "stop"]) {
    if (typeof r[key] !== "string" || r[key].includes("\0")) throw new Error("Invalid " + key);
  }
  if (!r.name.trim() || !r.prompt.trim()) throw new Error("Enter a name and instructions.");
  if (!/^(?:\/|[a-z]:[\\/])/i.test(r.cwd)) throw new Error("Choose an absolute local folder.");
  command(r);
  const t = r.trigger;
  if (t.kind === "pr") {
    if (!t.space || !t.branch || !/^[a-z0-9-]+\/[a-z0-9_.-]+$/i.test(t.repo) || /\/\.{1,2}$/.test(t.repo))
      throw new Error("Select a local session on a GitHub branch.");
    return;
  }
  if (
    t.kind === "weekly" &&
    (!Array.isArray(t.days) || !t.days.length || t.days.some((n) => !Number.isInteger(n) || !weekdays[n]))
  )
    throw new Error("Choose at least one weekday.");
  if (!["once", "days", "weekly"].includes(t.kind)) throw new Error("Unknown trigger.");
  if (
    !/^\d{4}-\d\d-\d\d$/.test(t.start) ||
    !Number.isFinite(ordinal(t.start)) ||
    new Date(ordinal(t.start) * DAY).toISOString().slice(0, 10) !== t.start ||
    t.start < "1970"
  )
    throw new Error("Enter a date as YYYY-MM-DD.");
  if (!/^([01]\d|2[0-3]):[0-5]\d$/.test(t.time)) throw new Error("Enter local time as HH:MM.");
  if (t.kind === "days" && (!Number.isInteger(t.every) || t.every < 1 || t.every > 3650))
    throw new Error("Enter 1 to 3650 days.");
}

export const token = () => Date.now().toString(36) + "-" + Math.random().toString(36).slice(2, 12);

export class Rules {
  constructor(host) {
    this.host = host;
    this.path = host.appHome() + "/data/automations/rules.json";
  }
  async read() {
    const raw = await this.host.readTextFile(this.path);
    if (raw === null) return { raw, rules: [] };
    const data = JSON.parse(raw);
    if (data?.version !== 1 || !Array.isArray(data.rules)) throw new Error("Unknown rules file format.");
    const ids = new Set();
    for (const r of data.rules) {
      if (
        !/^[a-z0-9-]{1,24}$/.test(r.id) ||
        ids.has(r.id) ||
        !r.revision ||
        !Number.isFinite(r.since) ||
        typeof r.enabled !== "boolean" ||
        !Array.isArray(r.history)
      )
        throw new Error("Invalid rule record.");
      ids.add(r.id);
      validate(r);
    }
    return { raw, rules: data.rules };
  }

  // Read again at the moment of mutation. A launch or a pause may have
  // changed the record while a user was editing or GitHub was answering.
  update(expected, change) {
    // Independent clocks can be due together. Serialize just the short
    // read-modify-write step within this owner, never the network or agent.
    const save = () => this.commit(expected, change);
    this.queue = (this.queue ?? Promise.resolve()).then(save, save);
    return this.queue;
  }

  async commit(expected, change) {
    const { rules, raw } = await this.read();
    const current = rules.find((r) => r.id === expected?.id);
    if (expected && (!current || current.revision !== expected.revision))
      throw new Error("Rule changed. Reopen it and try again.");
    const result = change(current);
    if (result === undefined) return;
    if (current) rules.splice(rules.indexOf(current), 1, ...(result ? [result] : []));
    else rules.push(result);
    await this.host.writeTextFile(this.path, JSON.stringify({ version: 1, rules }, null, 2), raw);
    return result;
  }

  save(previous, fields, now) {
    validate(fields);
    return this.update(previous, (current) => {
      const reset = JSON.stringify(current?.trigger) !== JSON.stringify(fields.trigger);
      if (reset && fields.trigger.kind === "once" && at(ordinal(fields.trigger.start), fields.trigger.time) <= now)
        throw new Error("Choose a future time for a one-time task.");
      return {
        id: token(),
        enabled: true,
        history: [],
        ...current,
        ...fields,
        revision: token(),
        error: null,
        ...(reset ? { since: now, last: null } : {}),
      };
    });
  }

  toggle(expected, now) {
    return this.update(expected, (r) => ({ ...r, enabled: !r.enabled, revision: token(), since: now, error: null }));
  }

  remove(expected) {
    return this.update(expected, (r) => {
      if (r.active) throw new Error("Wait for the current run to finish.");
      return null;
    });
  }
}
