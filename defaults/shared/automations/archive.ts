import type { ArchivePage, Brief, Launch, Request } from "../../types/artifacts.js";
import type { ArchiveHost, Rule, Run } from "../../types/automations.js";

async function query<T>(host: ArchiveHost, request: Request): Promise<T> {
  const args = [host.appHome() + "/mods/automation-runner/artifacts.mjs", "query", JSON.stringify(request)];
  // The Linux development shell already ships Bun. An installed Desktop can
  // also use the same Node installation as Browser. Never retry a failed run.
  for (const runtime of ["node", "bun"]) {
    const result = await host.exec(runtime, args).catch(() => null);
    if (!result) {
      continue;
    }
    if (result.code !== 0) {
      throw Error(result.stderr.trim().slice(0, 400) || "Could not read the artifact checkout.");
    }
    return JSON.parse(result.stdout);
  }
  throw Error("Scheduled Briefs require Node.js or Bun on PATH.");
}
export const listBriefs = (host: ArchiveHost, taskId: string | undefined, offset: number) =>
  query<ArchivePage>(host, { action: "list", taskId, offset });
export const readBrief = (host: ArchiveHost, path: string) => query<Brief>(host, { action: "read", path });
export function prepareBrief(host: ArchiveHost, rule: Rule, run: Run) {
  return query<Launch>(host, {
    action: "prepare",
    run: {
      taskId: rule.id,
      task: rule.name.replaceAll(/\s+/g, " ").trim().slice(0, 160),
      id: run.id,
      started: run.started,
    },
  });
}
