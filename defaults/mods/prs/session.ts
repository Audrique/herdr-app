import type { exec, SpaceInfo } from "herdr";
import type { Storage } from "gpui-kit";
import type { Detail } from "../../types/pulls.js";
import type { PageOf } from "./pages/navigation.js";
import { ListCache, POLL_INTERVAL, ReviewCache } from "./cache.js";
import { discoverCheckout } from "./shared/projects/checkout.js";
import { github } from "./github/client.js";
import { Review, checkoutPulls } from "./review/drafts.js";

export interface Visit {
  key: string;
  space: SpaceInfo;
  cwd: string;
}

interface ListRequest {
  automatic: boolean;
  opening: boolean;
  active: () => Visit | undefined;
  notify: () => void;
  reportsFor: (space: SpaceInfo, repo: string) => Set<number>;
  exec: typeof exec;
  storage: Storage;
}

export class PullSession {
  checkout: Review | null = null;
  cache = new ReviewCache();
  private lists = new ListCache();
  pulls: Array<Detail> = [];
  readonly folded = new Set<"session" | "repository">();

  get review() {
    if (!this.checkout) {
      throw new Error("Open a checkout before reviewing a pull request.");
    }
    return this.checkout;
  }

  reset() {
    // Only the keyed list snapshot can be resumed on a later visit.
    this.cache = new ReviewCache();
    this.checkout = null;
    this.pulls = [];
    this.folded.clear();
  }

  remember(pr: Detail, verified = true) {
    if (verified) {
      this.lists.mark(pr);
    }
    this.pulls = [...this.pulls.filter((p) => p.number !== pr.number), pr];
  }

  invalidateReads() {
    this.cache = new ReviewCache();
    this.lists = new ListCache();
  }

  async refresh(visit: Visit, page: PageOf<"list">, host: ListRequest) {
    // Guard every command, including branch discovery and pagination, even
    // if the user visits a child and returns to this same list mid-request.
    const { active, exec, notify, storage, reportsFor, automatic, opening } = host;
    const readBack = !!page.note;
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
    if (!automatic || this.checkout?.repo !== repo) {
      this.cache = new ReviewCache();
    } else {
      this.cache.reset();
    }
    if (this.checkout?.repo !== repo) {
      this.pulls = [];
      this.folded.clear();
      page.selection.resetList();
      page.at = 0;
    }
    const review = new Review(storage, visit.space.id, repo);
    this.checkout = review;
    const reports = reportsFor(current.space, repo);
    review.associate(reports);
    page.reports = JSON.stringify([...reports]);
    const signature = () =>
      JSON.stringify([
        visit.key,
        repo,
        branch,
        visit.space.status,
        page.reports,
        review.rows([]).map(({ number }) => number),
      ]);
    const recent = opening && this.lists.resume(signature());
    if (recent) {
      this.pulls = recent.pulls;
      if (Date.now() < recent.expires) {
        page.nextRefresh = recent.expires;
        page.recent = true;
        return;
      }
    }
    this.lists.clear();
    page.loading = false;
    page.refreshing = true;
    notify();

    const api = github(run, repo);
    const cached = new Map(this.pulls.map((pr) => [pr.number, pr]));
    let updated = false;
    try {
      const open = await api.openPulls();
      if (!active()) {
        return;
      }
      review.associate(checkoutPulls(branch, open, repo), "Checkout");
      this.pulls = open;
      updated = true;
    } catch (error) {
      if (!active()) {
        return;
      }
      page.warning = true;
      page.note = `${this.pulls.length ? "Showing previous results. " : ""}Cannot update open PRs. Check gh auth status. ${error}`;
    }
    const linked = review.rows(this.pulls);
    const pending: Array<number> = [];
    for (const { number, pr } of linked) {
      // Open cards include current membership in the same list request.
      // They are not full Overviews. Keep the REST readback after a write.
      if (updated && !readBack && pr?.stack !== undefined) {
        continue;
      }
      const old = cached.get(number);
      // Keep native stack metadata and avoid fetching every historical
      // PR on each poll. An open PR disappearing needs its final state.
      if ((automatic || recent) && updated && old && this.lists.reusable(old, pr)) {
        this.remember(old, false);
      } else {
        if (!pr && old) {
          this.remember(old, false);
        }
        pending.push(number);
      }
    }
    notify();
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
        updated = false;
        page.warning = true;
        page.note ??= "Some session details unavailable. Open a PR to retry.";
      }
      notify();
    }
    const completed = Date.now();
    page.nextRefresh = completed + POLL_INTERVAL;
    if (updated && active()) {
      this.lists.save(signature(), this.pulls, completed);
    }
  }
}
