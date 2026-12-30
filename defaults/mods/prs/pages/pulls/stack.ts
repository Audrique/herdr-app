import type { Activity, Detail, MergePolicy, PullRow, Stack } from "../../../../types/pulls.js";
import { mergeStatus } from "../../github/client.js";
import { behind, rebaseAllowed } from "../../github/rebase.js";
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

// The badge is a read-only map, independent of which section owns each
// card. Keep suggestions and the session's action scope out of the map.
export function stackMap(pr: Detail, session: PullSession) {
  const number = pr.stack?.number;
  if (!number) {
    return;
  }
  const others = session.pulls.filter((layer) => layer.stack?.number === number && layer.number !== pr.number);
  return sessionStacks([pr, ...others], session.review.repo).get(pr.number);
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

export function stackEdit(stack: Stack): Extract<PullAction, { kind: "create" | "append" }> | undefined {
  if (!stack.number) {
    return { kind: "create", layers: stack.layers.map(({ pr }) => pr).reverse() };
  }
  if (stack.proposed) {
    return {
      kind: "append",
      stack: stack.number,
      layers: stack.layers
        .slice(0, stack.proposed + 1)
        .map(({ pr }) => pr)
        .reverse(),
    };
  }
}

export function stackRows(panel: RowActions, page: PageOf<"stack">): Array<PullRow> {
  // Re-check membership on activation too. A refresh or unlink can remove
  // a layer while its preview is in the history.
  const linked = panel.session.review.rows(panel.session.pulls).flatMap(({ pr }) => (pr ? [pr] : []));
  const repo = panel.session.review.repo;
  const member = panel.session.pulls.find((pr) => pr.number === page.member) ?? page.parent?.pr;
  const stack = page.navigator
    ? member && stackMap(member, panel.session)
    : sessionStacks(linked, repo).get(page.member);
  if (!stack || stack.key !== page.key) {
    return [
      prose("This stack changed. Return to the session list to review it again."),
      row("Go back", (cx) => panel.back(cx)),
    ];
  }
  const operation = stackEdit(stack);
  if (page.navigator || !operation) {
    return mapLayers(panel, stack, { current: page.current, source: "navigator" });
  }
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
        (cx) => {
          if (current !== pr.number || (panel.page?.parent?.kind === "list" && source === "navigator")) {
            return panel.open(pr.number, cx);
          }
          if (panel.page?.kind === "stack") {
            panel.back(cx);
          }
        },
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

export function githubLink(panel: RowActions, pr: Detail) {
  return row(
    pr.stack ? "Open stack on GitHub ↗" : "Open on GitHub ↗",
    (cx) => cx.open_url(urlFor(panel.session.review.repo, pr.number)),
    null,
    null,
    `open-github:${pr.number}`,
  );
}

function rebaseButton(panel: RowActions, layers: Array<Detail>, policy?: MergePolicy) {
  return row(
    "Rebase stack",
    (cx) => panel.confirmAction({ kind: "restack", layers, policy }, cx),
    null,
    null,
    `rebase-stack:${layers[0].stack?.number}`,
  );
}

export function stackRebaseRows(panel: RowActions, page: PageOf<"merge">) {
  const target = page.layers.at(-1);
  if (!page.stackHeading || !target?.stack || target.state !== "OPEN") {
    return [];
  }
  const policy = page.options?.policy;
  if (policy && !page.error && page.layers.some(behind) && rebaseAllowed(page.layers, policy)) {
    return [rebaseButton(panel, page.layers, policy)];
  }
  return [githubLink(panel, target)];
}

function needsRebase(stack: Stack) {
  return stack.layers.some(({ pr }) => behind(pr));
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
    ...(needsRebase(stack) && canMerge
      ? [
          stack.layers.length === stack.size && stack.layers.every(({ pr }) => pr.state === "OPEN")
            ? rebaseButton(
                panel,
                stack.layers.map(({ pr }) => pr).sort((a, b) => (a.stack?.position ?? 0) - (b.stack?.position ?? 0)),
              )
            : githubLink(panel, pr),
        ]
      : []),
    ...(canMerge ? [stackMerge(panel, pr, stack, page.activity)] : []),
  ];
}
