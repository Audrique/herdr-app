import type { Storage } from "gpui-kit";
import type { SpaceInfo, PaneInfo } from "herdr";
import type { Pull, Detail, Anchor, Draft, Tracking } from "../../types/pulls.js";
import { urlFor } from "./github.js";

// A Desktop session is the machine-qualified space, not a tab, cwd, or
// saved project. A helper belongs to the nearest placed ancestor only.
export function reported(
  space: SpaceInfo,
  panes: PaneInfo[],
  terminals: ReturnType<typeof import("herdr").terminals>,
  repo: string,
) {
  const tabs = new Set(space.tabs.map((t) => t.id));
  const placed = new Map(panes.filter((p) => p.terminal).map((p) => [p.terminal, tabs.has(p.tab)]));
  const byId = new Map(terminals.map((t) => [t.address, t]));
  const numbers = new Set<number>();
  for (const terminal of terminals) {
    for (const [key, url] of Object.entries(terminal.labels ?? {})) {
      const match = /^herdr\.pr\.([1-9]\d*)$/.exec(key);
      if (!match) continue;
      const number = Number(match[1]);
      if (!Number.isSafeInteger(number) || String(url).toLowerCase() !== urlFor(repo, number).toLowerCase()) continue;
      let address: string | null | undefined = terminal.address;
      const seen = new Set<string>();
      while (address && !placed.has(address) && !seen.has(address)) {
        seen.add(address);
        address = byId.get(address)?.parent;
      }
      if (placed.get(address!)) numbers.add(number);
    }
  }
  return numbers;
}

const sameRepo = (pr: Pull, repo: string) => pr.headRepository?.nameWithOwner?.toLowerCase() === repo.toLowerCase();

// Only same-repo head branches can be another PR's base in this repo.
export function neighbors(pr: Pull, pulls: Pull[], repo: string) {
  return pulls.flatMap((other) => {
    if (other.number === pr.number) return [];
    if (sameRepo(other, repo) && other.headRefName === pr.baseRefName) return [{ label: "Base", pr: other }];
    if (sameRepo(pr, repo) && other.baseRefName === pr.headRefName) return [{ label: "Next", pr: other }];
    return [];
  });
}

export class Review {
  declare store: Storage;
  declare repo: string;
  declare key: string;

  constructor(store: Storage, space: string, repo: string) {
    this.store = store;
    this.repo = repo;
    this.key = JSON.stringify([space, repo.toLowerCase()]);
  }

  read(): Record<number, Tracking> {
    return JSON.parse(this.store.getItem(this.key) ?? "{}");
  }

  update(number: number, change: (item: Tracking) => void) {
    const data = this.read();
    data[number] ??= {};
    const item = data[number];
    change(item);
    if (!item.reason && !item.drafts?.length) delete data[number];
    this.store.setItem(this.key, JSON.stringify(data));
  }

  // A branch match is a useful association, not proof of authorship. Keep
  // explicit unpins so a refresh doesn't silently undo the user's choice.
  associate(pulls: Pull[], branch: string | null, reports: Iterable<number>) {
    const data = this.read();
    const before = JSON.stringify(data);
    for (const pr of pulls) {
      if (!branch || !sameRepo(pr, this.repo) || pr.headRefName !== branch) continue;
      data[pr.number] ??= {};
      data[pr.number].reason ??= "Branch";
    }
    for (const number of reports) {
      data[number] ??= {};
      const item = data[number];
      if (!item.reason || item.reason === "Branch") item.reason = "Reported";
    }
    if (JSON.stringify(data) !== before) this.store.setItem(this.key, JSON.stringify(data));
  }

  rows(pulls: Pull[]) {
    const data = this.read();
    const byNumber = new Map(pulls.map((pr) => [pr.number, pr]));
    const tracked = Object.entries(data)
      .filter(([, item]) => trackedBy(item))
      .map(([number]) => Number(number));
    return [...new Set([...tracked, ...byNumber.keys()])].map((number) => ({
      number,
      pr: byNumber.get(number),
      reason: trackedBy(data[number]),
      count: data[number]?.drafts?.length ?? 0,
    }));
  }

  drafts(number: number) {
    return this.read()[number]?.drafts ?? [];
  }

  save(number: number, draft: Draft) {
    this.update(number, (item) => {
      item.drafts ??= [];
      const drafts = item.drafts;
      const at = drafts.findIndex((d) => d.id === draft.id);
      if (at >= 0) drafts.splice(at, 1, ...(draft.body ? [draft] : []));
      else if (draft.body) drafts.push(draft);
    });
  }

  remove(number: number, draft: Draft) {
    this.update(number, (item) => {
      item.drafts = item.drafts?.filter((d) => d.id !== draft.id || d.body !== draft.body);
    });
  }
}

export function trackedBy(item: Tracking | undefined) {
  return (item?.reason !== "Hidden" && item?.reason) || (item?.drafts?.length ? "Drafts" : null);
}

export function location(anchor: Anchor | null | undefined) {
  return anchor ? `${anchor.path}:${anchor.line} (${anchor.side}, ${anchor.head.slice(0, 7)})` : "PR conversation";
}

export function handoff(pr: Detail, drafts: Draft[]) {
  // No GitHub prose, patch text or third-party comments in the agent task.
  const notes = drafts.map((draft, i) => `${i + 1}. ${location(draft.anchor)}\n${draft.body}`);
  return [
    `Review my notes for ${pr.url} (head ${pr.headRefOid}). Verify the checkout and revision before making changes. Do not publish comments or push without asking.`,
    ...notes,
  ].join("\n\n");
}
