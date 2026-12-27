import type { PullRow, Stack } from "../../../../types/pulls.js";
import type { PullAction } from "../../github/mutations.js";
import { sessionStacks } from "../../review/drafts.js";
import { urlFor } from "../../shared/projects/checkout.js";
import type { RowActions } from "../controls.js";
import { row } from "../controls.js";
import { mergeControl } from "../merge/options.js";
import type { PageOf } from "../navigation.js";
import { prose, stackCount } from "../text.js";
import type { Context } from "gpui-kit";

export function stackBanner(panel: RowActions, stack: Stack, current?: number) {
  const title = stack.number && !stack.proposed ? "View stack" : "Preview stack";
  const index = stack.layers.findIndex(({ pr }) => pr.number === current);
  const position = stack.layers[index]?.position;
  const action = (cx: Context) =>
    panel.show(
      {
        kind: "stack",
        title: stack.number ? `${stack.proposed ? "Preview · " : ""}Stack #${stack.number}` : title,
        parent: panel.page,
        key: stack.key,
        member: current ?? stack.layers[0].pr.number,
        current,
        at: 1 + Math.max(0, index),
      },
      cx,
    );
  return {
    ...row(
      title,
      action,
      stack.base,
      stack.proposed ? `+${stack.proposed} new` : position ? `${position} of ${stack.size}` : stackCount(stack, "PR"),
      `stack:${stack.key}`,
    ),
    banner: stack,
  };
}

export function stackRows(panel: RowActions, page: PageOf<"stack">): Array<PullRow> {
  // Re-check membership on activation too. A refresh or unlink can remove
  // a layer while its preview is in the history.
  const linked = panel.session.review.rows(panel.session.pulls).flatMap(({ pr }) => (pr ? [pr] : []));
  const stack = sessionStacks(linked, panel.session.review.repo).get(page.member);
  if (!stack || stack.key !== page.key) {
    return [
      prose("This stack changed. Return to the session list to review it again."),
      row("Go back", (cx) => panel.back(cx)),
    ];
  }
  const visible = stack.layers.length;
  const tip = stack.layers[0].pr;
  const operation: PullAction | null = !stack.number
    ? { kind: "create", layers: stack.layers.map(({ pr }) => pr).reverse() }
    : stack.proposed
      ? {
          kind: "append",
          stack: stack.number,
          layers: stack.layers
            .slice(0, stack.proposed + 1)
            .map(({ pr }) => pr)
            .reverse(),
        }
      : null;
  return [
    {
      id: "stack-info",
      heading: stack.proposed
        ? `Add ${stack.proposed} to stack #${stack.number}`
        : stack.number
          ? "GitHub stack"
          : "Suggested stack",
      tag: stackCount(stack, "pull request"),
    },
    ...stack.layers.map(({ pr, position, above, below }) => ({
      ...row(
        pr.title,
        (cx) => (page.current === pr.number ? panel.back(cx) : panel.open(pr.number, cx)),
        null,
        null,
        `layer:${pr.number}`,
      ),
      pr,
      position,
      above,
      below: below || position === 1,
      proposed: !!stack.proposed && !pr.stack,
      tag: stack.proposed && pr.stack ? `In #${stack.number}` : undefined,
      current: page.current === pr.number,
    })),
    { id: "trunk", trunk: stack.base, above: stack.layers[visible - 1].position === 1 },
    ...(visible < stack.size ? [prose("Only pull requests loaded in this session are shown.")] : []),
    // Restacking is a separate GitHub merge-box action, not rebase-and-merge.
    // Do not run a local rebase or force-push the session checkout.
    ...(!operation && tip.state === "OPEN"
      ? [
          row(
            "Rebase stack on GitHub ↗",
            (cx) => cx.open_url(urlFor(panel.session.review.repo, tip.number)),
            `Open #${tip.number} · choose Rebase stack if shown`,
            null,
            `rebase-stack:${tip.number}`,
          ),
        ]
      : []),
    ...(!operation && visible === stack.size && tip.state === "OPEN" && !tip.isDraft
      ? [mergeControl(panel, tip, stack)]
      : []),
    ...(operation
      ? [
          row(
            stack.number ? `Add to stack #${stack.number}…` : "Create stack on GitHub…",
            (cx) => panel.confirmAction(operation, cx),
            stack.number
              ? `Review ${stack.proposed} proposed layer${stack.proposed === 1 ? "" : "s"}`
              : "Review the order before confirming",
            null,
            stack.number ? "extend-stack" : "create-stack",
          ),
        ]
      : []),
  ];
}
