import type { ExecResult } from "herdr";
import type { Detail } from "../../../types/pulls.js";
import type { Json, JsonObject } from "../shared/json.js";
import { isObject, parseJson } from "../shared/json.js";
import { mergeReport, repository } from "./responses.js";

// The reconciliation path has no write-capable interface.
export interface Observer {
  getReceipt(number: number, uuid: string): Promise<JsonObject>;
  outcomes(pulls: ReadonlyArray<Detail>, viewer: string): Promise<ReadonlyMap<number, PullOutcome>>;
}
type Receipt = ReturnType<typeof mergeReport>;
type PullOutcome = "Merged" | "Queued" | "Open" | "Closed" | "Changed";

// Only an explicit GitHub rejection is a failed dispatch. Transport
// failures leave the outcome unknown until a read can establish it.
export class MergeRejected extends Error {
  readonly rejected = true;
}

export function rejected(error: unknown): error is MergeRejected {
  return error instanceof Error && "rejected" in error && error.rejected === true;
}

export interface MergeResult {
  changed?: Array<number>;
  status: "merged" | "enqueued" | "pending" | "rebased";
  note: string;
  outcomes?: ReadonlyMap<number, PullOutcome>;
  uuid?: string;
}

export function validReceipt(id?: string): id is string {
  return !!id && /^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/i.test(id);
}

// GitHub can omit fields on a final response. A contradictory receipt
// cannot establish the outcome, even if its status says "merged".
export function matchesReceipt(report: Receipt, pr: Detail, method: string, uuid?: string) {
  return (
    !report.invalid &&
    (!report.uuid || (validReceipt(report.uuid) && (!uuid || uuid === report.uuid))) &&
    (!report.head || report.head === pr.headRefOid) &&
    (!report.action || report.action === (method === "queue" ? "merge_queue" : "direct_merge")) &&
    (method === "queue" || !report.method || report.method === method)
  );
}

// gh exits nonzero on HTTP errors. In particular a 409 can carry the
// receipt for a request already running. A lost response or a proxy error
// cannot establish rejection. Never infer acceptance from stderr.
export function mergeResponse(result: ExecResult): JsonObject {
  const match = /^HTTP\/\S+ (\d{3})[^\n]*\n(?:[^\n]+\n)*?\r?\n/.exec(result.stdout);
  const code = match ? Number(match[1]) : undefined;
  let body: Json = null;
  try {
    body = parseJson(result.stdout.slice(match?.[0].length ?? 0));
  } catch {
    // A disconnected client can leave a partial response.
  }
  if (code && [400, 401, 403, 404, 405, 422, 429].includes(code)) {
    const reason = isObject(body) && (mergeReport(body).message ?? body.message);
    throw new MergeRejected(
      typeof reason === "string" && reason.trim() ? reason : `GitHub rejected the merge (HTTP ${code}).`,
    );
  }
  if (code === 409 && isObject(body) && body.status === "pending") {
    // This could be an earlier merge of a different version of the PR.
    return mergeReport(body).head ? body : {};
  }
  if (code === 409 && isObject(body) && typeof body.message === "string") {
    throw new MergeRejected(body.message);
  }
  if (result.code !== 0 || (code && code !== 200 && code !== 202) || !isObject(body)) {
    return {};
  }
  return body;
}

// Reconciliation is a fresh, read-only snapshot. Base refs can move or
// disappear on merge. Report success only for the reviewed head in this PR.
export function readOutcomes(data: Json, repo: string, pulls: ReadonlyArray<Detail>, viewer: string) {
  const values = repository(data);
  const payload = isObject(data) && data.data;
  if (
    !isObject(payload) ||
    !isObject(payload.viewer) ||
    payload.viewer.id !== viewer ||
    typeof values.nameWithOwner !== "string" ||
    values.nameWithOwner.toLowerCase() !== repo.toLowerCase()
  ) {
    throw new Error("Cannot verify GitHub account or repository.");
  }
  const outcomes = new Map<number, PullOutcome>();
  for (const pr of pulls) {
    const node = values[`p${pr.number}`];
    if (!isObject(node) || node.number !== pr.number || node.url !== pr.url || !node.headRefOid) {
      continue;
    }
    if (node.headRefOid !== pr.headRefOid) {
      outcomes.set(pr.number, "Changed");
    } else if (node.state === "MERGED") {
      outcomes.set(pr.number, "Merged");
    } else if (node.state === "CLOSED") {
      outcomes.set(pr.number, "Closed");
    } else if (node.state === "OPEN" && typeof node.isInMergeQueue === "boolean") {
      outcomes.set(pr.number, node.isInMergeQueue ? "Queued" : "Open");
    }
  }
  return outcomes;
}

export async function mergeOutcome(
  client: Observer,
  layers: Array<Detail>,
  viewer: string,
  result: Partial<Pick<Receipt, "status" | "message" | "uuid">>,
): Promise<MergeResult> {
  const target = layers.at(-1);
  if (!target || result.status === "failed") {
    throw new MergeRejected(result.message || "GitHub could not merge this pull request.");
  }
  const open = layers.filter((pr) => pr.state === "OPEN");
  const merged: MergeResult = { status: "merged", note: `✓ Merged ${target.stack ? "through " : ""}#${target.number}` };
  // GitHub commits a direct stack merge atomically. An enqueue is a
  // final receipt too, but its layers can land in different groups.
  if (result.status === "merged") {
    return merged;
  }
  const outcomes = new Map<number, PullOutcome>();
  for (let i = 0; i < open.length; i += 25) {
    const observed = await client.outcomes(open.slice(i, i + 25), viewer).catch(() => undefined);
    if (observed) {
      for (const [number, status] of observed) {
        outcomes.set(number, status);
      }
    }
  }
  if (open.length && open.every((pr) => outcomes.get(pr.number) === "Merged")) {
    return { ...merged, outcomes };
  }
  if (result.status === "enqueued" || outcomes.get(target.number) === "Queued") {
    return { status: "enqueued", note: `#${target.number} entered the merge queue.`, outcomes };
  }
  return {
    status: "pending",
    uuid: result.uuid,
    note: `Merge unconfirmed · #${target.number}`,
    outcomes,
  };
}

// A manual refresh can only GET an existing receipt and read the affected
// PRs. In particular, never reconstruct a merge from a pending result.
export async function refreshOutcome(
  client: Observer,
  layers: Array<Detail>,
  viewer: string,
  previous: MergeResult,
  method: string,
) {
  const { uuid } = previous;
  const target = layers.at(-1);
  if (target && validReceipt(uuid)) {
    const raw = await client.getReceipt(target.number, uuid).catch(() => undefined);
    if (raw) {
      const report = mergeReport(raw);
      if (
        matchesReceipt(report, target, method, uuid) &&
        (report.status === "merged" || report.status === "failed" || report.status === "enqueued")
      ) {
        return mergeOutcome(client, layers, viewer, report);
      }
    }
  }
  const current = await mergeOutcome(client, layers, viewer, { status: "pending", uuid });
  return current.outcomes?.size ? current : previous;
}
