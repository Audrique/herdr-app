import type {
  ArchivePage,
  Brief,
  BriefSummary,
  Evidence,
  Launch,
  Plan,
  Request,
  RunInfo,
} from "../../types/artifacts.js";
import type { ArchiveHost, Rule, Run } from "../../types/automations.js";
import { isObject, isArray, parseJson } from "../json.js";

const script = (host: ArchiveHost) => host.appHome() + "/mods/automation-runner/artifacts.mjs";

async function query(host: ArchiveHost, request: Request) {
  const args = [script(host), "query", JSON.stringify(request)];
  for (const runtime of ["node", "bun"]) {
    const result = await host.exec(runtime, args).catch(() => null);
    if (!result) {
      continue;
    }
    if (result.code !== 0) {
      throw Error(result.stderr.trim().slice(0, 400) || "Could not read the artifact checkout.");
    }
    return parseJson(result.stdout);
  }
  throw Error("Scheduled Briefs require Node.js or Bun on PATH.");
}

function summary(value: unknown): value is BriefSummary {
  return (
    isObject(value) &&
    typeof value.path === "string" &&
    typeof value.time === "number" &&
    typeof value.taskId === "string" &&
    typeof value.task === "string" &&
    typeof value.id === "string" &&
    typeof value.title === "string" &&
    typeof value.conclusion === "string"
  );
}

function archive(value: unknown): value is ArchivePage {
  return (
    isObject(value) &&
    typeof value.root === "string" &&
    value.root.length > 0 &&
    typeof value.total === "number" &&
    typeof value.offset === "number" &&
    typeof value.pageSize === "number" &&
    value.pageSize > 0 &&
    typeof value.skipped === "number" &&
    isArray(value.items) &&
    value.items.every(summary)
  );
}

function cells(value: unknown) {
  return isArray(value) && value.every((cell) => typeof cell === "string");
}

function evidence(value: unknown): value is Evidence {
  return (
    typeof value === "string" ||
    (isObject(value) && cells(value.columns) && isArray(value.rows) && value.rows.every(cells))
  );
}

function brief(value: unknown): value is Brief {
  if (!isObject(value) || !summary(value)) {
    return false;
  }
  const { metric, previous, comparison } = value;
  return (
    typeof value.context === "string" &&
    typeof value.change === "string" &&
    evidence(value.evidence) &&
    typeof value.next === "string" &&
    (previous === undefined || typeof previous === "string") &&
    (comparison === undefined || typeof comparison === "number") &&
    (metric === undefined ||
      (isObject(metric) &&
        typeof metric.label === "string" &&
        typeof metric.unit === "string" &&
        typeof metric.value === "number" &&
        (metric.target === undefined || typeof metric.target === "number")))
  );
}

export async function listBriefs(host: ArchiveHost, taskId: string | undefined, offset: number): Promise<ArchivePage> {
  const page = await query(host, { action: "list", taskId, offset });
  if (!archive(page)) {
    throw Error("Invalid Brief list.");
  }
  return page;
}

export async function readBrief(host: ArchiveHost, path: string): Promise<Brief> {
  const item = await query(host, { action: "read", path });
  if (!brief(item) || item.path !== path) {
    throw Error("Invalid Brief or changed path.");
  }
  return item;
}

// Only the runner chooses the helper, run identity and argument order.
export function launchBrief(helper: string, run: RunInfo, data: unknown): Launch {
  if (
    !isObject(data) ||
    typeof data.runtime !== "string" ||
    !data.runtime ||
    typeof data.root !== "string" ||
    !data.root ||
    typeof data.instructions !== "string" ||
    !data.instructions
  ) {
    throw Error("Invalid Brief launch.");
  }
  const plan: Plan = { root: data.root, run };
  const prior = data.previous;
  if (prior !== undefined) {
    if (!isObject(prior) || typeof prior.id !== "string" || typeof prior.path !== "string") {
      throw Error("Invalid prior Brief.");
    }
    plan.previous = { id: prior.id, path: prior.path };
  }
  return { prefix: [data.runtime, helper, "run", JSON.stringify(plan)], instructions: data.instructions };
}

export async function prepareBrief(host: ArchiveHost, rule: Rule, run: Run) {
  const info = {
    taskId: rule.id,
    task: rule.name.replaceAll(/\s+/g, " ").trim().slice(0, 160),
    id: run.id,
    started: run.started,
  };
  return launchBrief(script(host), info, await query(host, { action: "prepare", run: info }));
}
