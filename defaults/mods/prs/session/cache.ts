import type { Activity, Timeline, Comment, Detail, FileChange } from "../../../types/pulls.js";
import type { github } from "../github/client.js";
import type { ReadScope } from "../github/responses.js";

type Client = ReturnType<typeof github>;
export type PageReads = Pick<Client, "pull" | "files" | "activity" | "timeline" | "inline">;
type Current = () => boolean;
type Snapshot = Awaited<ReturnType<Client["pull"]>>;

// Coalesce reads within one verified checkout. A late reply cannot repopulate
// a cleared cache or outlive every page waiting for it.
class Entries<T> {
  private items = new Map<string, { value: T; at: number; size: number }>();
  private pending = new Map<string, { result: Promise<T>; readers: Set<Current>; owner: Current }>();
  private size = 0;

  private readonly lifetime: number;
  private readonly budget: number;
  private readonly limit: number;

  constructor(lifetime: number, budget: number, limit = 24) {
    this.lifetime = lifetime;
    this.budget = budget;
    this.limit = limit;
  }

  clear() {
    this.pending.clear();
    this.items.clear();
    this.size = 0;
  }

  retain(keep: (value: T) => boolean) {
    this.pending.clear();
    for (const [key, item] of this.items) {
      if (!keep(item.value)) {
        this.remove(key);
      }
    }
  }

  private remove(key: string) {
    this.size -= this.items.get(key)?.size ?? 0;
    this.items.delete(key);
  }

  get(key: string) {
    const item = this.items.get(key);
    if (!item) {
      return;
    }
    const age = Date.now() - item.at;
    if (age < 0 || age >= this.lifetime) {
      this.remove(key);
      return;
    }
    this.items.delete(key);
    this.items.set(key, item);
    return item.value;
  }

  put(key: string, value: T) {
    this.remove(key);
    // Bound both the number of entries and their serialized character
    // count. A single oversized diff can still be viewed normally.
    const size = JSON.stringify(value).length;
    if (size > this.budget) {
      return;
    }
    for (const oldest of this.items.keys()) {
      if (this.items.size < this.limit && this.size + size <= this.budget) {
        break;
      }
      this.remove(oldest);
    }
    this.size += size;
    this.items.set(key, { value, at: Date.now(), size });
  }

  async read(key: string, current: Current, load: () => Promise<T>) {
    const value = this.get(key);
    if (value !== undefined) {
      return value;
    }
    const existing = this.pending.get(key);
    if (existing && existing.owner()) {
      existing.readers.add(current);
      return existing.result;
    }
    const readers = new Set([current]);
    const result = load()
      .then((data) => {
        if (this.pending.get(key)?.readers === readers && [...readers].some((active) => active())) {
          this.put(key, data);
        }
        return data;
      })
      .finally(() => {
        if (this.pending.get(key)?.readers === readers) {
          this.pending.delete(key);
        }
      });
    this.pending.set(key, { result, readers, owner: current });
    return result;
  }
}

const revision = (pr: Detail) => [pr.url, pr.number, pr.headRefOid, pr.baseRefOid];
const snapshot = (pr: Detail) =>
  JSON.stringify([
    ...revision(pr),
    pr.updatedAt,
    pr.state,
    pr.isDraft,
    pr.mergeable,
    pr.mergeStateStatus,
    pr.headRefName,
    pr.baseRefName,
    pr.headRepository?.nameWithOwner,
    pr.stack?.number,
    pr.stack?.position,
    pr.stack?.size,
    pr.stack?.base.ref,
  ]);

// Owned by one PR panel and one checkout visit. These responses never go
// into the persistent store that holds the user's links and drafts.
export class ReviewCache {
  // An entire 100-card page can form a stack. Keep the byte budgets
  // even when a layer has unusually large body or check data.
  private details = new Entries<Snapshot>(20_000, 512_000, 100);
  private checks = new Entries<Activity>(20_000, 512_000, 100);
  private stacks = new Entries<Awaited<ReturnType<Client["stackPreview"]>>>(20_000, 512_000);
  private posts = new Entries<Timeline>(20_000, 1_000_000);
  private threads = new Entries<Array<Array<Comment>>>(20_000, 1_000_000);
  private patches = new Entries<Array<FileChange>>(300_000, 3_000_000);

  // User refreshes also bypass revision caches. Keep previously verified
  // patches across routine list polls, indexed by both sides of the diff.
  reset() {
    this.details.clear();
    this.checks.clear();
    this.stacks.clear();
    this.posts.clear();
    this.threads.clear();
  }

  // On a successful background poll keep full Conversations only while
  // the card's revision, membership and last update still agree. Other
  // entries already include that identity in their own keys.
  reconcile(cards: ReadonlyArray<Detail>) {
    const available = new Map(cards.map((pr) => [pr.number, snapshot(pr)]));
    this.details.retain((pr) => !!pr.updatedAt && available.get(pr.number) === snapshot(pr));
    this.stacks.retain((layers) =>
      layers.every(({ live }) => !!live.updatedAt && available.get(live.number) === snapshot(live)),
    );
  }

  preview(api: Pick<Client, "stackPreview">, layers: Array<Detail>, scope: ReadScope, active: Current) {
    return this.stacks.read(JSON.stringify(layers.map(snapshot)), active, () => api.stackPreview(layers, scope));
  }

  remember(pr: Snapshot) {
    this.details.put(String(pr.number), pr);
  }

  // Only for Conversation, Files changed and action previews.
  // Publishing, linking and all mutation preflights use the raw client.
  forPage(api: PageReads, current: Current): PageReads {
    return {
      pull: (number) => this.details.read(String(number), current, () => api.pull(number)),
      activity: (pr) => this.checks.read(snapshot(pr), current, () => api.activity(pr)),
      timeline: (pr, before) =>
        this.posts.read(JSON.stringify([snapshot(pr), before]), current, () => api.timeline(pr, before)),
      inline: (pr) => this.threads.read(snapshot(pr), current, () => api.inline(pr)),
      files: (pr, page) => {
        const key = JSON.stringify([...revision(pr), page]);
        return this.patches.read(key, current, () => api.files(pr, page));
      },
    };
  }
}

export const POLL_INTERVAL = 30_000;

export interface ListPosition {
  selected?: string;
  top?: string;
  folded: Array<"session" | "repository">;
}

interface Recent {
  pulls: Array<Detail>;
  scope: ReadScope;
  cache: ReviewCache;
  position?: ListPosition;
}

// Keep just the last fully loaded list for a brief return to the panel.
// The scope includes the session, checkout folder, discovered origin and branch,
// current session links, reports and work status. Recheck all of them first.
export class ListCache {
  private last?: Recent & { key: string; at: number; length: number };
  private verified = new WeakMap<Detail, number>();

  save(key: string, { pulls, scope, cache }: Recent, at: number) {
    const length = pulls.length <= 1000 ? JSON.stringify(pulls).length : Infinity;
    this.last = length <= 2_000_000 ? { key, at, length, pulls: [...pulls], scope, cache } : undefined;
  }

  rememberPosition(cache: ReviewCache, position: ListPosition) {
    if (this.last?.cache === cache) {
      this.last.position = position;
    }
  }

  resume(key: string) {
    if (!this.last || this.last.key !== key) {
      return;
    }
    const age = Date.now() - this.last.at;
    if (age < 0 || age >= 120_000) {
      return;
    }
    return { ...this.last, expires: this.last.at + POLL_INTERVAL };
  }

  clear() {
    this.last = undefined;
  }

  mark(pr: Detail) {
    if (!this.verified.has(pr)) {
      this.verified.set(pr, Date.now());
    }
    // A Conversation can discover a new revision or stack between list polls.
    // Keep the newer card without extending the list's deadline.
    if (this.last) {
      const index = this.last.pulls.findIndex((row) => row.number === pr.number);
      if (index < 0) {
        return this.clear();
      }
      this.last.length += JSON.stringify(pr).length - JSON.stringify(this.last.pulls[index]).length;
      if (this.last.length > 2_000_000) {
        return this.clear();
      }
      this.last.pulls[index] = pr;
    }
  }

  // For historical PRs and lists without stack metadata, only reuse
  // verified REST snapshots. Closed PRs can reopen and merged PRs can
  // change stacks without a new revision.
  reusable(previous: Detail, card: Detail | undefined) {
    const at = this.verified.get(previous);
    if (at === undefined) {
      return false;
    }
    const age = Date.now() - at;
    if (age < 0) {
      return false;
    }
    if (!card) {
      return previous.state !== "OPEN" && age < 300_000;
    }
    return (
      age < 90_000 &&
      !!card.updatedAt &&
      previous.updatedAt === card.updatedAt &&
      previous.state === "OPEN" &&
      card.state === "OPEN" &&
      previous.mergeable === card.mergeable &&
      previous.mergeStateStatus === card.mergeStateStatus &&
      previous.url === card.url &&
      previous.isDraft === card.isDraft &&
      previous.headRefOid === card.headRefOid &&
      previous.baseRefOid === card.baseRefOid &&
      previous.headRefName === card.headRefName &&
      previous.baseRefName === card.baseRefName &&
      previous.headRepository?.nameWithOwner === card.headRepository?.nameWithOwner
    );
  }
}
