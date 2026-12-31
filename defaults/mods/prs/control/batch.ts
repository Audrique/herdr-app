import type { Detail } from "../../../types/pulls.js";
import { planBatch, publishBatch } from "../github/mutations.js";
import type { BatchMethod, BatchPlan } from "../github/mutations.js";
import { rejected } from "../github/receipts.js";
import type { ReadScope } from "../github/responses.js";
import { mergePreview } from "../pages/merge/preview.js";
import type { Execution, Outcome, Proposal } from "./confirm.js";
import type { Target } from "./target.js";

type Step = "Not sent" | "Unconfirmed" | "Pending" | "Queued" | "Merged" | "Closed" | "Failed" | "Changed";
type Entry = { number: number; state: Step };

function unsettled(step: Step) {
  return step === "Pending" || step === "Queued" || step === "Unconfirmed";
}

function outcome(
  pulls: Array<Detail>,
  method: BatchMethod,
  viewer: string,
  rows: Array<Entry>,
  error?: string,
): Outcome {
  const close = method === "close";
  const expected = close ? "Closed" : "Merged";
  const stopped = rows.find((row) => row.state !== expected && !unsettled(row.state));
  const active = rows.filter((row) => unsettled(row.state));
  const finished = rows.filter((row) => row.state === expected).length;
  const detail = { layers: rows, note: `${finished} of ${rows.length} ${close ? "closed" : "merged"}` };
  if (finished === rows.length) {
    return { state: close ? "closed" : "merged", detail };
  }
  const problem = error ?? (stopped ? `Stopped at #${stopped.number}. Review the individual outcomes.` : undefined);
  const state = rows.some((row) => row.state === "Unconfirmed")
    ? "unconfirmed"
    : rows.some((row) => row.state === "Pending")
      ? "pending"
      : stopped
        ? finished || active.length
          ? "partial"
          : "failed"
        : "queued";
  return {
    state,
    detail,
    error: problem,
    // Observing a stopped batch never starts any remaining operation.
    observe: !active.length
      ? undefined
      : async (api) => {
          const next = rows.map((row) => ({ ...row }));
          const pending = pulls.filter((_, index) => unsettled(next[index].state));
          for (let index = 0; index < pending.length; index += 25) {
            const observed = await api.outcomes(pending.slice(index, index + 25), viewer);
            for (const row of next) {
              const value = observed.get(row.number);
              if (!value || !unsettled(row.state)) {
                continue;
              }
              if (value === "Open") {
                if (row.state === "Queued") {
                  row.state = "Pending";
                }
              } else if (value === "Queued" && close) {
                row.state = "Unconfirmed";
              } else {
                row.state = value;
              }
            }
          }
          const keepError = next.some((row) => row.state === "Failed" || row.state === "Unconfirmed");
          return outcome(pulls, method, viewer, next, keepError ? error : undefined);
        },
  };
}

function checkMethod(plan: BatchPlan, method: BatchMethod, scope: ReadScope) {
  if (
    !plan.methods.includes(method) ||
    (method !== "close" && (plan.options?.viewer !== scope.viewer || plan.options.repository !== scope.repository))
  ) {
    throw new Error("Cannot verify a common method, account and repository. Review the selection.");
  }
}

async function execute(
  work: Execution,
  plan: BatchPlan,
  method: BatchMethod,
  scope: ReadScope,
  links: (target: Target) => void,
) {
  const { target, cx, dispatch, verify } = work;
  // Validate the entire selection before the first write. The ordinary
  // publisher then revalidates each PR against any base advanced by us.
  links(target);
  const current = await planBatch(target.api, plan.pulls, method !== "close");
  checkMethod(current, method, scope);
  const rows: Array<Entry> = plan.pulls.map(({ number }) => ({ number, state: "Not sent" }));
  const success = method === "close" ? "Closed" : method === "queue" ? "Queued" : "Merged";
  let index = 0;
  try {
    const stopped = await publishBatch(
      target.api,
      plan,
      method,
      (i) => {
        if (i > 0) {
          rows[i - 1].state = success;
        }
        index = i;
      },
      (ms) => cx.sleep(ms),
      async () => {
        await verify();
        links(target);
        dispatch();
        rows[index].state = "Unconfirmed";
      },
    );
    rows[index].state = stopped === "pending" ? "Pending" : stopped === "merged" ? "Merged" : success;
  } catch (error) {
    if (rows[index].state === "Not sent" || rejected(error)) {
      rows[index].state = "Failed";
    }
    return outcome(plan.pulls, method, scope.viewer, rows, error instanceof Error ? error.message : String(error));
  }
  return outcome(plan.pulls, method, scope.viewer, rows);
}

export async function independent(
  target: Target,
  selected: Array<Detail>,
  method: BatchMethod,
  scope: ReadScope,
  links: (target: Target) => void,
): Promise<Proposal> {
  const close = method === "close";
  const plan = await planBatch(target.api, selected, !close);
  checkMethod(plan, method, scope);
  return {
    action: close ? "close" : "merge",
    pulls: plan.pulls,
    locks: plan.options ? [`settings:${plan.options.policy.id}`] : [],
    preview: {
      method,
      independent: plan.pulls.map((pr) => ({
        number: pr.number,
        destination: pr.baseRefName,
        effect: method === "close" ? "Close without merging" : mergePreview([pr]).effect[method],
      })),
      warnings: plan.warnings ?? [],
    },
    execute: (work) => execute(work, plan, method, scope, links),
  };
}
