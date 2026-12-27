import type { PullRow } from "../../../../types/pulls.js";
import { mergeMethods } from "../../github/mutations.js";
import type { RowActions } from "../controls.js";
import { row } from "../controls.js";
import type { PageOf } from "../navigation.js";
import { prose } from "../text.js";

export function confirmationRows(panel: RowActions, page: PageOf<"confirm-action">): Array<PullRow> {
  const { operation } = page;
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
  const active = operation.layers.filter((pr) => pr.state === "OPEN");
  const create = operation.kind === "create";
  const destination = target.stack?.base.ref ?? target.baseRefName;
  const verb = !create && operation.method === "queue" ? "Queue" : "Merge";
  const title = create
    ? "Create stack on GitHub"
    : active.length > 1
      ? `${verb} ${active.length} PRs`
      : `${verb} #${target.number}`;
  return [
    row("Cancel", (cx) => panel.back(cx)),
    prose(
      create
        ? "Group these PRs on GitHub from bottom to top. Branches and commits stay unchanged."
        : `${verb} into ${destination} on GitHub.${active.length > 1 ? " This includes every open lower layer." : ""}`,
    ),
    ...active.map((pr) => prose(`#${pr.number}  ${pr.headRefName} (${pr.headRefOid.slice(0, 7)}) → ${pr.baseRefName}`)),
    ...(!create && operation.method === "squash" && active.length > 1
      ? [prose(`GitHub creates ${active.length} commits, one per pull request.`)]
      : []),
    { ...row(title, (cx) => panel.publish(page, cx), create ? null : mergeMethods[operation.method]), primary: true },
  ];
}
