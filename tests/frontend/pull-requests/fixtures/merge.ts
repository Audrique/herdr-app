import { Review } from "../../../../defaults/mods/prs/review/drafts.ts";
import { result, snapshotResult } from "./github";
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

export function queueResponse(enabled: boolean, viewer = "user-1") {
  return {
    data: {
      viewer: { id: viewer },
      repository: {
        id: "repo-1",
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
  messages?: object,
) {
  const calls: Array<Array<string>> = [];
  const policyCalls: Array<Array<string>> = [];
  const queueCalls: Array<Array<string>> = [];
  const previewCalls: Array<Array<string>> = [];
  const desktop = { visible: true, active: true, origin: "git@github.com:" + repo + ".git" };
  const { panel, switchSession } = view({
    window: () => desktop,
    exec: async (cmd: string, args: Array<string>) => {
      if (cmd === "git") {
        return { code: 0, stdout: args[0] === "branch" ? "topic" : desktop.origin, stderr: "" };
      }
      expect(cmd).toBe("gh");
      expect(args.slice(0, 3)).toEqual(["api", "--hostname", "github.com"]);
      if (args[3] === `repos/${repo}`) {
        policyCalls.push(args);
        return result(settings(args));
      }
      if (args[3] === "graphql") {
        if (args[5].includes("viewerMergeHeadlineText")) {
          previewCalls.push(args);
          return snapshotResult(messages ?? null);
        }
        queueCalls.push(args);
        return result(queue(args));
      }
      calls.push(args);
      return result(response(args));
    },
  });
  const focuses: Array<string> = [];
  function editor(name: string) {
    let value = "";
    return {
      set_value: (text: string) => {
        value = text;
      },
      value: () => value,
      focus: () => {
        focuses.push(name);
      },
    };
  }
  Object.assign(panel, { commitTitle: editor("title"), commitBody: editor("body") });
  const { cx, done } = tasks();
  let refreshed: string | undefined;
  panel.refresh = (_cx, _automatic, note) => {
    refreshed = note;
  };

  panel.session.checkout = new Review(store(), "s", repo);
  panel.session.scope = { viewer: "user-1", repository: "repo-1" };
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
    // Keyboard movement applies to the controls painted on the new page.
    const next = currentPage(panel);
    if (next !== page && !next.loading) {
      next.at = next.selection.reconcile(panel.rows(next), next.at);
    }
  }
  return {
    calls,
    desktop,
    policyCalls,
    queueCalls,
    previewCalls,
    focuses,
    panel,
    switchSession,
    cx,
    done,
    pick,
    refreshed: () => refreshed,
  };
}
