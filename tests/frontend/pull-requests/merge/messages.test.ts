import { viewContext } from "../../../../defaults/mods/prs/pages/navigation.ts";
import { actionPanel, queueResponse } from "../fixtures/merge";
import { currentPage, place, visiblePage } from "../fixtures/panel";
import { repo, rest } from "../fixtures/pulls";
import { middle } from "../fixtures/stacks";
import { expect, test } from "bun:test";

const preview = {
  ...middle,
  mergeTitle: "Merge pull request #11 from Owner/topic",
  mergeBody: "PR title",
  squashTitle: "PR title (#11)",
  squashBody: "First commit\n\n#12",
};

async function options(messages: object = preview, queue = false) {
  const view = actionPanel(
    (args) => (args.includes("PUT") ? { merged: true } : rest(middle)),
    undefined,
    () => queueResponse(queue),
    messages,
  );
  place(view.panel, { kind: "detail", pr: middle });
  expect(view.previewCalls).toHaveLength(0);
  view.pick("Merge pull request…");
  await view.done();
  return view;
}

test("single-PR confirmation shows GitHub's defaults for the chosen method and discards cancelled edits", async () => {
  const { panel, pick, done, calls, previewCalls, focuses, cx } = await options();
  expect(previewCalls).toHaveLength(1);
  expect(previewCalls[0][5]).toContain("viewerMergeHeadlineText(mergeType: MERGE)");
  expect(previewCalls[0][5]).toContain("viewerMergeBodyText(mergeType: SQUASH)");
  expect(previewCalls[0]).toContain("number=11");
  pick("Squash and merge…");
  expect(panel.commitTitle.value()).toBe(preview.squashTitle);
  expect(panel.commitBody.value()).toBe(preview.squashBody);
  const page = visiblePage(panel, "confirm-action");
  expect(panel.rows(page)[page.at].title).toBe("Cancel");
  pick("Commit message");
  expect(viewContext(page, panel.rows(page)).row).toBe("commit");
  panel.commitTitle.set_value("do not send");
  pick("Extended description");
  panel.navigate("type", cx);
  expect(focuses).toEqual(["title", "body", "body"]);
  panel.commitBody.set_value("do not send either");
  pick("Cancel");
  pick("Create a merge commit…");
  expect(panel.commitTitle.value()).toBe(preview.mergeTitle);
  expect(panel.commitBody.value()).toBe(preview.mergeBody);
  expect(calls).toHaveLength(0);
  pick("Confirm merge");
  await done();
  expect(calls).toHaveLength(2);
  expect(calls[1].slice(-4)).toEqual(["-f", "sha=b", "-f", "merge_method=merge"]);
  expect(calls[1].join(" ")).not.toContain("commit_");
});

test("commit fields transfer editing ownership before the native blur callback", async () => {
  const { panel, pick } = await options();
  pick("Squash and merge…");
  const transfers: Array<string> = [];
  for (const [field, editor] of [
    ["body", panel.commitBody],
    ["title", panel.commitTitle],
  ] as const) {
    Object.assign(editor, {
      focus() {
        // The blur handler checks the current editor before releasing TYPE.
        if (panel.editor() === editor) {
          transfers.push(field);
        }
      },
    });
    panel.focusCommit(field);
  }
  expect(transfers).toEqual(["body", "title"]);
});

test("only explicit confirmation freezes raw edits, even if an input changes during the revision check", async () => {
  const { panel, pick, done, calls, focuses, cx } = await options();
  pick("Squash and merge…");
  panel.commitTitle.set_value("  ");
  pick("Confirm squash and merge");
  const page = visiblePage(panel, "confirm-action");
  expect(page.note).toContain("commit message");
  expect(page.posting).toBeFalsy();
  expect(focuses).toEqual(["title"]);
  expect(calls).toEqual([]);
  const title = "@file #11";
  const body = "@note\n\n# Testing\n--method DELETE";
  panel.commitTitle.set_value(title);
  panel.commitBody.set_value(body);
  pick("Confirm squash and merge");
  panel.commitTitle.set_value("another PR");
  panel.commitBody.set_value("");
  panel.publish(page, cx);
  await done();
  const writes = calls.filter((args) => args.includes("PUT"));
  expect(writes).toHaveLength(1);
  expect(writes[0][3]).toBe(`repos/${repo}/pulls/11/merge`);
  expect(writes[0].slice(-8)).toEqual([
    "-f",
    "sha=b",
    "-f",
    "merge_method=squash",
    "-f",
    `commit_title=${title}`,
    "-f",
    `commit_message=${body}`,
  ]);
});

test("edits never follow a session switch, rebase or queue action", async () => {
  const { panel, pick, done, calls, switchSession, cx } = await options();
  pick("Rebase and merge…");
  expect(panel.rows(currentPage(panel)).some((row) => row.commitField)).toBeFalse();
  pick("Cancel");
  pick("Create a merge commit…");
  const page = visiblePage(panel, "confirm-action");
  panel.commitTitle.set_value("local edit");
  switchSession();
  panel.publish(page, cx);
  await done();
  expect(calls).toEqual([]);
  const queued = await options(preview, true);
  queued.pick("Add to merge queue…");
  expect(queued.panel.rows(currentPage(queued.panel)).some((row) => row.commitField)).toBeFalse();
  expect(queued.calls).toEqual([]);
});

test("missing, malformed and stale message previews never supply editable commit content", async () => {
  for (const change of [
    { squashTitle: " \n" },
    { squashTitle: "ok\nuntrusted" },
    { squashBody: null },
    { squashBody: "before\0after" },
    { headRefOid: "moved" },
    { baseRefOid: "moved" },
    { url: "https://github.com/Someone/Else/pull/11" },
  ]) {
    const { panel, pick, calls } = await options({ ...preview, ...change });
    pick("Squash and merge…");
    const rows = panel.rows(currentPage(panel));
    expect(rows.some((row) => row.commitField)).toBeFalse();
    expect(rows.some((row) => row.title === "Commit options on GitHub ↗")).toBeTrue();
    expect(calls).toHaveLength(0);
  }
});

test("list confirmation keeps the suggested message collapsed until edited", async () => {
  const { panel, pick, done, calls, cx } = actionPanel(
    (args) => (args.includes("PUT") ? { merged: true } : rest(middle)),
    undefined,
    undefined,
    preview,
  );
  panel.session.pulls = [middle];
  const list = visiblePage(panel, "list");
  const rows = panel.rows(list);
  list.at = list.selection.reconcile(
    rows,
    rows.findIndex((row) => row.pr?.number === middle.number),
  );
  panel.navigate("merge-options", cx);
  await done();
  pick("Squash and merge…");
  const page = visiblePage(panel, "confirm-action");
  expect(panel.rows(page).map((row) => row.title)).toEqual(["Edit commit message…", "Squash and merge"]);
  expect(page.at).toBe(1);
  expect(page.control).toBeUndefined();
  panel.navigate("up", cx);
  panel.navigate("pick", cx);
  expect(panel.rows(page).map((row) => row.commitField)).toEqual(["title", "body", undefined]);
  expect(panel.commitTitle.value()).toBe(preview.squashTitle);
  panel.commitTitle.set_value("Updated title");
  pick("Squash and merge");
  await done();
  expect(calls.at(-1)).toContain("commit_title=Updated title");
});
