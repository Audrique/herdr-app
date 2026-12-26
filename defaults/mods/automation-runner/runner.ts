import type { ExecResult } from "herdr";
import type { Host, Branch, Entry, Rule, Calendar, LocalTerminal } from "../../types/automations.js";
import type { Launch } from "../../types/artifacts.js";
import type { Rules } from "./rules.js";

interface PullEvent {
  number: number;
  created_at: string;
  state: string;
  head?: { ref: string; repo?: { full_name?: string } };
  html_url?: string;
}
type Watch = Rule & { trigger: Branch };

import { RuleChanged, command, localRun, schedule, token } from "./rules.js";
import { discoverCheckout, urlFor } from "./checkout.js";
import { prepareBrief } from "./archive.js";

function result<T>(response: ExecResult): T {
  if (response.code !== 0) {
    throw new Error(response.stderr.trim().slice(0, 200) || "Command failed.");
  }
  return JSON.parse(response.stdout);
}

export function ready(host: Host) {
  return host.shared("layout") === "main" && host.machines().some((m) => !m.name && m.layout === "ready");
}

function session(host: Host, t: Branch) {
  return host.spaces().some((s) => !s.machine && s.id === t.space);
}

async function checkout(host: Host, r: Watch) {
  const ensureSession = () => {
    if (!ready(host) || !session(host, r.trigger)) {
      throw new Error("Waiting for the original session.");
    }
  };
  const { repo, branch } = await discoverCheckout((...args) => {
    ensureSession();
    return host.exec(...args);
  }, r.cwd);
  ensureSession();
  if (repo !== r.trigger.repo || branch !== r.trigger.branch) {
    throw new Error("Waiting for the original session and branch.");
  }
}

// A terminal label or a same-named branch in a fork must never launch code.
// Query only the saved github.com repository and pass only a canonical URL.
export async function opened(host: Host, r: Watch) {
  const { repo, branch } = r.trigger;
  await checkout(host, r);
  const head = encodeURIComponent(repo.split("/")[0] + ":" + branch);
  const path = `repos/${repo}/pulls?state=open&head=${head}&per_page=100`;
  const pulls = result<Array<PullEvent>>(await host.exec("gh", ["api", "--hostname", "github.com", path]));
  const match = pulls
    .filter(
      (pr) =>
        Number.isSafeInteger(pr.number) &&
        pr.number > (r.last ?? 0) &&
        Date.parse(pr.created_at) > r.since &&
        pr.state === "open" &&
        pr.head?.ref === branch &&
        pr.head.repo?.full_name?.toLowerCase() === repo.toLowerCase() &&
        pr.html_url?.toLowerCase() === urlFor(repo, pr.number).toLowerCase(),
    )
    .sort((a, b) => a.number - b.number)[0];
  return match?.number ?? null;
}

const record = (r: Rule, entry: Entry) => [entry, ...r.history].slice(0, 10);
function skip(r: Rule, slot: number, now: number) {
  const entry = { id: token(), started: now, reason: "Scheduled", status: "Skipped · already running" };
  return { ...r, last: slot, history: record(r, entry) };
}

export class Runner {
  declare store: Rules;
  declare host: Host;
  declare poll: Map<string, number>;
  declare pending: Set<string>;
  declare lastError?: string;

  constructor(store: Rules) {
    this.store = store;
    this.host = store.host;
    this.poll = new Map();
    this.pending = new Set();
  }

  async launch(expected: Rule, slot: number | null, now: number, clock = () => now) {
    const manual = slot === null;
    const event = expected.trigger.kind === "pr";
    if (manual && event) {
      throw new Error("PR rules require an open pull request.");
    }
    const url = event ? urlFor((expected.trigger as Branch).repo, slot!) : undefined;
    const id = token();
    const run = { id, started: now, reason: manual ? "Manual" : event ? "#" + slot : "Scheduled" };
    // Persist the claim before starting Core. A crash may lose a launch,
    // but restarting Desktop must never issue the same occurrence twice.
    let previous: Rule["last"];
    const claimed = await this.store.update(expected, (r) => {
      if (!ready(this.host)) {
        return;
      }
      if (!manual && (!r.enabled || (r.last != null && r.last >= slot))) {
        return;
      }
      if (event && !session(this.host, r.trigger as Branch)) {
        return;
      }
      if (r.active) {
        if (manual) {
          throw new Error("Already running.");
        }
        if (event) {
          return;
        }
        return skip(r, slot, now);
      }
      previous = r.last;
      return { ...r, active: run, last: manual ? r.last : slot, error: null };
    });
    if (claimed?.active?.id !== id) {
      return;
    }

    // The branch can move while gh is answering or the claim is saving.
    // Nothing has been sent to Core yet, so a failed preflight can safely
    // release this slot. Preserve any intervening pause or schedule edit.
    const release = (error?: string) =>
      this.store.update(
        claimed,
        (r) => ({
          ...r,
          active: null,
          ...(error && r.revision === claimed.revision ? { error } : {}),
          last: r.last === claimed.last ? previous : r.last,
        }),
        id,
      );
    let current: Rule | undefined;
    let brief: Launch | undefined;
    try {
      if (event) {
        await checkout(this.host, claimed as Watch);
      } else {
        brief = await prepareBrief(this.host, claimed, run);
      }
      current = (await this.store.read()).rules.find((r) => r.id === claimed.id);
    } catch (error) {
      if (!event) {
        this.poll.set(claimed.revision, now + 60_000);
      }
      await release(event ? undefined : String(error).slice(0, 400));
      throw error;
    }
    if (
      !ready(this.host) ||
      current?.active?.id !== id ||
      current.revision !== claimed.revision ||
      // Desktop may have slept through another occurrence while saving.
      (!manual && !event && schedule(current.trigger as Calendar, current.since, previous, clock()).due !== slot) ||
      (event && !session(this.host, claimed.trigger as Branch))
    ) {
      return release();
    }

    let response: ExecResult;
    try {
      response = await this.host.hc([
        "run",
        "--json",
        "--bg",
        "--no-parent",
        "--no-notify",
        "--name",
        "auto-" + id,
        "--cwd",
        claimed.cwd,
        "--label",
        "herdr.automation=" + id,
        "--",
        ...(brief?.prefix ?? []),
        ...command(claimed, url, brief?.instructions),
      ]);
      // The host reports -1 if the helper was killed without an exit code.
      if (response.code === -1) {
        throw new Error("Core helper interrupted.");
      }
    } catch (error) {
      // A timeout can leave a live terminal. Reconcile by label on the next tick.
      throw new Error("Could not confirm launch. " + error, { cause: error });
    }
    if (response.code !== 0) {
      await this.finish(claimed, "Start failed · Check Core and the agent.");
    }
  }

  async finish(expected: Rule, status: string, address?: string, finished?: number) {
    const done = await this.store.update(
      expected,
      (r) => {
        // Reopening may be our first observation of both the end of a run
        // and a slot it overlapped. Consume that slot in the same write.
        if (finished != null && r.enabled && r.trigger.kind !== "pr") {
          const { due } = schedule(r.trigger, r.since, r.last, finished);
          if (due !== null) {
            r = skip(r, due, finished);
          }
        }
        return { ...r, history: record(r, { ...r.active!, status, address }), active: null };
      },
      expected.active!.id,
    );
    if (done) {
      this.host.notify({ title: done.name, body: status, level: status === "Finished" ? "success" : "warning" });
    }
    return done;
  }

  async reconcile(r: Rule, now: number) {
    const { id, started } = r.active!;
    if (this.host.terminals().some((t) => t.state === "live" && localRun(t, id))) {
      return r;
    }
    const { terminals } = result<{ terminals: Array<LocalTerminal> }>(
      await this.host.hc(["ls", "--all", "--json", "--label", "herdr.automation=" + id]),
    );
    const matches = terminals.filter((t) => localRun(t, id, true));
    if (matches.some((t) => t.state !== "finished")) {
      return r;
    }
    const found = matches[0];
    if (!found) {
      // Wait for evidence before marking a due slot as overlapped.
      if (now - started < 60_000) {
        return;
      }
      return this.finish(r, "Run unavailable", undefined, now);
    }
    let finished = now;
    if (r.enabled && r.trigger.kind !== "pr" && schedule(r.trigger, r.since, r.last, now).due !== null) {
      // ls omits finished_ms. Ask for the full record only to decide if a
      // missed slot actually overlapped. An unknown finish time errs on the
      // side of preventing another launch.
      const response = await this.host.hc(["get", "--json", found.address]);
      if (response.code === 0) {
        const info = result<{ labels?: Record<string, string>; finished_ms: number }>(response);
        if (
          info.labels?.["herdr.automation"] === id &&
          Number.isSafeInteger(info.finished_ms) &&
          info.finished_ms >= started &&
          info.finished_ms <= now
        ) {
          finished = info.finished_ms;
        }
      }
    }
    return this.finish(
      r,
      found.exit_code === 0
        ? "Finished"
        : found.exit_code === 78 && r.trigger.kind !== "pr"
          ? "Brief unavailable · See run output"
          : "Failed · " + (found.exit_code ?? found.reason),
      found.address,
      finished,
    );
  }

  async tick(rule: Rule, now: number, clock = () => now) {
    let r: Rule | null | undefined = rule;
    if (r.active) {
      r = await this.reconcile(r, now);
    }
    if (!r?.enabled || !ready(this.host) || (this.poll.get(r.revision) ?? 0) > now) {
      return;
    }
    if (r.trigger.kind !== "pr") {
      const { due } = schedule(r.trigger, r.since, r.last, now);
      if (due !== null) {
        await this.launch(r, due, now, clock);
      }
      return;
    }
    if (r.active || !session(this.host, r.trigger)) {
      return;
    }
    this.poll.set(r.revision, now + 60_000);
    try {
      const number = await opened(this.host, r as Watch);
      if (number !== null) {
        return await this.launch(r, number, clock());
      }
      if (r.error) {
        await this.store.update(r, (current) => ({ ...current, error: null }));
      }
    } catch (error_) {
      if (error_ instanceof RuleChanged) {
        return;
      }
      const error = String(error_).slice(0, 220);
      if (error !== r.error) {
        await this.store.update(r, (current) => ({ ...current, error }));
      }
    }
  }

  async check(clock = Date.now) {
    const { rules } = await this.store.read();
    const now = clock();
    if (!ready(this.host)) {
      return;
    }
    for (const [revision, until] of this.poll) {
      if (until <= now) {
        this.poll.delete(revision);
      }
    }
    for (const rule of rules) {
      if (this.pending.has(rule.id) || (!rule.enabled && !rule.active)) {
        continue;
      }
      this.pending.add(rule.id);
      // A slow GitHub query must not stall unrelated clocks. File writes
      // use the host's stale-snapshot check. A lost race retries next tick.
      this.tick(rule, now, clock)
        .catch((error) => {
          if (!(error instanceof RuleChanged)) {
            this.report(error);
          }
        })
        .finally(() => this.pending.delete(rule.id));
    }
  }

  report(error: unknown) {
    const body = String(error).slice(0, 220);
    if (body !== this.lastError) {
      this.host.notify({ title: "Automations", body, level: "error" });
    }
    this.lastError = body;
  }
}
