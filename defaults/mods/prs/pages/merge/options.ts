import type { Activity, Detail, PullRow, Stack } from "../../../../types/pulls.js";
import { mergeStatus } from "../../github/client.js";
import { mergeLayers, mergeMethods, mergeOptions, methodsFor } from "../../github/mutations.js";
import type { RowActions } from "../controls.js";
import { row } from "../controls.js";
import type { PageOf } from "../navigation.js";
import { prose } from "../text.js";

export function mergeControl(panel: RowActions, pr: Detail, stack?: Stack, activity?: Activity | null) {
  const layers = mergeLayers(pr, stack);
  if (!layers.length) {
    return prose("Link this PR and each lower stack layer to this session to merge.");
  }
  if (layers.some((layer) => layer.state !== "MERGED" && (layer.state !== "OPEN" || layer.isDraft))) {
    return prose("Lower stack layers must be open and ready for review or merged.");
  }
  const statuses = layers
    .filter((layer) => layer.state === "OPEN")
    .map((layer) => ({
      number: layer.number,
      ...mergeStatus(layer, layer.number === pr.number ? activity : null),
    }));
  const unavailable = statuses.find((s) => s.methods === "none");
  if (unavailable) {
    const current = unavailable.number === pr.number;
    return row(
      current ? "Refresh merge status" : `Review #${unavailable.number}`,
      (cx) => panel.open(unavailable.number, cx, true),
      unavailable.reason,
    );
  }
  const queue = statuses.find((s) => s.methods === "queue");
  const warning = queue ?? statuses.find((s) => s.color !== "ansi2");
  const reason = warning && `#${warning.number} · ${warning.reason}`;
  const whole = panel.page?.kind === "stack" && stack;
  return row(
    whole ? "Merge entire stack…" : "Merge pull request…",
    (cx) =>
      panel.load(
        {
          kind: "merge",
          title: whole ? `Merge stack #${whole.number}` : `Merge #${pr.number}`,
          parent: panel.page,
          layers,
          queueOnly: !!queue,
          reason,
        },
        cx,
        async (api) => {
          const [options, messages] = await Promise.all([
            mergeOptions(api, pr),
            statuses.length === 1 && !queue ? api.mergeMessages(pr).catch(() => undefined) : undefined,
          ]);
          options.messages = messages;
          const choices = mergeRows(panel, { layers, queueOnly: !!queue, reason, options });
          // Enter on a method only opens confirmation. Keep Cancel
          // focused on the following page, before any write is possible.
          const at = choices.findIndex((choice) => choice.preferred);
          return { options, at: Math.max(0, at) };
        },
      ),
    reason ?? `Choose a method · ${pr.stack?.base.ref ?? pr.baseRefName}`,
    queue ? "Queue only" : null,
    "merge-options",
  );
}

export function mergeRows(
  panel: RowActions,
  page: Pick<PageOf<"merge">, "layers" | "options" | "queueOnly" | "reason">,
): Array<PullRow> {
  const { options } = page;
  const target = page.layers.at(-1);
  if (!options || !target) {
    return [];
  }
  const { policy, queue } = options;
  const methods = methodsFor(options, page.queueOnly);

  const preferred = options.preferred
    ? methods.includes(options.preferred)
      ? options.preferred
      : methods[0]
    : undefined;
  const base = target.stack?.base.ref ?? target.baseRefName;
  const open = page.layers.filter((layer) => layer.state === "OPEN");
  const multiple = open.length > 1;
  const descriptions = {
    merge: multiple ? "Keep all commits and create a merge commit per PR." : "Keep all commits and add a merge commit.",
    squash: multiple ? `One commit per PR · ${open.length} commits in total.` : "Combine all commits into one commit.",
    rebase: "Replay individual commits without a merge commit.",
    queue: "Let GitHub merge after the required checks pass.",
  };
  const notice = policy.archived
    ? "Archived repositories are read-only."
    : policy.permissions?.push === false
      ? "You need write access to merge in this repository."
      : queue === null
        ? "Merge queue status unavailable. Showing repository methods only."
        : !methods.length
          ? "No merge method is available. Review the branch rules on GitHub."
          : queue
            ? "GitHub uses a merge queue for this branch."
            : null;
  return [
    row("Cancel", (cx) => panel.back(cx)),
    { heading: `Into ${base}`, tag: multiple ? `${open.length} PRs` : `#${target.number}` },
    ...(multiple ? [prose(open.map((layer) => `#${layer.number}`).join(" → "))] : []),
    ...(page.reason ? [prose(page.reason)] : []),
    ...(notice ? [prose(notice)] : []),
    ...methods.map((method) => ({
      preferred: method === preferred,
      ...row(
        `${mergeMethods[method]}…`,
        (cx) => panel.confirmAction({ kind: "merge", layers: page.layers, method, options }, cx),
        descriptions[method],
        null,
        `method:${method}`,
      ),
    })),
  ];
}
