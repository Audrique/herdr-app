import type { Context } from "gpui-kit";
import type { github } from "../../github/client.js";
import type { Activity, Detail, PullRow, Stack } from "../../../../types/pulls.js";
import { behind, rebaseAllowed } from "../../github/rebase.js";
import { mergeStatus } from "../../github/client.js";
import {
  completePrefix,
  mergeLayers,
  mergeMethods,
  mergeOptions,
  methodsFor,
  selectionStatus,
} from "../../github/mutations.js";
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
  return row(
    "Merge pull request…",
    (cx) =>
      panel.load(
        {
          kind: "merge",
          title: `Merge #${pr.number}`,
          parent: panel.page,
          layers,
          queueOnly: !!queue,
          reason,
        },
        cx,
        (api) => loadOptions(panel, api, layers, !!queue, reason),
      ),
    reason ?? `Choose a method · ${pr.stack?.base.ref ?? pr.baseRefName}`,
    queue ? "Queue only" : null,
    "merge-options",
  );
}

// A list selection must never implicitly merge unselected lower layers.
// The same merge page handles a single PR or a complete native prefix.
export function listMerge(
  panel: RowActions,
  parent: PageOf<"list">,
  selected: Array<Detail>,
  cx: Context,
  heading?: "session" | "repository",
) {
  const layers = [...selected].sort((a, b) => (a.stack?.position ?? 0) - (b.stack?.position ?? 0));
  const target = layers.at(-1);
  if (!target) {
    return;
  }
  panel.load(
    {
      kind: "merge",
      parent,
      stackHeading: heading,
      title:
        heading && target.stack
          ? `Stack actions · #${target.stack.number}`
          : layers.length === 1
            ? `Merge #${target.number}`
            : `Merge ${layers.length} PRs`,
      layers,
    },
    cx,
    async (api) => {
      // A prefix is valid for an explicit selection, never for a stack heading.
      if (heading && (!target.stack || layers.length !== target.stack.size)) {
        throw new Error(`Incomplete stack. Only ${layers.length} of ${target.stack?.size} layers loaded.`);
      }
      if (!completePrefix(layers, target)) {
        throw new Error("Select the complete stack from its base, or review the stack in Conversation.");
      }
      if (target.state !== "OPEN") {
        throw new Error(`#${target.number} is no longer open.`);
      }
      const blocked = layers.find((pr) => pr.state !== "MERGED" && (pr.state !== "OPEN" || pr.isDraft));
      if (blocked) {
        throw new Error(`#${blocked.number} · ${blocked.isDraft ? "Draft" : "Closed"}`);
      }
      const checked = [];
      for (const pr of layers.filter((layer) => layer.state === "OPEN")) {
        checked.push(await selectionStatus(api, pr));
      }
      const live = new Map(checked.map(({ pr }) => [pr.number, pr]));
      const queue = checked.some(({ status }) => status.methods === "queue");
      const reason = checked
        .flatMap(({ pr, status }) =>
          status.color === "ansi2" ? [] : [layers.length === 1 ? status.label : `#${pr.number} · ${status.label}`],
        )
        .join("\n");
      return loadOptions(
        panel,
        api,
        layers.map((pr) => live.get(pr.number) ?? pr),
        queue,
        reason,
        parent,
        heading,
      );
    },
  );
}

async function loadOptions(
  panel: RowActions,
  api: ReturnType<typeof github>,
  layers: Array<Detail>,
  queueOnly: boolean,
  reason?: string,
  parent?: PageOf<"list">,
  stackHeading?: PageOf<"merge">["stackHeading"],
) {
  const pr = layers.at(-1);
  if (!pr) {
    throw new Error("Select a pull request to merge.");
  }
  const [options, messages] = await Promise.all([
    mergeOptions(api, pr),
    layers.filter((layer) => layer.state === "OPEN").length === 1 && !queueOnly
      ? api.mergeMessages(pr).catch(() => undefined)
      : undefined,
  ]);
  options.messages = messages;
  const menu = { layers, queueOnly, reason, options };
  const methods = mergeRows(panel, { ...menu, parent, stackHeading });
  const at =
    stackHeading && layers.some(behind) && rebaseAllowed(layers, options.policy)
      ? methods.length
      : methods.findIndex((choice) => choice.preferred);
  return { ...menu, at: Math.max(0, at) };
}

export function methodRow(
  method: keyof typeof mergeMethods,
  preferred: boolean,
  action: (cx: Context) => void,
  subtitle?: string,
) {
  return { ...row(`${mergeMethods[method]}…`, action, subtitle, null, `method:${method}`), preferred };
}

export function mergeRows(
  panel: RowActions,
  page: Pick<PageOf<"merge">, "layers" | "options" | "queueOnly" | "reason" | "parent" | "stackHeading">,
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
  const popup = page.parent?.kind === "list";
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
        : !methods.length && !(page.reason && page.queueOnly)
          ? "No merge method available."
          : queue && !popup
            ? "GitHub uses a merge queue for this branch."
            : null;
  return [
    ...(popup ? [] : [row("Cancel", (cx) => panel.back(cx))]),
    {
      heading: page.stackHeading ? `${open.length} PR${open.length === 1 ? "" : "s"} → ${base}` : `Into ${base}`,
      tag: popup ? undefined : multiple ? `${open.length} PRs` : `#${target.number}`,
    },
    ...(!popup && multiple ? [prose(open.map((layer) => `#${layer.number}`).join(" → "))] : []),
    ...(page.reason ? [prose(page.reason)] : []),
    ...(notice ? [prose(notice)] : []),
    ...methods.map((method) =>
      methodRow(
        method,
        method === preferred,
        (cx) => panel.confirmAction({ kind: "merge", layers: page.layers, method, options }, cx),
        descriptions[method],
      ),
    ),
  ];
}
