import type { Context } from "gpui-kit";
import type { github } from "../../github/client.js";
import type { ReadScope } from "../../github/responses.js";
import type { Activity, Detail, PullRow, Stack } from "../../../../types/pulls.js";
import { behind, rebaseAllowed } from "../../github/rebase.js";
import { mergeStatus } from "../../github/client.js";
import {
  checkPull,
  mergeLayers,
  mergeMethods,
  mergeOptions,
  methodsFor,
  previewStatus,
  selectionStatus,
} from "../../github/mutations.js";
import { inStackOrder, resolveScope } from "../../github/scope.js";
import type { MergeSource } from "../../github/scope.js";
import type { RowActions } from "../controls.js";
import { row } from "../controls.js";
import type { PageOf } from "../navigation.js";
import { prose } from "../text.js";
import { mergePreview } from "./preview.js";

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
          requiredLinks: linkGuard(panel, "card")(layers),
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

// Snapshot links when the user chooses the target, before starting reads.
// A repository heading is explicitly independent of session membership.
function linkGuard(panel: RowActions, source: MergeSource) {
  const linked = new Set(panel.session.review.rows(panel.session.pulls).map((row) => row.number));
  return (layers: Array<Detail>) =>
    layers.flatMap((pr) =>
      source === "session" || (source !== "repository" && linked.has(pr.number)) ? [pr.number] : [],
    );
}

// Only the preview may reuse review reads. Keep responses in stack
// order, including when unrelated selections reply out of order.
async function previewLayers(
  api: ReturnType<typeof github>,
  layers: Array<Detail>,
  scope?: ReadScope,
  panel?: RowActions,
) {
  const page = panel?.page;
  const cache = panel?.session.cache;
  const active = () =>
    !panel || (panel.page === page && panel.session.cache === cache && panel.session.scope === scope);
  const client = scope && cache ? cache.forPage(api, active) : api;
  const open = layers.filter((layer) => layer.state === "OPEN");
  const checked = [];
  if (scope && open.length >= 4 && open.every((pr) => !!pr.stack)) {
    try {
      for (let i = 0; i < open.length; i += 25) {
        if (!active()) {
          throw new Error("Preview cancelled.");
        }
        const group = open.slice(i, i + 25);
        const records = cache ? await cache.preview(api, group, scope, active) : await api.stackPreview(group, scope);
        for (const [j, { live, activity }] of records.entries()) {
          checkPull(group[j], live);
          checked.push(previewStatus(live, activity));
        }
      }
      return checked;
    } catch (error) {
      // Older schemas and tokens without check permissions still have
      // the detail path. Never retry a stale, incomplete or timed-out read.
      if (
        checked.length ||
        !/Field 'stackEntry' doesn't exist on type 'PullRequest'|Resource not accessible by integration/i.test(
          String(error),
        )
      ) {
        throw error;
      }
    }
  }
  for (let i = 0; i < open.length; i += 4) {
    if (!active()) {
      throw new Error("Preview cancelled.");
    }
    checked.push(...(await Promise.all(open.slice(i, i + 4).map((layer) => selectionStatus(client, layer)))));
  }
  return checked;
}

export async function reviewMerge(
  api: ReturnType<typeof github>,
  selected: Array<Detail>,
  available: Array<Detail>,
  source: MergeSource,
  scope?: ReadScope,
  panel?: RowActions,
) {
  const layers = await resolveScope(api, selected, available, source);
  const target = layers.at(-1);
  if (!target || target.state !== "OPEN") {
    throw new Error("Choose an open pull request.");
  }
  const blocked = layers.find((pr) => pr.state !== "MERGED" && (pr.state !== "OPEN" || pr.isDraft));
  if (blocked) {
    throw new Error(`#${blocked.number} · ${blocked.isDraft ? "Draft" : "Closed"}`);
  }
  const checked = await previewLayers(api, layers, scope, panel);
  const live = new Map(checked.map(({ pr }) => [pr.number, pr]));
  const queue = checked.some(({ status }) => status.methods === "queue");
  const warnings = checked.flatMap(({ pr, status }) =>
    status.color === "ansi2" ? [] : [layers.length === 1 ? status.label : `#${pr.number} · ${status.label}`],
  );
  return { layers: layers.map((pr) => live.get(pr.number) ?? pr), queue, warnings };
}

export function listMerge(
  panel: RowActions,
  parent: PageOf<"list">,
  selected: Array<Detail>,
  cx: Context,
  source: MergeSource,
) {
  const heading = source === "session" || source === "repository" ? source : undefined;
  const ordered = [...selected].sort(inStackOrder);
  const target = ordered.at(-1);
  if (!target) {
    return;
  }
  const required = linkGuard(panel, source);
  const available = panel.session.pulls;
  panel.load(
    {
      kind: "merge",
      parent,
      stackHeading: heading,
      title:
        heading && target.stack
          ? `Stack actions · #${target.stack.number}`
          : selected.length === 1
            ? `Merge #${target.number}`
            : `Merge ${selected.length} PRs`,
      layers: ordered,
    },
    cx,
    async (api) => {
      const { layers, queue, warnings } = await reviewMerge(
        api,
        ordered,
        available,
        source,
        panel.session.scope,
        panel,
      );
      const options = await loadOptions(panel, api, layers, queue, warnings.join("\n"), parent, heading);
      return { ...options, requiredLinks: required(layers) };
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
  const { scope } = panel.session;
  const { page } = panel;
  const [options, messages] = await Promise.all([
    mergeOptions(api, pr),
    layers.filter((layer) => layer.state === "OPEN").length === 1 && !queueOnly
      ? api.mergeMessages(pr).catch(() => undefined)
      : undefined,
  ]);
  if (scope && (scope.viewer !== options.viewer || scope.repository !== options.repository)) {
    if (panel.page === page && panel.session.scope === scope) {
      panel.session.invalidateReads();
    }
    throw new Error(
      options.viewer
        ? "GitHub account or repository changed. Refresh the list."
        : "Cannot verify merge rules. Refresh to try again.",
    );
  }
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
  const { scope, open, destination, effect } = mergePreview(page.layers);
  const popup = page.parent?.kind === "list";
  const notice = policy.archived
    ? "Archived repositories are read-only."
    : policy.permissions?.push !== true
      ? "You need write access to merge in this repository."
      : queue === null
        ? "Cannot verify merge rules. Refresh to try again."
        : !methods.length && !(page.reason && page.queueOnly)
          ? "No merge method available."
          : queue && !popup
            ? "GitHub uses a merge queue for this branch."
            : null;
  return [
    ...(popup ? [] : [row("Cancel", (cx) => panel.back(cx))]),
    { id: "merge-scope", heading: `${scope} → ${destination}` },
    ...(!popup && open.length > 1 ? [prose(open.map((layer) => `#${layer.number}`).join(" → "))] : []),
    ...(page.reason ? [prose(page.reason)] : []),
    ...(notice ? [prose(notice)] : []),
    ...methods.map((method) =>
      methodRow(
        method,
        method === preferred,
        (cx) => panel.confirmAction({ kind: "merge", layers: page.layers, method, options }, cx),
        effect[method],
      ),
    ),
  ];
}
