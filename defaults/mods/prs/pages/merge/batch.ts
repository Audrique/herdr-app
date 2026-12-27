import type { Context } from "gpui-kit";
import type { Detail, PullRow } from "../../../../types/pulls.js";
import { mergeMethods, planBatch } from "../../github/mutations.js";
import type { RowActions } from "../controls.js";
import { row } from "../controls.js";
import type { PageOf } from "../navigation.js";
import { prose } from "../text.js";

export function prepareBatch(
  panel: RowActions,
  parent: PageOf<"list">,
  pulls: Array<Detail>,
  merge: boolean,
  cx: Context,
) {
  panel.load(
    {
      kind: "batch",
      done: 0,
      title: merge ? "Merge selected PRs" : "Close PRs on GitHub?",
      parent,
      method: merge ? undefined : "close",
    },
    cx,
    async (api) => ({ plan: await planBatch(api, pulls, merge) }),
  );
}

export function batchRows(panel: RowActions, page: PageOf<"batch">): Array<PullRow> {
  const { plan, method, result } = page;
  if (!plan) {
    return [];
  }
  const close = method === "close";
  const count = plan.pulls.length;
  const label = `${close ? "Close" : "Merge"} ${count} PR${count === 1 ? "" : "s"}`;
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
    prose("In list order. Stops at the first problem; completed actions cannot be undone here."),
    ...items,
    ...(method
      ? [row(label, (cx) => panel.submitBatch(page, cx), close ? "On GitHub" : mergeMethods[method])]
      : plan.methods
          .filter((choice) => choice !== "close")
          .map((choice) =>
            row(`${mergeMethods[choice]}…`, (cx) =>
              panel.show({ kind: "batch", done: 0, parent: page, plan, method: choice, title: `${label}?` }, cx),
            ),
          )),
  ];
}
