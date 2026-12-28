import type { Activity, Detail, PullRow, Stack } from "../../../../types/pulls.js";
import { mergeStatus } from "../../github/client.js";
import { mergeLayers } from "../../github/mutations.js";
import type { PullAction } from "../../github/mutations.js";
import { sessionStacks } from "../../review/drafts.js";
import { urlFor } from "../../shared/projects/checkout.js";
import type { RowActions } from "../controls.js";
import { row } from "../controls.js";
import { mergeControl } from "../merge/options.js";
import type { PageOf } from "../navigation.js";
import { prose, stackCount } from "../text.js";
import type { Context } from "gpui-kit";

// The badge describes GitHub membership, even when this branch also
// has suggested additions. Include the PR being read without linking
// it or revealing any other unlinked layers in the session.
export function nativeStack(pr: Detail, linked: Array<Detail>, repo: string) {
  if (!pr.stack) {
    return;
  }
  const members = linked.filter((layer) => layer.stack?.number === pr.stack?.number && layer.number !== pr.number);
  return sessionStacks([pr, ...members], repo).get(pr.number);
}

export function stackBanner(panel: RowActions, stack: Stack, current?: number) {
  const title = stack.number && !stack.proposed ? "View stack" : "Preview stack";
  const index = stack.layers.findIndex(({ pr }) => pr.number === current);
  const position = stack.layers[index]?.position;
  const navigator = !!current && !!stack.number && !stack.proposed;
  const action = (cx: Context) =>
    panel.show(
      {
        kind: "stack",
        title: stack.number ? `${stack.proposed ? "Preview · " : ""}Stack #${stack.number}` : title,
        parent: panel.page,
        key: stack.key,
        member: current ?? stack.layers[0].pr.number,
        current,
        navigator,
        at: (navigator ? 0 : 1) + Math.max(0, index),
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
  const repo = panel.session.review.repo;
  const stack =
    page.navigator && page.parent?.pr
      ? nativeStack(page.parent.pr, linked, repo)
      : sessionStacks(linked, repo).get(page.member);
  if (!stack || stack.key !== page.key) {
    return [
      prose("This stack changed. Return to the session list to review it again."),
      row("Go back", (cx) => panel.back(cx)),
    ];
  }
  if (page.navigator) {
    return mapLayers(panel, stack, { current: page.current, source: "navigator" });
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
      ...(!operation ? { mapHeader: stackStatus(tip, stack) } : null),
      heading: stack.proposed
        ? `Add ${stack.proposed} to stack #${stack.number}`
        : stack.number
          ? "GitHub stack"
          : "Suggested stack",
      tag: stackCount(stack, "pull request"),
    },
    ...mapLayers(panel, stack, { current: page.current, source: "stack" }),
    // Restacking is a separate GitHub merge-box action, not rebase-and-merge.
    // Do not run a local rebase or force-push the session checkout.
    ...(!operation && tip.state === "OPEN" && needsRebase(stack)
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
      ? [stackMerge(panel, tip, stack)]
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

function mapLayers(
  panel: RowActions,
  stack: Stack,
  {
    current,
    source,
    activity,
  }: { current?: number; source: "box" | "stack" | "navigator"; activity?: Activity | null },
): Array<PullRow> {
  const visible = stack.layers.length;
  return [
    ...stack.layers.map(({ pr, position, above, below }, index) => ({
      ...row(
        pr.title,
        (cx) => (current === pr.number ? panel.page?.kind === "stack" && panel.back(cx) : panel.open(pr.number, cx)),
        null,
        null,
        `layer:${pr.number}`,
      ),
      pr,
      map: true,
      compact: source === "navigator",
      activity: current === pr.number ? activity : undefined,
      mapLabel: !index && source === "box" && stack.number ? `Stack #${stack.number}` : undefined,
      position,
      above,
      below: below || position === 1,
      proposed: !!stack.proposed && !pr.stack,
      tag: stack.proposed && pr.stack ? `In #${stack.number}` : undefined,
      current: current === pr.number,
    })),
    { id: "trunk", map: true, trunk: stack.base, above: stack.layers[visible - 1].position === 1 },
    ...(visible < stack.size ? [prose("Only pull requests loaded in this session are shown.")] : []),
  ];
}

function needsRebase(stack: Stack) {
  return stack.layers.some(({ pr }) => pr.state === "OPEN" && pr.mergeStateStatus === "BEHIND");
}

function stackStatus(pr: Detail, stack: Stack, activity?: Activity | null) {
  const prefix = mergeLayers(pr, stack);
  const open = prefix.filter((layer) => layer.state === "OPEN");
  const ready =
    pr.state === "OPEN" &&
    prefix.length > 0 &&
    prefix.every(
      (layer) =>
        layer.state === "MERGED" ||
        (layer.state === "OPEN" && mergeStatus(layer, layer.number === pr.number ? activity : null).color === "ansi2"),
    );
  const count = open.length - 1;
  const message =
    count > 0
      ? `Merging this pull request will also merge ${count} pull request${count === 1 ? "" : "s"} below it.`
      : pr.state === "OPEN" && prefix.length
        ? `Merge into ${stack.base}`
        : stackCount(stack, "pull request");
  return { ready, message };
}

function stackMerge(panel: RowActions, pr: Detail, stack: Stack, activity?: Activity | null): PullRow {
  const open = mergeLayers(pr, stack).filter((layer) => layer.state === "OPEN");
  return {
    ...mergeControl(panel, pr, stack, activity),
    map: true,
    mergeCount: open.length > 1 ? open.length : undefined,
  };
}

// The conversation targets the selected layer. Only the dedicated stack
// page targets the tip. Suggested branches have no implicit merge scope.
export function mergeBox(panel: RowActions, page: PageOf<"detail">, pr: Detail, stack?: Stack): Array<PullRow> {
  const canMerge = pr.state === "OPEN" && !pr.isDraft;
  if (!stack?.number || stack.proposed || !pr.stack) {
    return canMerge ? [mergeControl(panel, pr, stack, page.activity)] : [];
  }
  return [
    {
      id: "stack-info",
      mapHeader: stackStatus(pr, stack, page.activity),
      collapsed: !!page.hideStack,
      action: (cx) => {
        page.hideStack = !page.hideStack;
        cx.notify();
      },
    },
    ...(page.hideStack ? [] : mapLayers(panel, stack, { current: pr.number, source: "box", activity: page.activity })),
    ...(needsRebase(stack) && canMerge
      ? [
          row(
            "Rebase stack on GitHub ↗",
            (cx) => cx.open_url(urlFor(panel.session.review.repo, pr.number)),
            null,
            null,
            `rebase-stack:${pr.number}`,
          ),
        ]
      : []),
    ...(canMerge ? [stackMerge(panel, pr, stack, page.activity)] : []),
  ];
}
