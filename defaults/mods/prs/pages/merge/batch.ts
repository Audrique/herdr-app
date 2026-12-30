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
) {
  if (merge && (pulls.length === 1 || pulls.every((pr) => pr.stack))) {
    return listMerge(panel, parent, pulls, cx);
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
  const numbers = plan.pulls.slice(0, 6).map((pr) => `#${pr.number}`);
  if (plan.pulls.length > numbers.length) {
    numbers.push(`+${plan.pulls.length - numbers.length} more`);
  }
  return [
    row("Cancel", (cx) => panel.back(cx)),
    { heading: bases.size === 1 ? `Into ${plan.pulls[0].baseRefName}` : `Into ${bases.size} branches` },
    prose(numbers.join(" · ")),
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
  const close = method === "close";
  const count = plan.pulls.length;
  const label = `${close ? "Close" : method === "queue" ? "Queue" : "Merge"} ${count} PR${count === 1 ? "" : "s"}`;
  const items = plan.pulls.map((pr, i) =>
    prose(
      `${result ? (i < page.done ? "✓ " : i === page.done ? "Check GitHub · " : "Not attempted · ") : ""}#${pr.number} ${pr.title}\n${pr.headRefName} (${pr.headRefOid.slice(0, 7)}) → ${pr.baseRefName} (${pr.baseRefOid.slice(0, 7)})`,
    ),
  );
  if (result) {
    return [row("Refresh pull requests", (cx) => panel.back(cx)), ...items];
  }
  return [
    row("Cancel", (cx) => panel.back(cx)),
    ...(close ? [prose("Close on GitHub without merging. Local drafts stay here.")] : []),
    prose("Runs in list order and stops at the first problem. Completed actions stay in effect."),
    ...items,
    { ...row(label, (cx) => panel.submitBatch(page, cx), close ? "On GitHub" : mergeMethods[method]), primary: !close },
  ];
}
