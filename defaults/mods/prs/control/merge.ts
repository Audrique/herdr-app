import type { Detail } from "../../../types/pulls.js";
import { checkPull, mergeOptions, methodsFor, publishAction } from "../github/mutations.js";
import { refreshOutcome } from "../github/receipts.js";
import type { MergeResult } from "../github/receipts.js";
import { sameScope } from "../github/responses.js";
import type { ReadScope } from "../github/responses.js";
import { reviewMerge } from "../pages/merge/options.js";
import { mergePreview } from "../pages/merge/preview.js";
import type { Outcome, Proposal } from "./confirm.js";
import { independent } from "./batch.js";
import { projectedLinks } from "./read.js";
import type { Args, Target } from "./target.js";
import { pins, positive, verifyRevision } from "./target.js";

function receipt(layers: Array<Detail>, viewer: string, result: MergeResult, method: string): Outcome {
  const state = result.status === "enqueued" ? "queued" : result.status === "merged" ? "merged" : "pending";
  return {
    state,
    detail: {
      note: result.note,
      layers: layers.map((pr) => ({
        number: pr.number,
        state:
          pr.state === "MERGED" || state === "merged" ? "Merged" : (result.outcomes?.get(pr.number) ?? "Unconfirmed"),
      })),
    },
    observe:
      state === "merged"
        ? undefined
        : async (api) => receipt(layers, viewer, await refreshOutcome(api, layers, viewer, result, method), method),
  };
}

function methodFor(args: Args) {
  const { method } = args;
  if (method !== "merge" && method !== "squash" && method !== "rebase" && method !== "queue") {
    throw new Error("Specify a merge method: merge, squash, rebase or queue.");
  }
  return method;
}

async function selection(target: Target, args: Args, scope: ReadScope) {
  if (args.id !== undefined) {
    throw new Error("A pull request action cannot target a review draft.");
  }
  const exact = args.targets !== undefined;
  const requested = exact
    ? pins(args)
    : [{ number: positive(args.number, "PR number"), head: args.head, base: args.base }];
  const pulls = await target.api.openPulls((current) => {
    if (!sameScope(scope, current)) {
      throw new Error("Cannot verify GitHub account or repository for this selection.");
    }
  });
  const selected: Array<Detail> = [];
  for (const pin of requested) {
    const member = pulls.find((pr) => pr.number === pin.number);
    if (!member) {
      throw new Error(`#${pin.number} is not open in this repository.`);
    }
    verifyRevision(pin, member, true);
    if (member.stack === undefined) {
      const current = await target.api.pull(pin.number);
      if (current.stack === undefined) {
        throw new Error(`Cannot verify membership for #${pin.number}.`);
      }
      checkPull({ ...member, stack: current.stack }, current);
      selected.push(current);
    } else {
      selected.push(member);
    }
  }
  // An explicit selection never expands to include another open PR.
  // Choosing one card can include earlier dependencies, as shown by m.
  const linked = projectedLinks(target, pulls);
  const links = (layers: Array<Detail>) => {
    const required = linked.filter(({ number }) => layers.some((pr) => number === pr.number));
    return (target: Target) => {
      const now = new Set(projectedLinks(target, pulls).map((row) => row.number));
      if (required.some(({ number }) => !now.has(number))) {
        throw new Error("Session links changed. Review the selection again.");
      }
    };
  };
  return { selected, pulls, links, exact };
}

export async function pullAction(target: Target, args: Args, scope: ReadScope): Promise<Proposal> {
  const method = args.action === "close" ? "close" : methodFor(args);
  if (method === "close" && args.method !== undefined) {
    throw new Error("Closing cannot use a merge method.");
  }
  const { selected, pulls, links, exact } = await selection(target, args, scope);
  if (method === "close" || (selected.length > 1 && selected.every((pr) => !pr.stack))) {
    return independent(target, selected, method, scope, links(selected));
  }
  const { layers, queue, warnings } = await reviewMerge(target.api, selected, pulls, exact ? "visual" : "card", scope);
  const top = layers.at(-1);
  if (!top) {
    throw new Error("Select an open PR.");
  }
  const options = await mergeOptions(target.api, top);
  if (
    options.viewer !== scope.viewer ||
    options.repository !== scope.repository ||
    !methodsFor(options, queue).includes(method)
  ) {
    throw new Error("Merge method unavailable. Check the GitHub account, permissions and branch rules.");
  }
  const summary = mergePreview(layers);
  const linked = links(layers);
  return {
    action: "merge",
    pulls: layers,
    locks: [`settings:${options.policy.id}`],
    preview: {
      method,
      destination: summary.destination,
      scope: summary.scope,
      effect: summary.effect[method],
      open: summary.open.map((pr) => pr.number),
      warnings,
    },
    async execute({ target, cx, verify, dispatch }) {
      linked(target);
      const result = await publishAction(
        target.api,
        { kind: "merge", method, layers, options },
        (ms) => cx.sleep(ms),
        async () => {
          await verify();
          linked(target);
          dispatch();
        },
      );
      if ("stack" in result) {
        throw new Error("Expected a merge receipt.");
      }
      return receipt(layers, scope.viewer, result, method);
    },
  };
}
