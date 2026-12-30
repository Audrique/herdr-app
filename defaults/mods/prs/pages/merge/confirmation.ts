import type { Detail, PullRow } from "../../../../types/pulls.js";
import type { PullAction } from "../../github/mutations.js";
import type { MergeResult } from "../../github/receipts.js";
import { mergeMethods, suggestedMessage } from "../../github/mutations.js";
import { urlFor } from "../../shared/projects/checkout.js";
import type { RowActions } from "../controls.js";
import { row } from "../controls.js";
import { mergeParent } from "../navigation.js";
import type { PageOf } from "../navigation.js";
import { prose } from "../text.js";
import { mergePreview } from "./preview.js";

function mergeScope(layers: Array<Detail>) {
  const open = layers.filter((pr) => pr.state === "OPEN");
  return open.length === 1 ? `#${open[0].number}` : `${open.length} PRs`;
}

export function mergeTitle(action: Extract<PullAction, { kind: "merge" }>) {
  const target = action.layers.at(-1);
  const stack = target?.stack;
  const verb = action.method === "queue" ? "Queue" : "Merge";
  const scope = mergeScope(action.layers);
  if (!stack) {
    return `${verb} ${scope}?`;
  }
  const label = stack.position === stack.size ? `stack #${stack.number}` : `through #${target.number}`;
  return `${verb} ${label}?`;
}

export function progressTitle(layers: Array<Detail>) {
  const { pulls, destination } = mergePreview(layers);
  const target = layers.at(-1);
  return target?.stack
    ? `Stack #${target.stack.number} · ${pulls} → ${destination}`
    : `#${target?.number} → ${destination}`;
}

export function resultTitle(layers: Array<Detail>, result: MergeResult) {
  if (result.status === "rebased") {
    return result.note;
  }
  if (result.status === "merged") {
    return `Merged ${mergeScope(layers)}`;
  }
  if (result.status === "enqueued") {
    return "Queue accepted";
  }
  return result.uuid ? "Merge pending" : "Merge unconfirmed";
}

export function confirmationRows(panel: RowActions, page: PageOf<"confirm-action">): Array<PullRow> {
  const { operation } = page;
  if (operation.kind === "restack") {
    const count = operation.layers.length;
    return [
      ...(mergeParent(page) ? [] : [row("Cancel", (cx) => panel.back(cx))]),
      prose(`Rewrites and pushes up to ${count} branch${count === 1 ? "" : "es"}.`),
      { ...row("Confirm rebase", (cx) => panel.publish(page, cx)), primary: true },
    ];
  }
  if (operation.kind === "append") {
    const [tip, ...additions] = operation.layers;
    return [
      row("Cancel", (cx) => panel.back(cx)),
      prose(
        `Add PRs above #${tip.number} (${tip.headRefName}) in GitHub stack #${operation.stack}. Existing layers and branches stay unchanged.`,
      ),
      { heading: "New layers · bottom to top" },
      ...additions.map((pr) =>
        prose(`#${pr.number}  ${pr.headRefName} (${pr.headRefOid.slice(0, 7)}) → ${pr.baseRefName}`),
      ),
      row(`Add to stack #${operation.stack}`, (cx) => panel.publish(page, cx)),
    ];
  }
  const target = operation.layers.at(-1);
  if (!target) {
    return [row("No layers to publish", (cx) => panel.back(cx))];
  }
  if (operation.kind === "merge" && mergeParent(page)) {
    const { pulls, effect } = mergePreview(operation.layers);
    const join = operation.method === "queue" || operation.method === "rebase" ? " · " : " → ";
    const description = pulls + join + effect[operation.method];
    const edit = row("Edit commit message…", (cx) => {
      page.editMessage = true;
      page.selection.resetList();
      page.at = 0;
      cx.notify();
    });
    return [
      ...(suggestedMessage(operation) ? (page.editMessage ? messageFields(panel) : [edit]) : []),
      { ...row(mergeMethods[operation.method], (cx) => panel.publish(page, cx), description), primary: true },
    ];
  }
  const active = operation.layers.filter((pr) => pr.state === "OPEN");
  const create = operation.kind === "create";
  const preview = mergePreview(operation.layers);
  const verb = !create && operation.method === "queue" ? "Queue" : "Merge";
  const title = create
    ? "Create stack on GitHub"
    : active.length > 1
      ? `${verb} ${active.length} PRs`
      : {
          merge: "Confirm merge",
          squash: "Confirm squash and merge",
          rebase: "Confirm rebase and merge",
          queue: "Add to merge queue",
        }[operation.method];
  return [
    row("Cancel", (cx) => panel.back(cx)),
    prose(
      create
        ? "Group these PRs on GitHub from bottom to top. Branches and commits stay unchanged."
        : preview.scope +
            " · " +
            preview.effect[operation.method] +
            (active.length > 1 ? " Includes every open lower layer." : ""),
    ),
    ...active.map((pr) => prose(`#${pr.number}  ${pr.headRefName} (${pr.headRefOid.slice(0, 7)}) → ${pr.baseRefName}`)),
    ...(suggestedMessage(operation)
      ? messageFields(panel)
      : !create && active.length === 1 && (operation.method === "merge" || operation.method === "squash")
        ? [
            row(
              "Commit options on GitHub ↗",
              (cx) => cx.open_url(urlFor(panel.session.review.repo, target.number)),
              "Herdr uses GitHub’s default commit message.",
              null,
              `github-options:${target.number}`,
            ),
          ]
        : []),
    {
      ...row(
        title,
        (cx) => panel.publish(page, cx),
        !create && active.length > 1 ? mergeMethods[operation.method] : null,
      ),
      primary: true,
    },
  ];
}

function messageFields(panel: RowActions) {
  return (["title", "body"] as const).map<PullRow>((field) => ({
    ...row(
      field === "title" ? "Commit message" : "Extended description",
      () => panel.focusCommit(field),
      null,
      null,
      `commit:${field}`,
    ),
    commitField: field,
  }));
}
