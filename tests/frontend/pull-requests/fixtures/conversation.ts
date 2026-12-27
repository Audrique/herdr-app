import { Review } from "../../../../defaults/mods/prs/review/drafts.ts";
import { readPull, result, snapshotResult } from "./github";
import { place, tasks, view, visiblePage } from "./panel";
import { anchor, draft, file, parent, pr, repo, rest, store } from "./pulls";
import { readFileSync } from "node:fs";
import { expect } from "bun:test";

export const description = readFileSync(new URL("./description.md", import.meta.url), "utf8");
const time = (minute: number) => `2026-03-10T12:0${minute}:00Z`;
const first = {
  __typename: "IssueComment",
  id: "c1",
  author: { login: "maya" },
  createdAt: time(1),
  body: "How is `#input` handled?",
};
const review = {
  __typename: "PullRequestReview",
  id: "review",
  state: "APPROVED",
  author: { login: "alex" },
  createdAt: time(0),
  submittedAt: time(2),
  body: "**Looks good.**",
};
const second = {
  ...first,
  id: "c2",
  author: { login: "sam" },
  createdAt: time(3),
  body: "See #42.\n\n```js\n// # test\n```",
};
export const entries = [first, review, second] as const;
export const timeline = (nodes: ReadonlyArray<unknown>, cursor?: string) => ({
  ...pr,
  timelineItems: { nodes, pageInfo: { hasPreviousPage: !!cursor, startCursor: cursor ?? null } },
});
const root = {
  id: 21,
  user: { login: "alex" },
  created_at: time(4),
  body: "Use `trim()` here.",
  path: anchor.path,
  line: anchor.line,
  side: anchor.side,
  commit_id: anchor.head,
};
export const inline = [{ ...root, id: 22, created_at: time(5), body: "> Agreed", in_reply_to_id: root.id }, root];

export async function reader(options: { body?: string | null; older?: string; unavailable?: string } = {}) {
  const calls: Array<Array<string>> = [];
  const { panel, switchSession } = view({
    exec: async (cmd: string, args: Array<string>) => {
      expect(cmd).toBe("gh");
      calls.push(args);
      if (readPull(args)) {
        if (args[5].includes("timelineItems(")) {
          if (options.unavailable === "timeline") {
            throw Error("No comments");
          }
          if (args.includes("before=cursor")) {
            return snapshotResult(
              timeline(
                [{ ...first, id: "prior", createdAt: time(0) }, { ...first, id: "c0", createdAt: time(0) }, first],
                options.older,
              ),
            );
          }
          return snapshotResult(timeline(entries, "cursor"));
        }
        if (args[5].includes("statusCheckRollup") && options.unavailable === "checks") {
          throw Error("No checks");
        }
        return snapshotResult({ ...pr, reviewDecision: "APPROVED" });
      }
      if (args[3].includes("/comments?")) {
        if (options.unavailable === "inline") {
          throw Error("No inline comments");
        }
        return result(inline);
      }
      if (args[3].includes("/files?")) {
        return result([file, { ...file, filename: "docs/guide.md" }]);
      }
      expect(args[3]).toBe(`repos/${repo}/pulls/${pr.number}`);
      return result({
        ...rest(pr),
        comments: 2,
        review_comments: 2,
        user: { login: "riley" },
        created_at: time(0),
        changed_files: 2,
        body: options.body === undefined ? description : options.body,
      });
    },
  });
  const { cx, done, dispatch } = tasks();
  panel.session.checkout = new Review(store(), "s", repo);
  panel.session.pulls = [pr, parent];
  panel.session.review.save(pr.number, draft);
  const list = place(panel, { kind: "list" });
  const scroll = {
    position: { index: 0, offset: 45, height: 980 },
    list_position(index?: number) {
      return index === undefined || index === this.position.index ? this.position : null;
    },
    viewport_size: () => ({ height: 360, width: 290 }),
    scroll_to_item(index: number, offset: number) {
      this.position = { ...this.position, index, offset };
    },
  };
  Object.assign(panel, { scroll });
  dispatch((event) => panel.open(pr.number, event));
  await done();
  const page = visiblePage(panel, "detail");
  page.measuredFrom = 2;
  const rows = panel.rows(page);
  page.at = page.selection.reconcile(rows, page.at);
  return { panel, list, page, scroll, rows, calls, cx, done, dispatch, switchSession };
}
