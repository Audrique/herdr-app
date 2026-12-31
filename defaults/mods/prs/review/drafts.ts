import { isObject, isArray, parseJson } from "../shared/json.js";
import type { Storage } from "gpui-kit";
import type { PaneInfo } from "herdr";
import type { Detail, Anchor, Draft, Tracking, Layer, GitHubStack, Stack, PullRow } from "../../../types/pulls.js";

type Confirmed = Detail & { stack: GitHubStack };

import { urlFor } from "../shared/projects/checkout.js";

// A Desktop session is the machine-qualified space, not a tab, cwd, or
// saved project. A helper belongs to the nearest placed ancestor only.
export function reported(
  space: { tabs: Array<{ id: string }> },
  panes: Array<Pick<PaneInfo, "terminal" | "tab">>,
  terminals: Array<{ address: string; parent?: string | null; labels?: Record<string, string | undefined> | null }>,
  repo: string,
) {
  const tabs = new Set(space.tabs.map((t) => t.id));
  const placed = new Map<string, boolean>();
  for (const pane of panes) {
    if (pane.terminal) {
      placed.set(pane.terminal, tabs.has(pane.tab));
    }
  }
  const byId = new Map(terminals.map((t) => [t.address, t]));
  const numbers = new Set<number>();
  for (const terminal of terminals) {
    for (const [key, url] of Object.entries(terminal.labels ?? {})) {
      const match = /^herdr\.pr\.([1-9]\d*)$/.exec(key);
      if (!match) {
        continue;
      }
      const number = Number(match[1]);
      if (!Number.isSafeInteger(number) || String(url).toLowerCase() !== urlFor(repo, number).toLowerCase()) {
        continue;
      }
      let address: string | null | undefined = terminal.address;
      const seen = new Set<string>();
      while (address && !placed.has(address) && !seen.has(address)) {
        seen.add(address);
        address = byId.get(address)?.parent;
      }
      if (address && placed.get(address)) {
        numbers.add(number);
      }
    }
  }
  return numbers;
}

const sameRepo = (pr: Detail, repo: string) => pr.headRepository?.nameWithOwner?.toLowerCase() === repo.toLowerCase();

// Only same-repo head branches can be another PR's base in this repo.
export function neighbors(pr: Detail, pulls: Array<Detail>, repo: string) {
  return pulls.flatMap((other) => {
    if (other.number === pr.number) {
      return [];
    }
    if (sameRepo(other, repo) && other.headRefName === pr.baseRefName) {
      return [{ label: "Base", pr: other }];
    }
    if (sameRepo(pr, repo) && other.baseRefName === pr.headRefName) {
      return [{ label: "Next", pr: other }];
    }
    return [];
  });
}

// A stack only annotates the PRs already visible to this session. Keep
// GitHub's positions even when some layers aren't linked or loaded here.
function hasStack(pr: Detail): pr is Confirmed {
  return pr.stack !== null && pr.stack !== undefined;
}

export function sessionStacks(pulls: Array<Detail>, repo: string) {
  const result = new Map<number, Stack>(),
    confirmed = new Map<number, Array<Confirmed>>(),
    nativeHeads = new Map<string, Detail | null>(),
    heads = new Map<string, Detail | null>(),
    bases = new Map<string, Detail | null>();
  function record(number: number | null, size: number, base: string, layers: Array<Layer>, proposed = 0) {
    const key = JSON.stringify([
      number,
      size,
      base,
      proposed,
      layers.map(({ pr, position }) => [
        pr.number,
        position,
        pr.headRefOid,
        pr.baseRefOid,
        pr.headRefName,
        pr.baseRefName,
      ]),
    ]);
    // A session can see positions 4 and 2 without position 3. Do not
    // connect across the gap or look up the missing PR.
    const stack = {
      key,
      number,
      size,
      proposed,
      base,
      layers: layers.map(({ pr, position }, i) => ({
        pr,
        position,
        above: layers[i - 1]?.position === position + 1,
        below: layers[i + 1]?.position === position - 1,
      })),
    };
    for (const { pr } of layers) {
      result.set(pr.number, stack);
    }
  }
  for (const pr of pulls) {
    // GitHub retains merged layers even after their head branch goes away.
    // Only inferred relationships require two open, same-origin PRs.
    if (hasStack(pr)) {
      if (pr.state === "OPEN" && sameRepo(pr, repo) && pr.headRefName) {
        nativeHeads.set(pr.headRefName, nativeHeads.has(pr.headRefName) ? null : pr);
      }
      const { number } = pr.stack;
      if (!Number.isSafeInteger(number) || number < 1) {
        continue;
      }
      const group = confirmed.get(number);
      if (group) {
        group.push(pr);
      } else {
        confirmed.set(number, [pr]);
      }
      continue;
    }
    if (pr.state !== "OPEN" || !sameRepo(pr, repo) || !pr.headRefName || !pr.baseRefName) {
      continue;
    }
    // A duplicated branch is ambiguous. Never pick a parent or next
    // layer by arrival order.
    heads.set(pr.headRefName, heads.has(pr.headRefName) ? null : pr);
    bases.set(pr.baseRefName, bases.has(pr.baseRefName) ? null : pr);
  }
  for (const [number, members] of confirmed) {
    const { size, base } = members[0].stack;
    if (!Number.isSafeInteger(size) || size < 1 || typeof base?.ref !== "string" || !base.ref) {
      continue;
    }
    const layers = members.map((pr) => ({ pr, position: pr.stack.position })).sort((a, b) => b.position - a.position);
    if (
      layers.some(
        ({ pr, position }, i) =>
          pr.stack.size !== size ||
          pr.stack.base?.ref !== base.ref ||
          !Number.isSafeInteger(position) ||
          position < 1 ||
          position > size ||
          position === layers[i - 1]?.position,
      )
    ) {
      continue;
    }
    record(number, size, base.ref, layers);
  }

  // Start at the trunk so a cycle has no starting point. Ref names must
  // line up and the snapshots must agree on the shared branch revision.
  roots: for (const root of heads.values()) {
    if (!root || heads.has(root.baseRefName)) {
      continue;
    }
    const layers: Array<Layer> = [];
    let pr: Detail | null | undefined = root;
    while (pr) {
      if (heads.get(pr.headRefName) !== pr || nativeHeads.has(pr.headRefName) || layers.length >= 100) {
        continue roots;
      }
      layers.push({ pr, position: layers.length + 1 });
      const next = bases.get(pr.headRefName);
      if (next === null || (next && (!pr.headRefOid || next.baseRefOid !== pr.headRefOid))) {
        continue roots;
      }
      pr = next;
    }
    if (nativeHeads.has(root.baseRefName)) {
      // Only a unique, live tip can accept the new chain. Keep GitHub's
      // numbering and any gaps in the already linked layers below it.
      const tip = nativeHeads.get(root.baseRefName);
      if (!tip || bases.get(root.baseRefName) !== root || !tip.headRefOid || root.baseRefOid !== tip.headRefOid) {
        continue;
      }
      const stack = result.get(tip.number);
      if (
        !stack ||
        !stack.number ||
        tip.stack?.position !== stack.size ||
        layers.some((l) => l.pr.headRefName === stack.base)
      ) {
        continue;
      }
      const additions = layers.reverse().map(({ pr, position }) => ({ pr, position: position + stack.size }));
      record(
        stack.number,
        stack.size + additions.length,
        stack.base,
        [...additions, ...stack.layers],
        additions.length,
      );
    } else if (layers.length > 1) {
      record(null, layers.length, root.baseRefName, layers.reverse());
    }
  }
  return result;
}

// Ordinary gh pr create calls leave no Herdr label. Follow only the
// unambiguous same-origin chain below the checkout, never its dependents.
export function checkoutPulls(branch: string | null, pulls: Array<Detail>, repo: string) {
  if (!branch) {
    return [];
  }
  const matches = pulls.filter((pr) => pr.state === "OPEN" && sameRepo(pr, repo) && pr.headRefName === branch);
  if (matches.length !== 1) {
    return [];
  }
  const current = matches[0];
  const stack = sessionStacks(pulls, repo).get(current.number);
  if (!stack) {
    return [current.number];
  }
  return stack.layers.slice(stack.layers.findIndex((layer) => layer.pr === current)).map((layer) => layer.pr.number);
}

function savedDraft(value: unknown): value is Draft {
  if (!isObject(value) || typeof value.id !== "string" || typeof value.body !== "string") {
    return false;
  }
  const { anchor } = value;
  return (
    anchor === null ||
    anchor === undefined ||
    (isObject(anchor) &&
      typeof anchor.head === "string" &&
      typeof anchor.base === "string" &&
      typeof anchor.path === "string" &&
      (anchor.side === "LEFT" || anchor.side === "RIGHT") &&
      Number.isSafeInteger(anchor.line) &&
      (anchor.startLine === undefined || Number.isSafeInteger(anchor.startLine)))
  );
}

// Never replace an unreadable draft store with an empty set on the next save.
function savedReviews(value: unknown): value is Record<number, Tracking> {
  return (
    isObject(value) &&
    Object.entries(value).every(([key, item]) => {
      if (!/^[1-9]\d*$/.test(key) || !Number.isSafeInteger(Number(key)) || !isObject(item)) {
        return false;
      }
      const { reason, drafts } = item;
      return (
        (reason === undefined ||
          reason === "Checkout" ||
          reason === "Pinned" ||
          reason === "Reported" ||
          reason === "Branch" ||
          reason === "Hidden") &&
        (drafts === undefined || (isArray(drafts) && drafts.every(savedDraft)))
      );
    })
  );
}

export function newDraft(body: string, anchor?: Anchor | null): Draft {
  return { body, anchor, id: `${Date.now()}-${Math.random()}` };
}

export class Review {
  readonly store: Pick<Storage, "getItem" | "setItem">;
  readonly repo: string;
  readonly key: string;

  constructor(store: Pick<Storage, "getItem" | "setItem">, space: string, repo: string) {
    this.store = store;
    this.repo = repo;
    this.key = JSON.stringify([space, repo.toLowerCase()]);
  }

  read(): Record<number, Tracking> {
    const data = parseJson(this.store.getItem(this.key) ?? "{}");
    if (!savedReviews(data)) {
      throw new Error("Cannot read saved PR notes. Local data was left untouched.");
    }
    return data;
  }

  update(number: number, change: (item: Tracking) => void) {
    const data = this.read();
    data[number] ??= {};
    const item = data[number];
    change(item);
    if (!item.reason && !item.drafts?.length) {
      delete data[number];
    }
    this.store.setItem(this.key, JSON.stringify(data));
  }

  setLinked(number: number, linked: boolean) {
    this.update(number, (item) => {
      item.reason = linked ? "Pinned" : "Hidden";
    });
  }

  private include(data: Record<number, Tracking>, reports: Iterable<number>, reason: "Reported" | "Checkout") {
    let changed = false;
    for (const number of reports) {
      data[number] ??= {};
      const item = data[number];
      if (!item.reason || item.reason === "Branch" || (item.reason === "Checkout" && reason === "Reported")) {
        item.reason = reason;
        changed = true;
      }
    }
    return changed;
  }

  associate(reports: Iterable<number>, reason: "Reported" | "Checkout" = "Reported") {
    const data = this.read();
    if (this.include(data, reports, reason)) {
      this.store.setItem(this.key, JSON.stringify(data));
    }
  }

  rows(pulls: Array<Detail>, discovered?: { reports: Iterable<number>; branch: string | null }) {
    const data = this.read();
    if (discovered) {
      // Read-only discovery projects the same automatic links without
      // creating or updating a stored review for an unopened session.
      this.include(data, discovered.reports, "Reported");
      this.include(data, checkoutPulls(discovered.branch, pulls, this.repo), "Checkout");
    }
    const byNumber = new Map(pulls.map((pr) => [pr.number, pr]));
    return Object.entries(data).flatMap(([key, item]) => {
      const number = Number(key);
      const reason = trackedBy(item);
      if (!reason) {
        return [];
      }
      return [{ number, pr: byNumber.get(number), reason, count: item.drafts?.length ?? 0 }];
    });
  }

  drafts(number: number) {
    return this.read()[number]?.drafts ?? [];
  }

  save(number: number, draft: Draft) {
    this.update(number, (item) => {
      item.drafts ??= [];
      const drafts = item.drafts;
      const at = drafts.findIndex((d) => d.id === draft.id);
      if (at >= 0) {
        drafts.splice(at, 1, ...(draft.body ? [draft] : []));
      } else if (draft.body) {
        drafts.push(draft);
      }
    });
  }

  remove(number: number, draft: Draft) {
    this.removePublished(number, [draft]);
  }

  removePublished(number: number, published: Array<Draft>) {
    const sent = new Map(published.map((d) => [d.id, d]));
    this.update(number, (item) => {
      item.drafts = item.drafts?.filter((d) => !sameDraft(d, sent.get(d.id)));
    });
  }

  checkDraft(number: number, reviewed: Draft) {
    if (!this.drafts(number).some((draft) => sameDraft(draft, reviewed))) {
      throw new Error("Local comment changed. Review it again.");
    }
  }

  checkNotes(number: number, reviewed: Array<Draft>) {
    const current = this.drafts(number).filter((draft) => draft.body.trim());
    if (current.length !== reviewed.length || reviewed.some((d, i) => !sameDraft(d, current[i]))) {
      throw new Error("Local comments changed. Review them again.");
    }
  }
}

function sameDraft(a: Draft, b: Draft | undefined) {
  return b && a.id === b.id && a.body === b.body && JSON.stringify(a.anchor) === JSON.stringify(b.anchor);
}

// Context rows have two coordinates. A selection containing deletions must
// use the old ones, even when both ends are context. Thread cards are UI only.
export function rangeAnchor(rows: Array<PullRow>, from: number, to: number): Anchor {
  const selected = rows.slice(from, to + 1).filter((r) => !r.threads);
  const first = selected[0]?.anchor;
  if (!first || selected.some((r) => !r.anchor || r.anchor.path !== first.path)) {
    throw new Error("Select code in one hunk.");
  }
  const left = selected.some((r) => typeof r.newLine !== "number");
  const lines = selected.map((r) => (left ? r.oldLine : r.newLine));
  const start = lines[0];
  if (typeof start !== "number" || lines.some((line, i) => line !== start + i)) {
    throw new Error("Select one side of the change.");
  }
  const anchor: Anchor = { ...first, side: left ? "LEFT" : "RIGHT", line: start + lines.length - 1 };
  if (lines.length > 1) {
    anchor.startLine = start;
  }
  return anchor;
}

export function trackedBy(item: Tracking | undefined) {
  return item?.reason === "Pinned"
    ? "Linked"
    : item?.reason === "Reported"
      ? "Reported"
      : item?.reason === "Checkout"
        ? "Branch"
        : null;
}

export function location(anchor: Anchor | null | undefined) {
  if (!anchor) {
    return "PR conversation";
  }
  const lines = anchor.startLine === undefined ? anchor.line : `${anchor.startLine}–${anchor.line}`;
  return `${anchor.path}:${lines} (${anchor.side}, ${anchor.head.slice(0, 7)})`;
}

export function handoff(pr: Detail, drafts: Array<Draft>) {
  // No GitHub prose, patch text or third-party comments in the agent task.
  const notes = drafts.map((draft, i) => `${i + 1}. ${location(draft.anchor)}\n${draft.body}`);
  const request = notes.length === 1 ? "Address this review comment" : `Address all ${notes.length} review comments`;
  return [
    `${request} for ${pr.url} (head ${pr.headRefOid}). Verify the checkout and revision before making changes. Report the resolution of each comment and tests run. Do not publish comments or push without asking.`,
    ...notes,
  ].join("\n\n");
}
