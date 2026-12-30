import type { Activity, Detail, PullRow, Stack } from "../../../../types/pulls.js";
import { mergeStatus } from "../../github/client.js";
import { mergeLayers } from "../../github/mutations.js";
import type { PullAction } from "../../github/mutations.js";
import { sessionStacks } from "../../review/drafts.js";
import { urlFor } from "../../shared/projects/checkout.js";
import type { PullSession } from "../../session/pulls.js";
import type { RowActions } from "../controls.js";
import { row } from "../controls.js";
import { listMerge, mergeControl } from "../merge/options.js";
import type { PageOf } from "../navigation.js";
import { prose, stackCount } from "../text.js";
import type { Context } from "gpui-kit";

// Only confirmed membership can group repository cards. Branch inference
// and proposed additions stay local to the session.
export function repositoryStacks(session: PullSession) {
  return sessionStacks(
    session.pulls.filter((pr) => pr.stack && pr.state === "OPEN"),
    session.review.repo,
  );
}

export function nativeStack(pr: Detail, linked: Array<Detail>, session: PullSession) {
  if (!pr.stack) {
    return;
  }
  // Linked conversations keep their session-only preview and merge scope.
  const source = linked.some((layer) => layer.number === pr.number)
    ? linked
    : session.pulls.filter((layer) => layer.state === "OPEN");
  const members = source.filter((layer) => layer.stack?.number === pr.stack?.number && layer.number !== pr.number);
  return sessionStacks([pr, ...members], session.review.repo).get(pr.number);
}

export function stackBanner(panel: RowActions, stack: Stack, from: "session" | "repository" | number) {
  const confirmed = !!stack.number && !stack.proposed;
  if (confirmed && typeof from !== "number") {
    const action = (cx: Context) => {
      if (panel.page?.kind === "list") {
        listMerge(
          panel,
          panel.page,
          stack.layers.map(({ pr }) => pr),
          cx,
          from,
        );
      }
    };
    const id = from === "repository" ? `repository-stack:${stack.key}` : `stack:${stack.key}`;
    return { ...row("Stack actions…", action, stack.base, stackCount(stack, "PR"), id), banner: stack };
  }
  const current = typeof from === "number" ? from : undefined;
  const title = confirmed ? "View stack" : "Preview stack";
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
        navigator: confirmed,
        at: (confirmed ? 0 : 1) + Math.max(0, index),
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
      ? nativeStack(page.parent.pr, linked, panel.session)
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
  const operation: PullAction = stack.number
    ? {
        kind: "append",
        stack: stack.number,
        layers: stack.layers
          .slice(0, (stack.proposed ?? 0) + 1)
          .map(({ pr }) => pr)
          .reverse(),
      }
    : { kind: "create", layers: stack.layers.map(({ pr }) => pr).reverse() };
  return [
    {
      id: "stack-info",
      heading: stack.number ? `Add ${stack.proposed} to stack #${stack.number}` : "Suggested stack",
      tag: stackCount(stack, "pull request"),
    },
    ...mapLayers(panel, stack, { current: page.current, source: "stack" }),
    row(
      stack.number ? `Add to stack #${stack.number}…` : "Create stack on GitHub…",
      (cx) => panel.confirmAction(operation, cx),
      stack.number
        ? `Review ${stack.proposed} proposed layer${stack.proposed === 1 ? "" : "s"}`
        : "Review the order before confirming",
      null,
      stack.number ? "extend-stack" : "create-stack",
    ),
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
    ...(visible < stack.size
      ? [
          prose(
            source === "navigator"
              ? "Only loaded pull requests are shown."
              : "Only pull requests loaded in this session are shown.",
          ),
        ]
      : []),
  ];
}

// GitHub offers the cascading rebase in its merge box. Never substitute
// rebase-and-merge or rewrite branches in the session checkout.
export function githubLink(panel: RowActions, pr: Detail, rebase = false) {
  return row(
    rebase ? "Rebase stack on GitHub ↗" : pr.stack ? "Open stack on GitHub ↗" : "Open on GitHub ↗",
    (cx) => cx.open_url(urlFor(panel.session.review.repo, pr.number)),
    null,
    null,
    rebase ? `rebase-stack:${pr.number}` : `open-github:${pr.number}`,
  );
}

// Merging can be blocked precisely because the stack needs rebasing.
// Keep this link outside the list of permitted merge methods.
export function stackRebaseRows(panel: RowActions, page: PageOf<"merge">) {
  const target = page.layers.at(-1);
  if (!page.stackHeading || !target?.stack || target.state !== "OPEN") {
    return [];
  }
  const behind = page.layers.some((pr) => pr.state === "OPEN" && pr.mergeStateStatus === "BEHIND");
  return [githubLink(panel, target, behind)];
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

// Conversation targets the selected layer. Only the list heading targets the whole stack.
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
    ...(needsRebase(stack) && canMerge ? [githubLink(panel, pr, true)] : []),
    ...(canMerge ? [stackMerge(panel, pr, stack, page.activity)] : []),
  ];
}
