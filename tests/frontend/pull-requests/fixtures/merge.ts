import { Review } from "../../../../defaults/mods/prs/review/drafts.ts";
import { result } from "./github";
import { currentPage, place, tasks, view } from "./panel";
import { repo, store } from "./pulls";
import { stackMembers } from "./stacks";
import { expect } from "bun:test";

export const repository = {
  id: 123,
  full_name: repo,
  archived: false,
  default_branch: "master",
  permissions: { admin: false, push: true },
  allow_merge_commit: true,
  allow_squash_merge: true,
  allow_rebase_merge: true,
  delete_branch_on_merge: false,
};

export function queueResponse(enabled: boolean) {
  return {
    data: {
      repository: {
        nameWithOwner: repo,
        mergeQueue: enabled ? { id: "queue" } : null,
        ref: { refUpdateRule: null, rules: { nodes: [], pageInfo: { hasNextPage: false } } },
      },
    },
  };
}

export function actionPanel(
  response: (args: Array<string>) => object,
  settings = (_args: Array<string>): object => repository,
  queue = (_args: Array<string>): object => queueResponse(false),
) {
  const calls: Array<Array<string>> = [];
  const policyCalls: Array<Array<string>> = [];
  const queueCalls: Array<Array<string>> = [];
  const { panel, switchSession } = view({
    exec: async (cmd: string, args: Array<string>) => {
      expect(cmd).toBe("gh");
      expect(args.slice(0, 3)).toEqual(["api", "--hostname", "github.com"]);
      if (args[3] === `repos/${repo}`) {
        policyCalls.push(args);
        return result(settings(args));
      }
      if (args[3] === "graphql") {
        queueCalls.push(args);
        return result(queue(args));
      }
      calls.push(args);
      return result(response(args));
    },
  });
  const { cx, done } = tasks();
  let refreshed: string | undefined;
  panel.refresh = (_cx, _automatic, note) => {
    refreshed = note;
  };

  panel.session.checkout = new Review(store(), "s", repo);
  panel.session.review.associate([10, 11, 12]);
  panel.session.pulls = stackMembers;
  place(panel, { kind: "list" });
  function pick(title: string) {
    const page = currentPage(panel);
    const rows = panel.rows(page);
    const at = rows.findIndex((row) => row.title === title);
    expect(at).toBeGreaterThanOrEqual(0);
    page.at = page.selection.reconcile(rows, at);
    panel.navigate("pick", cx);
  }
  return { calls, policyCalls, queueCalls, panel, switchSession, cx, done, pick, refreshed: () => refreshed };
}
