import type { exec, SpaceInfo } from "herdr";
import type { Visit } from "../checkout.js";
import type { Storage } from "gpui-kit";
import type { Detail } from "../../../types/pulls.js";
import { ListCache, POLL_INTERVAL, ReviewCache } from "./cache.js";
import type { ListPosition } from "./cache.js";
import { sameScope } from "../github/responses.js";
import type { ReadScope } from "../github/responses.js";
import { discoverCheckout } from "../shared/projects/checkout.js";
import { github } from "../github/client.js";
import { Review, checkoutPulls } from "../review/drafts.js";

export type { Visit } from "../checkout.js";

export type ListWarning = "incomplete" | { error: string };

interface ListRequest {
  readBack: boolean;
  onRepositoryChange: () => void;
  restore: (position: ListPosition) => void;
  automatic: boolean;
  opening: boolean;
  active: () => Visit | undefined;
  notify: (warning?: ListWarning) => void;
  reportsFor: (space: SpaceInfo, repo: string) => Set<number>;
  exec: typeof exec;
  storage: Storage;
}

export class PullSession {
  scope?: ReadScope;
  checkout: Review | null = null;
  cache = new ReviewCache();
  private lists = new ListCache();
  private branch?: string | null;
  pulls: Array<Detail> = [];
  readonly folded = new Set<"session" | "repository">();

  get review() {
    if (!this.checkout) {
      throw new Error("Open a checkout before reviewing a pull request.");
    }
    return this.checkout;
  }

  reset(position?: Pick<ListPosition, "selected" | "top">) {
    if (position) {
      this.lists.rememberPosition(this.cache, { ...position, folded: [...this.folded] });
    }
    // Nothing is exposed to a new visit until its scope is verified.
    this.scope = undefined;
    this.cache = new ReviewCache();
    this.checkout = null;
    this.branch = undefined;
    this.pulls = [];
    this.folded.clear();
  }

  remember(pr: Detail, verified = true) {
    if (verified) {
      this.lists.mark(pr);
    }
    this.pulls = this.pulls.some((p) => p.number === pr.number)
      ? this.pulls.map((p) => (p.number === pr.number ? pr : p))
      : [...this.pulls, pr];
  }

  invalidateReads() {
    this.cache = new ReviewCache();
    this.lists = new ListCache();
  }

  // The pane can keep its identity while git's origin or branch changes.
  // Resume only after local discovery, without touching GitHub or the list.
  async verifyCheckout(visit: Visit, run: typeof exec) {
    const { repo, branch } = await discoverCheckout(run, visit.cwd);
    if (this.checkout?.repo !== repo || (this.branch !== undefined && this.branch !== branch)) {
      throw new Error("Checkout changed. Review again.");
    }
  }

  async refresh(visit: Visit, host: ListRequest) {
    // Guard every command, including branch discovery and pagination, even
    // if the user visits a child and returns to this same list mid-request.
    const { active, exec, notify, storage, reportsFor, automatic, opening, readBack } = host;
    const run = (...args: Parameters<typeof exec>) => {
      if (!active()) {
        throw new Error("List refresh cancelled.");
      }
      return exec(...args);
    };
    const { repo, branch } = await discoverCheckout(run, visit.cwd);
    const current = active();
    if (!current) {
      return;
    }
    if (!automatic || this.checkout?.repo !== repo || this.branch !== branch) {
      this.cache = new ReviewCache();
    }
    if (this.checkout?.repo !== repo || this.branch !== branch) {
      this.scope = undefined;
      this.pulls = [];
      this.folded.clear();
      host.onRepositoryChange();
    }
    const review = new Review(storage, visit.space.id, repo);
    this.checkout = review;
    this.branch = branch;
    const linkedReports = reportsFor(current.space, repo);
    review.associate(linkedReports);
    const reports = JSON.stringify([...linkedReports]);
    const signature = () =>
      JSON.stringify([
        visit.key,
        repo,
        branch,
        visit.space.status,
        reports,
        review.rows([]).map(({ number }) => number),
      ]);
    const api = github(run, repo);
    let recent = opening ? this.lists.resume(signature()) : undefined;
    if (recent) {
      // Credentials and a repository's owner can change without a pane
      // change. Verify both before showing any cached GitHub content.
      const identity = await api.scope().catch(() => undefined);
      if (!active()) {
        return;
      }
      if (!sameScope(recent.scope, identity)) {
        recent = undefined;
      }
    }
    if (recent) {
      this.pulls = recent.pulls;
      this.cache = recent.cache;
      this.scope = recent.scope;
      if (recent.position) {
        for (const section of recent.position.folded) {
          this.folded.add(section);
        }
        host.restore(recent.position);
      }
      if (Date.now() < recent.expires) {
        return { reports, nextRefresh: recent.expires, recent: true };
      }
    }
    // Keep the last complete snapshot until the replacement arrives.
    // Opening a child can abandon this background poll between requests.
    if (!automatic && !recent) {
      this.lists.clear();
    }
    notify();

    const cached = new Map(this.pulls.map((pr) => [pr.number, pr]));
    let warning: ListWarning | undefined;
    try {
      let identity: ReadScope | undefined;
      const open = await api.openPulls((value) => {
        identity = value;
      });
      if (!active()) {
        return;
      }
      if (this.scope && !sameScope(this.scope, identity)) {
        this.cache = new ReviewCache();
        cached.clear();
        this.folded.clear();
        host.onRepositoryChange();
      }
      this.scope = identity;
      this.cache.reconcile(open);
      review.associate(checkoutPulls(branch, open, repo), "Checkout");
      this.pulls = open;
    } catch (error) {
      if (!active()) {
        return;
      }
      warning = { error: String(error) };
    }
    const linked = review.rows(this.pulls);
    const pending: Array<number> = [];
    for (const { number, pr } of linked) {
      // Open cards include current membership in the same list request.
      // They are not full Conversations. Keep the REST readback after a write.
      if (!warning && !readBack && pr?.stack !== undefined) {
        continue;
      }
      const old = cached.get(number);
      // Keep native stack metadata and avoid fetching every historical
      // PR on each poll. An open PR disappearing needs its final state.
      if ((automatic || recent) && !warning && old && this.lists.reusable(old, pr)) {
        this.remember(old, false);
      } else {
        if (!pr && old) {
          this.remember(old, false);
        }
        pending.push(number);
      }
    }
    notify(warning);
    for (const number of pending.reverse()) {
      try {
        const pr = await api.pull(number);
        if (!active()) {
          return;
        }
        this.cache.remember(pr);
        this.remember(pr);
      } catch {
        if (!active()) {
          return;
        }
        warning ??= "incomplete";
      }
      notify(warning);
    }
    const completed = Date.now();
    if (warning || !this.scope) {
      this.lists.clear();
    } else if (active()) {
      this.lists.save(signature(), { pulls: this.pulls, scope: this.scope, cache: this.cache }, completed);
    }
    return { reports, nextRefresh: completed + POLL_INTERVAL };
  }
}
