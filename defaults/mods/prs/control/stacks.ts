import type { Detail, Stack } from "../../../types/pulls.js";
import { checkPull, publishAction } from "../github/mutations.js";
import { stackEdit } from "../pages/pulls/stack.js";
import { sessionStacks } from "../review/drafts.js";
import type { Proposal } from "./confirm.js";
import { projectedLinks } from "./read.js";
import type { Args, Target } from "./target.js";
import { pins, positive, revisions, verifyRevision } from "./target.js";

function linkedStack(target: Target, pulls: Array<Detail>, number: number) {
  const members = projectedLinks(target, pulls).flatMap(({ pr }) => (pr ? [pr] : []));
  return sessionStacks(members, target.identity.repo).get(number);
}

function describe(stack?: Stack) {
  if (!stack) {
    return null;
  }
  return {
    number: stack.number,
    size: stack.size,
    destination: stack.base,
    partial: stack.layers.length !== stack.size,
    layers: [...stack.layers].reverse().map(({ pr, position }) => ({
      ...revisions(pr),
      position,
      title: pr.title,
      state: pr.state,
      branch: pr.headRefName,
      native: !!pr.stack,
      membershipKnown: pr.stack !== undefined,
    })),
  };
}

// Confirmed repository membership and compatible session proposals are
// separate projections. Never infer GitHub membership from branch names.
export async function inspectStack(target: Target, args: Args) {
  const pr = await target.api.pull(positive(args.number, "PR number"));
  verifyRevision(args, pr);
  const pulls = await target.api.openPulls();
  const current = pulls.find((p) => p.number === pr.number);
  if (current) {
    checkPull({ ...current, stack: current.stack === undefined ? pr.stack : current.stack }, pr);
  }
  const members = [pr, ...pulls.filter((layer) => layer.number !== pr.number)];
  const native =
    pr.stack &&
    sessionStacks(
      members.filter((p) => p.stack),
      target.identity.repo,
    ).get(pr.number);
  const session = linkedStack(target, members, pr.number);
  const edit = session && stackEdit(session);
  return {
    ...target.identity,
    source: "github",
    pr: revisions(pr),
    membershipKnown: pr.stack !== undefined || current?.stack === null,
    github: describe(native ?? undefined),
    session: describe(session),
    proposal: edit ? { action: edit.kind, targets: edit.layers.map(revisions) } : null,
  };
}

function compatible(target: Target, pulls: Array<Detail>, selected: ReturnType<typeof pins>, action: string) {
  const stack = linkedStack(target, pulls, selected[0].number);
  const operation = stack && stackEdit(stack);
  if (!stack || !operation || operation.kind !== action || operation.layers.length !== selected.length) {
    throw new Error("No matching linked stack proposal. Check prs.stack again.");
  }
  for (const [index, layer] of operation.layers.entries()) {
    if (selected[index].number !== layer.number) {
      throw new Error("Use the complete proposal in base-to-tip order.");
    }
    verifyRevision(selected[index], layer, true);
  }
  return { stack, operation };
}

export async function editStack(target: Target, args: Args): Promise<Proposal> {
  const selected = pins(args);
  if (selected.length < 2 || (args.action !== "create" && args.action !== "append")) {
    throw new Error("Provide the complete proposal from prs.stack.");
  }
  const pulls = await target.api.openPulls();
  const { stack, operation } = compatible(target, pulls, selected, args.action);
  const layers = [];
  for (const pr of operation.layers) {
    const live = await target.api.pull(pr.number);
    checkPull(pr, live);
    if (live.stack === undefined && pr.stack === undefined) {
      throw new Error(`Cannot verify stack membership for #${pr.number}.`);
    }
    layers.push(live);
  }
  const action = { ...operation, layers };
  const append = action.kind === "append";
  return {
    action: action.kind,
    pulls: layers,
    locks: [],
    preview: {
      stack: stack.number,
      destination: stack.base,
      tip: append ? layers[0].number : undefined,
      adding: (append ? layers.slice(1) : layers).map((layer) => layer.number),
    },
    async execute({ target, cx, verify, dispatch }) {
      const current = await target.api.openPulls();
      const recheck = () => {
        if (compatible(target, current, selected, action.kind).stack.key !== stack.key) {
          throw new Error("Stack or session links changed. Preview the proposal again.");
        }
      };
      recheck();
      const result = await publishAction(
        target.api,
        action,
        (ms) => cx.sleep(ms),
        async () => {
          await verify();
          recheck();
          dispatch();
        },
      );
      if (!("stack" in result)) {
        throw new Error("Expected a stack receipt.");
      }
      return { state: result.status, detail: { stack: result.stack, added: result.added } };
    },
  };
}
