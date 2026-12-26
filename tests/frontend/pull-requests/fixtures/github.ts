import { github } from "../../../../defaults/mods/prs/github/client.ts";
import { pr, repo } from "./pulls";

export const result = (value: unknown) => ({ code: 0, stdout: JSON.stringify(value), stderr: "" });

export const readPull = (args: Array<string>) => args[3] === "graphql" && args[5]?.startsWith("query=query HerdrPull(");

export const snapshotResult = (pullRequest: unknown) => result({ data: { repository: { pullRequest } } });

export function service(snapshot = pr) {
  const calls: Array<Array<string>> = [];
  const api = github(async (cmd: string, args: Array<string>) => {
    calls.push([cmd, ...args]);
    return readPull(args) ? snapshotResult(snapshot) : result(args.includes("POST") ? { id: 3 } : []);
  }, repo);
  return { api, calls };
}

export function feed(nodes: Array<unknown>, endCursor: string | null = null) {
  const pageInfo = { hasNextPage: !!endCursor, endCursor };
  return result({ data: { repository: { pullRequests: { nodes, pageInfo } } } });
}
