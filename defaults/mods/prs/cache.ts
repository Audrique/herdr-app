import type { Activity, Comment, Detail, FileChange } from "../../types/pulls.js";
import type { github } from "./github.js";

type Client = ReturnType<typeof github>;
type Current = () => boolean;
type Snapshot = Awaited<ReturnType<Client["pull"]>>;

// Only completed, successful reads are shared. A pending request belongs to
// its page and can stop between commands when the user leaves that page.
class Entries<T> {
  private items = new Map<string, { value: T; at: number; size: number }>();
  private size = 0;

  private readonly lifetime: number;
  private readonly budget: number;

  constructor(lifetime: number, budget: number) {
    this.lifetime = lifetime;
    this.budget = budget;
  }

  clear() {
    this.items.clear();
    this.size = 0;
  }

  private remove(key: string) {
    this.size -= this.items.get(key)?.size ?? 0;
    this.items.delete(key);
  }

  get(key: string) {
    const item = this.items.get(key);
    if (!item) return;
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
    if (size > this.budget) return;
    while (this.items.size >= 24 || this.size + size > this.budget) this.remove(this.items.keys().next().value!);
    this.size += size;
    this.items.set(key, { value, at: Date.now(), size });
  }

  async read(key: string, current: Current, load: () => Promise<T>) {
    const value = this.get(key);
    if (value !== undefined) return value;
    const result = await load();
    if (current()) this.put(key, result);
    return result;
  }
}

const revision = (pr: Detail) => [pr.url, pr.number, pr.headRefOid, pr.baseRefOid];
const snapshot = (pr: Detail) => JSON.stringify([...revision(pr), pr.updatedAt, pr.state]);

// Owned by one PR panel and one checkout visit. These responses never go
// into the persistent store that holds the user's links and drafts.
export class ReviewCache {
  private details = new Entries<Snapshot>(20_000, 512_000);
  private checks = new Entries<Activity>(20_000, 512_000);
  private threads = new Entries<Comment[][]>(20_000, 1_000_000);
  private patches = new Entries<FileChange[]>(300_000, 3_000_000);

  // User refreshes also bypass revision caches. Keep previously verified
  // patches across routine list polls, indexed by both sides of the diff.
  reset() {
    this.details.clear();
    this.checks.clear();
    this.threads.clear();
  }

  remember(pr: Snapshot) {
    this.details.put(String(pr.number), pr);
  }

  // This adapter is used exclusively for Overview and Changes reads.
  // Publishing, linking and all mutation preflights use the raw client.
  forPage(api: Client, current: Current): Client {
    return {
      ...api,
      pull: (number) => this.details.read(String(number), current, () => api.pull(number)),
      activity: (pr) => this.checks.read(snapshot(pr), current, () => api.activity(pr)),
      conversation: (pr) => this.threads.read(snapshot(pr), current, () => api.conversation(pr)),
      files: (pr, page) => {
        const key = JSON.stringify([...revision(pr), page]);
        return this.patches.read(key, current, () => api.files(pr, page));
      },
    };
  }
}
