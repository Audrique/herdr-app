import type { Context } from "gpui-kit";
import type { Detail, PullRow } from "../../../../types/pulls.js";
import type { BatchPlan } from "../../github/mutations.js";
import { mergeMethods, planBatch } from "../../github/mutations.js";
import type { RowActions } from "../controls.js";
import { row } from "../controls.js";
import type { PageOf } from "../navigation.js";
import { listMerge, methodRow } from "./options.js";
import { prose } from "../text.js";

export function prepareBatch(
  panel: RowActions,
  parent: PageOf<"list">,
  pulls: Array<Detail>,
  merge: boolean,
  cx: Context,
  source: "visual" | "card",
) {
  if (merge && (pulls.length === 1 || pulls.every((pr) => pr.stack))) {
    return listMerge(panel, parent, pulls, cx, source);
  }
  panel.load(
    {
      kind: "batch",
      done: 0,
      title: merge ? `Merge ${pulls.length} PRs` : "Close PRs on GitHub?",
      parent,
      method: merge ? undefined : "close",
    },
    cx,
    async (api) => {
      const plan = await planBatch(api, pulls, merge);
      const at = merge ? choices(panel, plan).findIndex((item) => item.preferred) : 0;
      return { plan, at: Math.max(0, at) };
    },
  );
}

function choices(panel: RowActions, plan: BatchPlan): Array<PullRow> {
  const methods = plan.methods.filter((choice) => choice !== "close");
  const preferred = methods.find((choice) => choice === plan.options?.preferred) ?? methods[0];
  const bases = new Set(plan.pulls.map((pr) => pr.baseRefName));
  return [
    { heading: bases.size === 1 ? `Into ${plan.pulls[0].baseRefName}` : `Into ${bases.size} branches` },
    ...(plan.warnings ?? []).map(prose),
    ...methods.map((method) =>
      methodRow(method, method === preferred, (cx) =>
        panel.show(
          {
            kind: "batch",
            done: 0,
            parent: panel.page,
            plan,
            method,
            title: `${method === "queue" ? "Queue" : "Merge"} ${plan.pulls.length} PRs?`,
          },
          cx,
        ),
      ),
    ),
  ];
}

export function batchRows(panel: RowActions, page: PageOf<"batch">): Array<PullRow> {
  const { plan, method, result } = page;
  if (!plan) {
    return [];
  }
  if (!method) {
    return choices(panel, plan);
  }
  if (result) {
    const { stopped } = page;
    if (method === "close" && !stopped) {
      return [];
    }
    const verb = method === "close" ? "Closed" : method === "queue" ? "Queued" : "Merged";
    return plan.pulls.map<PullRow>((pr, i) => {
      const item = { id: `outcome:${pr.number}`, title: `#${pr.number}` };
      if (!stopped || i < page.done) {
        return { ...item, status: method === "queue" ? "Pending" : "Passed", tag: verb };
      }
      if (i > page.done) {
        return { ...item, status: "Skipped" };
      }
      return stopped.status === "Merged"
        ? { ...item, status: "Passed", tag: "Merged" }
        : { ...item, status: stopped.status, subtitle: stopped.status === "Failed" ? stopped.message : undefined };
    });
  }
  if (method !== "close") {
    return [{ ...row(mergeMethods[method], (cx) => panel.submitBatch(page, cx)), primary: true }];
  }
  const count = plan.pulls.length;
  return [
    row("Cancel", (cx) => panel.back(cx)),
    prose(plan.pulls.map((pr) => `#${pr.number}`).join(" · ")),
    row(`Close ${count} PR${count === 1 ? "" : "s"}`, (cx) => panel.submitBatch(page, cx), "On GitHub"),
  ];
}
