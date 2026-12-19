import { command, schedule, token } from "./rules.js";
import { discover, urlFor } from "./github.js";

function result(response) {
  if (response.code !== 0) throw new Error(response.stderr.trim().slice(0, 200) || "Command failed.");
  return JSON.parse(response.stdout);
}

function session(host, t) {
  return host.spaces().some((s) => !s.machine && s.id === t.space);
}

async function checkout(host, r) {
  const { repo, branch } = await discover(host.exec, r.cwd);
  if (!session(host, r.trigger) || repo !== r.trigger.repo || branch !== r.trigger.branch)
    throw new Error("Waiting for the original session and branch.");
}

// A terminal label or a same-named branch in a fork must never launch code.
// Query only the saved github.com repository and pass only a canonical URL.
export async function opened(host, r) {
  const { repo, branch } = r.trigger;
  await checkout(host, r);
  const head = encodeURIComponent(repo.split("/")[0] + ":" + branch);
  const path = `repos/${repo}/pulls?state=open&head=${head}&per_page=100`;
  const pulls = result(await host.exec("gh", ["api", "--hostname", "github.com", path]));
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
  if (!match) return null;
  await checkout(host, r);
  return match.number;
}

const record = (r, entry) => [entry, ...r.history].slice(0, 10);

export class Runner {
  constructor(store) {
    this.store = store;
    this.host = store.host;
    this.poll = new Map();
    this.pending = new Set();
  }

  async launch(expected, slot, now) {
    const manual = slot === null;
    const event = expected.trigger.kind === "pr";
    const url = event ? urlFor(expected.trigger.repo, slot) : undefined;
    const id = token();
    const run = { id, started: now, reason: manual ? "Manual" : event ? "#" + slot : "Scheduled" };
    // Persist the claim before starting Core. A crash may lose a launch,
    // but restarting Desktop must never issue the same occurrence twice.
    const claimed = await this.store.update(expected, (r) => {
      if (!manual && (!r.enabled || (r.last != null && r.last >= slot))) return;
      if (event && !session(this.host, r.trigger)) return;
      if (r.active) {
        if (manual) throw new Error("Already running.");
        if (event) return;
        return { ...r, last: slot, history: record(r, { ...run, status: "Skipped · already running" }) };
      }
      return { ...r, active: run, last: manual ? r.last : slot, error: null };
    });
    if (claimed?.active?.id !== id) return;
    try {
      if (event && !session(this.host, claimed.trigger)) throw new Error("Session closed.");
      const response = await this.host.hc([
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
        ...command(claimed, url),
      ]);
      if (response.code !== 0)
        await this.finish(
          claimed,
          "Start failed · " + (response.stderr.trim().slice(0, 180) || "Check Core and the agent."),
        );
    } catch (e) {
      // A timeout can leave a live terminal. Reconcile by label on the next tick.
      throw new Error("Could not confirm launch. " + e);
    }
  }

  async finish(expected, status, address) {
    const done = await this.store.update(expected, (r) => {
      if (r.active?.id !== expected.active.id) return;
      return { ...r, history: record(r, { ...r.active, status, address }), active: null };
    });
    if (done)
      this.host.notify({ title: done.name, body: status, level: status === "Finished" ? "success" : "warning" });
    return done;
  }

  async reconcile(r, now) {
    const { id, started } = r.active;
    if (
      this.host
        .terminals()
        .some((t) => t.state === "live" && t.name === "auto-" + id && t.labels?.["herdr.automation"] === id)
    )
      return r;
    const { terminals } = result(await this.host.hc(["ls", "--all", "--json", "--label", "herdr.automation=" + id]));
    const found = terminals.find((t) => t.name === "auto-" + id && /^t[0-9a-z]+$/.test(t.address));
    if (!found) {
      if (now - started < 60000) return r;
      return this.finish(r, "Run unavailable");
    }
    if (found.state !== "finished") return r;
    return this.finish(
      r,
      found.exit_code === 0 ? "Finished" : "Failed · " + (found.exit_code ?? found.reason),
      found.address,
    );
  }

  async tick(rule, now) {
    let r = rule;
    if (r.active) r = await this.reconcile(r, now);
    if (!r?.enabled) return;
    if (r.trigger.kind !== "pr") {
      const { due } = schedule(r.trigger, r.since, r.last, now);
      if (due !== null) await this.launch(r, due, now);
      return;
    }
    if (r.active || !session(this.host, r.trigger) || this.poll.get(r.revision) > now) return;
    this.poll.set(r.revision, now + 60000);
    try {
      const number = await opened(this.host, r);
      if (number !== null) return await this.launch(r, number, Date.now());
      if (r.error) await this.store.update(r, (current) => ({ ...current, error: null }));
    } catch (e) {
      const error = String(e).slice(0, 220);
      if (error !== r.error) await this.store.update(r, (current) => ({ ...current, error }));
    }
  }

  async check(now) {
    const { rules } = await this.store.read();
    for (const rule of rules) {
      if (this.pending.has(rule.id) || (!rule.enabled && !rule.active)) continue;
      this.pending.add(rule.id);
      // A slow GitHub query must not stall unrelated clocks. File writes
      // use the host's stale-snapshot check. A lost race retries next tick.
      this.tick(rule, now)
        .catch((e) => this.report(e))
        .finally(() => this.pending.delete(rule.id));
    }
  }

  report(error) {
    const body = String(error).slice(0, 220);
    if (body !== this.lastError) this.host.notify({ title: "Automations", body, level: "error" });
    this.lastError = body;
  }
}
