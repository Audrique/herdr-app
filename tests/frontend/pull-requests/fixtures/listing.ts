import { result } from "./github";
import { currentPage, tasks, view } from "./panel";
import type { pull } from "./pulls";
import { fork, pr, rest, store } from "./pulls";

export function listing(overrides: object = {}) {
  const calls: Array<string> = [];
  const host = {
    origin: "git@github.com:Owner/Repo.git",
    branch: "unrelated",
    labels: {},
    active: true,
    status: "idle",
    open: Array.of<ReturnType<typeof pull> & { stackEntry?: unknown }>(
      { ...pr, state: "OPEN" },
      { ...fork, state: "OPEN", isDraft: true },
    ),
    details: new Map<number, object>([[11, rest(pr)]]),
    offline: false,
    viewer: "user-1",
    repository: "repo-1",
    offlineIdentity: false,
  };
  const { panel } = view({
    spaces: () => [{ active: true, id: "s", tabs: [{ id: "tab" }], status: host.status }],
    window: () => ({ visible: host.active }),
    terminals: () => [{ address: "t", labels: host.labels }],
    localStorage: store(),
    exec: async (cmd: string, args: Array<string>) => {
      if (cmd === "git") {
        return { code: 0, stderr: "", stdout: args[0] === "branch" ? host.branch : host.origin };
      }
      const identity = args[3] === "graphql" && args[5]?.includes("HerdrReadScope");
      calls.push(identity ? "identity" : args[3]);
      if (args[3] === "graphql") {
        if (identity ? host.offlineIdentity : host.offline) {
          return { code: 1, stdout: "", stderr: "offline" };
        }
        const page = identity ? undefined : { nodes: host.open, pageInfo: { hasNextPage: false, endCursor: null } };
        return result({
          data: {
            viewer: { id: host.viewer },
            repository: { id: host.repository, nameWithOwner: "Owner/Repo", pullRequests: page },
          },
        });
      }
      return result(host.details.get(Number(args[3].split("/").at(-1))));
    },
    ...overrides,
  });
  const { cx, done } = tasks();
  const tick = async () => {
    panel.tick(cx);
    await done();
  };
  const rows = () => panel.rows(currentPage(panel));
  const ids = () => rows().map((r) => r.id);
  return { panel, host, calls, tick, rows, ids, cx };
}
