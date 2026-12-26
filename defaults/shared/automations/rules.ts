import type { RuleFiles, Fields, Run, Rule, LocalTerminal } from "../../types/automations.js";
import { isObject, isArray, parseJson } from "../json.js";
import { ordinal, at, weekdays, validDate } from "./calendar.js";

type ChangeResult = Rule | null | undefined;
export function command(r: Fields, url?: string, brief?: string) {
  const { agent, model, effort, prompt, stop } = r;
  const task = [prompt, url && `Pull request: ${url}`, stop && `Stop when: ${stop}`, brief]
    .filter(Boolean)
    .join("\n\n");
  if (agent === "custom") {
    const message = 'Use a JSON argument list, e.g. ["my-agent", "--print", "{prompt}"].';
    let argv;
    try {
      argv = parseJson(r.command);
    } catch (error) {
      throw new Error(message, { cause: error });
    }
    if (
      !isArray(argv) ||
      !argv.every((arg): arg is string => typeof arg === "string" && !arg.includes("\0")) ||
      !argv[0]?.trim()
    ) {
      throw new Error(message);
    }
    const [program, ...args] = argv;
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

function fields(value: unknown): value is Fields {
  if (!isObject(value) || !isObject(value.trigger)) {
    return false;
  }
  if (value.agent !== "codex" && value.agent !== "pi" && value.agent !== "claude" && value.agent !== "custom") {
    return false;
  }
  for (const key of ["name", "cwd", "prompt", "model", "effort", "stop", "command"]) {
    const text = value[key];
    if (typeof text !== "string" || text.includes("\0")) {
      return false;
    }
  }
  const t = value.trigger;
  if (t.kind === "pr") {
    return [t.space, t.branch, t.repo].every((v) => typeof v === "string" && !!v.trim() && !v.includes("\0"));
  }
  if (typeof t.start !== "string" || typeof t.time !== "string") {
    return false;
  }
  return (
    t.kind === "once" ||
    (t.kind === "days" && typeof t.every === "number") ||
    (t.kind === "weekly" && isArray(t.days) && t.days.every((n) => typeof n === "number"))
  );
}

export function validate(r: unknown): asserts r is Fields {
  if (!fields(r)) {
    throw new Error("Invalid automation fields or trigger.");
  }
  if (!r.name.trim() || !r.prompt.trim()) {
    throw new Error("Enter a name and instructions.");
  }
  if (!/^(?:\/|[a-z]:[\\/])/i.test(r.cwd)) {
    throw new Error("Choose an absolute local folder.");
  }
  command(r);
  const t = r.trigger;
  if (t.kind === "pr") {
    if (!/^[a-z0-9-]+\/[a-z0-9_.-]+$/i.test(t.repo) || /\/\.{1,2}$/.test(t.repo)) {
      throw new Error("Select a local session on a GitHub branch.");
    }
    return;
  }
  if (t.kind === "weekly" && (!t.days.length || t.days.some((n) => !Number.isInteger(n) || !weekdays[n]))) {
    throw new Error("Choose at least one weekday.");
  }
  if (!validDate(t.start)) {
    throw new Error("Enter a date as YYYY-MM-DD.");
  }
  if (!/^([01]\d|2[0-3]):[0-5]\d$/.test(t.time)) {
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
  if (labelFiltered && !t.labels) {
    return t.name === "auto-" + id;
  }
  return t.labels?.["herdr.automation"] === id;
}

const validId = (id: unknown) => typeof id === "string" && /^[a-z0-9-]{1,24}$/.test(id);
function validRun(run: unknown): run is Run {
  return isObject(run) && validId(run.id) && timestamp(run.started) && typeof run.reason === "string";
}
function timestamp(ms: unknown) {
  return typeof ms === "number" && Number.isSafeInteger(ms) && ms >= 0 && ms < Date.UTC(10_000, 0, 1);
}
function storedRule(r: unknown): r is Rule {
  if (!isObject(r) || !validId(r.id) || !validId(r.revision) || !timestamp(r.since) || typeof r.enabled !== "boolean") {
    return false;
  }
  validate(r);
  const { last, error, active, history } = r;
  if (
    last !== null &&
    last !== undefined &&
    (typeof last !== "number" ||
      !Number.isSafeInteger(last) ||
      (r.trigger.kind === "pr" ? last < 1 : last < 0 || last > ordinal("9999-12-31")))
  ) {
    return false;
  }
  return (
    (error === null || error === undefined || typeof error === "string") &&
    (active === undefined || active === null || validRun(active)) &&
    isArray(history) &&
    history.every(
      (run) =>
        isObject(run) &&
        validRun(run) &&
        typeof run.status === "string" &&
        (run.address === undefined || (typeof run.address === "string" && /^t[0-9a-z]+$/.test(run.address))),
    )
  );
}

export const ruleChanged = new Error("Rule changed. Reopen it and try again.");

export class Rules {
  private readonly files: RuleFiles;
  private readonly path: string;
  private queue: Promise<unknown> = Promise.resolve();

  constructor(files: RuleFiles) {
    this.files = files;
    this.path = files.appHome() + "/data/automations/rules.json";
  }

  async read(): Promise<{ raw: string | null; rules: Array<Rule> }> {
    const raw = await this.files.readTextFile(this.path);
    if (raw === null) {
      return { raw, rules: [] };
    }
    const data = parseJson(raw);
    if (!isObject(data) || data.version !== 1 || !isArray(data.rules)) {
      throw new Error("Unknown rules file format.");
    }
    const rules: Array<Rule> = [];
    const ids = new Set<string>();
    for (const rule of data.rules) {
      if (!storedRule(rule) || ids.has(rule.id)) {
        throw new Error("Invalid rule record.");
      }
      ids.add(rule.id);
      rules.push(rule);
    }
    return { raw, rules };
  }

  // Serialize just the read-modify-write step. A slow helper or GitHub
  // request must never keep another due task out of the queue.
  private change<T extends ChangeResult>(apply: (rules: Array<Rule>) => T, retries = 0) {
    const commit = async (): Promise<T> => {
      for (;;) {
        const { rules, raw } = await this.read();
        const result = apply(rules);
        if (result === undefined) {
          return result;
        }
        try {
          await this.files.writeTextFile(this.path, JSON.stringify({ version: 1, rules }, null, 2), raw);
          return result;
        } catch (error) {
          if (!retries || (await this.files.readTextFile(this.path)) === raw) {
            throw error;
          }
          retries--;
        }
      }
    };
    const pending = this.queue.then(commit, commit);
    this.queue = pending;
    return pending;
  }

  update<T extends ChangeResult>(expected: Rule, change: (current: Rule) => T): Promise<T> {
    return this.change((rules) => {
      const index = rules.findIndex((r) => r.id === expected.id);
      const current = rules[index];
      if (!current || current.revision !== expected.revision) {
        throw ruleChanged;
      }
      const result = change(current);
      if (result === null) {
        rules.splice(index, 1);
      } else if (result) {
        rules[index] = result;
      }
      return result;
    });
  }

  // Release and completion own a run, not the rule's revision. Rebase
  // them across edits, but never finish a replacement with an older reply.
  updateRun(expected: Rule, change: (current: Rule, active: Run) => Rule) {
    const id = expected.active?.id;
    return this.change((rules) => {
      const index = rules.findIndex((r) => r.id === expected.id);
      const current = rules[index];
      if (!id || current?.active?.id !== id) {
        return;
      }
      const result = change(current, current.active);
      rules[index] = result;
      return result;
    }, 2);
  }

  save(previous: Rule | undefined, value: Fields, now: number) {
    validate(value);
    const { name, cwd, agent, model, effort, prompt, stop, command, trigger } = value;
    const edit = (current?: Rule): Rule => {
      const reset = !current || JSON.stringify(current.trigger) !== JSON.stringify(trigger);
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
        since: reset ? now : current.since,
        last: reset ? null : current.last,
      };
    };
    return previous
      ? this.update(previous, edit)
      : this.change((rules) => {
          const created = edit();
          rules.push(created);
          return created;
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
