import type { nextControlRequest, SpaceInfo } from "herdr";
import { exec, panes, spaces } from "herdr";
import type { Detail } from "../../../types/pulls.js";
import { sameVisit, visitFor } from "../checkout.js";
import { github } from "../github/client.js";
import { Review } from "../review/drafts.js";
import { discoverCheckout } from "../shared/projects/checkout.js";
import { isArray, isObject } from "../shared/json.js";

export type Request = Awaited<ReturnType<typeof nextControlRequest>>;
export type Args = NonNullable<Request["args"]>;
export type Target = Awaited<ReturnType<typeof target>>;

export function positive(value: unknown, name: string) {
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value <= 0) {
    throw new Error(`Expected a positive ${name}.`);
  }
  return value;
}

export function string(value: unknown, name: string) {
  if (typeof value !== "string" || !value.trim() || value.includes("\0")) {
    throw new Error(`Expected a non-empty ${name}.`);
  }
  return value;
}

export function revisions(pr: Detail) {
  return { number: pr.number, head: pr.headRefOid, base: pr.baseRefOid };
}

export function pins(args: Args) {
  if (
    [args.number, args.head, args.base, args.id].some((value) => value !== undefined) ||
    !isArray(args.targets) ||
    !args.targets.length ||
    args.targets.length > 100
  ) {
    throw new Error("Provide only targets, an ordered array of 1–100 pinned PRs.");
  }
  const seen = new Set<number>();
  return args.targets.map((entry) => {
    if (!isObject(entry) || Object.keys(entry).some((key) => !["number", "head", "base"].includes(key))) {
      throw new Error("Expected number, head and base for every target.");
    }
    const number = positive(entry.number, "PR number");
    if (seen.has(number)) {
      throw new Error("Select distinct PRs.");
    }
    seen.add(number);
    return { number, head: string(entry.head, "head commit"), base: string(entry.base, "base commit") };
  });
}

export function verifyRevision(args: Args, pr: Detail, required = false) {
  if (required || args.head !== undefined || args.base !== undefined) {
    const head = string(args.head, "head commit");
    const base = string(args.base, "base commit");
    if (head !== pr.headRefOid || base !== pr.baseRefOid) {
      throw new Error(`#${pr.number} changed. Inspect the current revisions and retry.`);
    }
  }
}

export function candidates(space: SpaceInfo) {
  const tabs = new Set(space.tabs.map((tab) => tab.id));
  return panes().filter((pane) => tabs.has(pane.tab) && pane.terminal);
}

// A request names the owning native session. An omitted pane is safe
// only if the session has one unambiguous checkout.
function resolve(args: Args) {
  const id = string(args.space, "space ID");
  const space = spaces().find((item) => item.id === id);
  if (!space) {
    throw new Error("Session is no longer available.");
  }
  if (space.machine) {
    throw new Error("Remote PR checkouts are unsupported.");
  }
  const available = candidates(space);
  if (args.pane === undefined && new Set(available.map((pane) => pane.cwd || space.folder)).size > 1) {
    throw new Error("Several checkouts in this session. Pass a pane ID.");
  }
  const pane = args.pane === undefined ? available[0] : available.find((item) => item.pane === args.pane);
  const visit = pane && visitFor(space, pane, pane.cwd || space.folder);
  if (!visit) {
    throw new Error("No local terminal checkout for this session and pane.");
  }
  return visit;
}

export async function target(args: Args, deadline: number) {
  const visit = resolve(args);
  const assertCurrent = () => {
    if (Date.now() >= deadline) {
      throw new Error("PR request expired.");
    }
    const current = resolve({ space: visit.space.id, pane: visit.pane });
    if (!sameVisit(visit, current)) {
      throw new Error("Session or checkout changed. Review the target again.");
    }
    return current;
  };
  const run: typeof exec = (...command) => {
    assertCurrent();
    return exec(...command);
  };
  const { repo, branch } = await discoverCheckout(run, visit.cwd);
  if (args.repo !== undefined && string(args.repo, "owner/repo").toLowerCase() !== repo.toLowerCase()) {
    throw new Error("The requested repository does not match the checkout.");
  }
  async function verify() {
    const current = await discoverCheckout(run, visit.cwd);
    assertCurrent();
    if (current.repo !== repo || current.branch !== branch) {
      throw new Error("Git origin or branch changed. Review the target again.");
    }
  }
  const identity = { space: visit.space.id, pane: visit.pane, terminal: visit.terminal, repo, branch };
  const review = new Review(localStorage, visit.space.id, repo);
  return { identity, visit, api: github(run, repo), review, verify, assertCurrent, run };
}
