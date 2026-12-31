import { viewContext } from "../../../../defaults/mods/prs/pages/navigation.ts";
import { Review } from "../../../../defaults/mods/prs/review/drafts.ts";
import { actionPanel, queueResponse } from "../fixtures/merge";
import { currentPage, place, visiblePage } from "../fixtures/panel";
import { repo, rest, store } from "../fixtures/pulls";
import { baseLayer, foundation, liveTip, middle } from "../fixtures/stacks";
import { expect, test } from "bun:test";

test("a stale or hidden confirmation can't merge or create a stack under a changed session", async () => {
  for (const change of ["head", "retarget", "stack", "draft", "session", "unlink"]) {
    const { panel, calls, pick, done, switchSession, refreshed } = actionPanel(() => {
      const current = rest(foundation);
      if (change === "head") {
        current.head.sha = "new";
      }
      if (change === "retarget") {
        current.base.ref = "other";
      }
      if (change === "stack") {
        return { ...current, stack: { number: 8 } };
      }
      if (change === "draft") {
        return { ...current, draft: true };
      }
      if (change === "session") {
        switchSession();
      }
      if (change === "unlink") {
        panel.session.review.update(12, (entry) => {
          entry.reason = "Hidden";
        });
      }
      return current;
    });
    if (change === "unlink" || change === "session") {
      pick("Preview stack");
      pick("Create stack on GitHub…");
      pick("Create stack on GitHub");
    } else {
      place(panel, { kind: "detail", pr: foundation });
      pick("Merge pull request…");
      await done();
      pick("Rebase and merge…");
      pick("Confirm rebase and merge");
    }
    await done();
    expect(calls).toHaveLength(1);
    expect(refreshed()).toBeUndefined();
    if (change !== "session") {
      expect(currentPage(panel).error).toContain("changed");
    }
  }
});

test("session and repository headings open the popup and submit a single merge through the tip", async () => {
  for (const [title, method] of [
    ["Squash and merge…", "squash"],
    ["Rebase and merge…", "rebase"],
    ["Create a merge commit…", "merge"],
  ]) {
    const { panel, calls, pick, done, cx, queueCalls, previewCalls } = actionPanel((args) => {
      if (args.includes("PUT")) {
        return { status: "merged", details: {} };
      }
      const layer = args[3].endsWith("/10") ? baseLayer : liveTip;
      return { ...rest(layer), stack: layer.stack };
    });
    panel.session.pulls = [liveTip, baseLayer];
    if (method === "rebase") {
      panel.session.checkout = new Review(store(), "s", repo);
    }
    const list = visiblePage(panel, "list");
    const rows = panel.rows(list);
    list.at = list.selection.reconcile(
      rows,
      rows.findIndex((r) => !!r.banner),
    );
    expect(viewContext(list, rows).action).toBe("merge");
    panel.navigate(method === "merge" ? "merge-options" : "pick", cx);
    await done();
    const menu = visiblePage(panel, "merge");
    expect(menu.title).toBe("Stack actions · #42");
    expect(panel.rows(menu)[0].heading).toBe("Full stack · 2 PRs → master");
    expect(viewContext(menu).popup).toBeTrue();
    const methods = panel.rows(menu);
    const rules = queueCalls.find((args) => args.includes("branch=master"));
    expect(rules).toContain("ref=refs/heads/master");
    expect(methods.some((row) => row.title === "Cancel")).toBeFalse();
    expect(methods.find((row) => row.title === "Squash and merge…")?.subtitle).toBe("2 squashed commits on master");
    pick(title);
    expect(currentPage(panel).title).toBe("Merge stack #42?");
    expect(previewCalls).toHaveLength(0);
    expect(panel.rows(currentPage(panel)).some((row) => row.commitField)).toBeFalse();
    expect(viewContext(currentPage(panel)).popup).toBeTrue();
    expect(currentPage(panel).control).toBeUndefined();
    expect(panel.rows(currentPage(panel))[currentPage(panel).at].primary).toBeTrue();
    expect(calls.some((args) => args.includes("PUT"))).toBeFalse();
    panel.navigate("last", cx);
    pick(title.slice(0, -1));
    await done();
    const reads = [`repos/${repo}/pulls/10`, `repos/${repo}/pulls/11`];
    expect(calls.map((args) => args[3])).toEqual([...reads, ...reads, `repos/${repo}/pulls/11/merge-async`]);
    expect(calls.at(-1)?.slice(-6)).toEqual([
      "-f",
      "sha=b",
      "-f",
      "merge_action=direct_merge",
      "-f",
      `merge_method=${method}`,
    ]);
  }
});

test("the popup retires the merge button and distinguishes confirmed, queued, pending and refused writes", async () => {
  for (const [status, title] of [
    ["merged", "Merged 2 PRs"],
    ["enqueued", "Queue accepted"],
    ["pending", "Merge pending"],
    ["lost-poll", "Merge pending"],
    ["failed", "Merge failed"],
  ]) {
    const queue = status === "enqueued";
    const { panel, pick, done, calls, cx, refreshed } = actionPanel(
      (args) => {
        if (args[3].includes("/merge-async")) {
          if (status === "lost-poll" && !args.includes("PUT")) {
            throw new Error("Network timeout");
          }
          return {
            status: status === "lost-poll" ? "pending" : status,
            details: { uuid: "630b9d5e-3f2a-4f7e-8b0c-2d5f9a8c1e42", message: "Approval required" },
          };
        }
        const pr = args[3].endsWith("/10") ? baseLayer : liveTip;
        return { ...rest(pr), stack: pr.stack };
      },
      undefined,
      () => queueResponse(queue),
    );
    panel.session.pulls = [baseLayer, liveTip];
    pick("Stack actions…");
    await done();
    cx.sleep = async () => {};
    const method = queue ? "Add to merge queue" : "Squash and merge";
    pick(method + "…");
    const page = visiblePage(panel, "confirm-action");
    panel.navigate("last", cx);
    pick(method);
    expect(page.posting).toBeTrue();
    expect(panel.rows(page)[0]).toMatchObject({ id: "merge-progress" });
    await done();
    expect(currentPage(panel)).toBe(page);
    expect(page.title).toBe(title);
    expect(page.error ?? null).toBe(status === "failed" ? "Approval required" : null);
    expect(viewContext(page).action).toBe(status === "failed" ? "return" : "result");
    const waiting = status !== "merged" && status !== "failed";
    const titles = [title, "Pull requests", ...(waiting ? ["Refresh result"] : [])];
    expect(panel.rows(page).map((row) => row.title)).toEqual(titles);
    expect(panel.rows(page)[1].collapsed).toBeTrue();
    page.at = page.selection.reconcile(panel.rows(page), page.at);
    panel.navigate("pick", cx);
    const outcomes = panel.rows(page).filter((row) => row.id?.startsWith("outcome:"));
    expect(outcomes.map((row) => row.title)).toEqual(["#10", "#11"]);
    expect(outcomes[0].status).toBe(status === "merged" ? "Passed" : status === "failed" ? "Skipped" : "Pending");
    // The expanded rows have painted. Collapse, G and Enter can all
    // arrive before another frame, especially on a long stack.
    page.at = page.selection.reconcile(panel.rows(page), page.at);
    panel.navigate("pick", cx);
    expect(panel.rows(page)).toHaveLength(titles.length);
    if (waiting) {
      panel.navigate("last", cx);
      expect(panel.rows(page)[page.at]?.id).toBe("refresh-result");
      panel.navigate("pick", cx);
      expect(page.refreshing).toBeTrue();
      await done();
      expect(page.title).toBe(title);
    }
    expect(refreshed()).toBeUndefined();
    panel.publish(page, cx);
    panel.pick(page, "action:" + method, cx);
    await done();
    expect(calls.filter((args) => args.includes("PUT"))).toHaveLength(1);
    panel.navigate("close-popup", cx);
    if (status !== "failed") {
      expect(refreshed()).toContain("#11");
    } else {
      expect(currentPage(panel).kind).toBe("list");
    }
  }
});

test("the stack popup confirms a cascading rebase separately from rebase and merge", async () => {
  for (const state of ["clean", "behind", "dirty"]) {
    const { panel, pick, cx, calls, done } = actionPanel((args) => {
      const pr = args[3].endsWith("/10") ? baseLayer : liveTip;
      return { ...rest(pr), stack: pr.stack, mergeable_state: pr === baseLayer ? state : "clean" };
    });
    const opened: Array<string> = [];
    cx.open_url = (url) => opened.push(url);
    if (state === "behind") {
      panel.session.checkout = new Review(store(), "s", repo);
    }
    panel.session.pulls = [baseLayer, liveTip];
    pick("Stack actions…");
    await done();
    const menu = visiblePage(panel, "merge");
    const rows = panel.rows(menu);
    expect(rows.some((row) => row.id === "method:rebase")).toBe(state === "clean");
    const behind = state === "behind";
    const link = behind ? "rebase-stack:42" : "open-github:11";
    expect(rows.at(-1)?.id).toBe(link);
    expect(rows.at(-1)?.title).toBe(behind ? "Rebase stack" : "Open stack on GitHub ↗");
    if (behind) {
      expect(rows.flatMap((row) => row.text ?? [])).toEqual(["#10 · Behind"]);
      expect(rows[menu.at].title).toBe("Rebase stack");
    }
    menu.at = menu.selection.reconcile(rows, menu.at);
    panel.navigate("last", cx);
    panel.navigate("pick", cx);
    await done();
    if (behind) {
      const confirmation = visiblePage(panel, "confirm-action");
      expect(confirmation.operation.kind).toBe("restack");
      expect(confirmation.title).toBe("Rebase stack #42 → master?");
      expect(confirmation.control).toBe("close");
      expect(panel.rows(confirmation).at(-1)?.title).toBe("Confirm rebase");
      expect(opened).toEqual([]);
      panel.navigate("pick", cx);
      expect(currentPage(panel).kind).toBe("list");
    } else {
      expect(opened).toEqual([`https://github.com/${repo}/pull/11`]);
      expect(currentPage(panel)).toBe(menu);
    }
    expect(calls.some((args) => args.includes("--method"))).toBeFalse();
    panel.navigate("close-popup", cx);
    panel.pick(menu, link, cx);
    expect(opened).toHaveLength(behind ? 0 : 1);
  }
});

test("the rebase disclosure links each PR and distinguishes unchanged branches from conflicts", async () => {
  const { panel, pick, cx, done } = actionPanel((args) => {
    const pr = args[3].endsWith("/10") ? baseLayer : liveTip;
    return { ...rest(pr), stack: pr.stack, mergeable_state: pr === liveTip ? "behind" : "clean" };
  });
  const opened: Array<string> = [];
  cx.open_url = (url) => opened.push(url);
  panel.session.pulls = [baseLayer, liveTip];
  pick("Stack actions…");
  await done();
  pick("Rebase stack");
  const page = visiblePage(panel, "confirm-action");
  page.actionTitle = "Rebase stack #42";
  page.control = undefined;
  page.title = "Rebased 1 PR";
  page.selection.resetList();
  page.result = { status: "rebased", note: page.title, changed: [11] };
  pick("Pull requests");
  expect(
    panel
      .rows(page)
      .slice(2)
      .map((row) => row.tag),
  ).toEqual(["Unchanged", "Rebased"]);
  pick("#11");
  expect(opened).toEqual([`https://github.com/${repo}/pull/11`]);
  page.result = undefined;
  page.title = "Rebase failed";
  page.error = "#11 · Conflict in src/main.rs";
  const rows = panel.rows(page);
  expect(rows[0].subtitle).toBeUndefined();
  expect(rows[2].status).toBe("Skipped");
  expect(rows[3]).toMatchObject({ status: "Failed", subtitle: "Conflict in src/main.rs" });
});

test("a clean GitHub status can still have an outdated parent in a stack", async () => {
  const { panel, pick, done } = actionPanel(
    (args) => {
      const pr = args[3].endsWith("/10") ? baseLayer : liveTip;
      return { ...rest(pr), stack: pr.stack };
    },
    undefined,
    (args) => {
      if (!args[5].includes("firstChange:")) {
        return queueResponse(false);
      }
      const pr = args.includes("number=10") ? baseLayer : liveTip;
      const oid = pr.number === 10 ? pr.baseRefOid : "old-parent";
      return {
        data: {
          repository: {
            pullRequest: { ...pr, firstChange: { nodes: [{ commit: { parents: { nodes: [{ oid }] } } }] } },
          },
        },
      };
    },
  );
  panel.session.pulls = [baseLayer, liveTip];
  pick("Stack actions…");
  await done();
  const menu = visiblePage(panel, "merge");
  expect(
    panel
      .rows(menu)
      .filter((row) => row.action)
      .map((row) => row.title),
  ).toEqual(["Rebase stack"]);
});

test("Conversation confirms a rebase without opening a browser or touching the checkout", () => {
  const { panel, pick, cx, calls, policyCalls, switchSession } = actionPanel(() => ({}));
  const opened: Array<string> = [];
  cx.open_url = (url: string) => opened.push(url);
  panel.session.pulls = [baseLayer, { ...liveTip, mergeStateStatus: "BEHIND" }];
  const map = place(panel, { kind: "detail", pr: panel.session.pulls[1] });
  pick("Rebase stack");
  expect(visiblePage(panel, "confirm-action").operation.kind).toBe("restack");
  pick("Cancel");
  expect(currentPage(panel)).toBe(map);
  switchSession();
  panel.pick(map, "rebase-stack:42", cx);
  expect(opened).toHaveLength(0);
  expect(calls).toHaveLength(0);
  expect(policyCalls).toHaveLength(0);
});

test("a partial stack or one with a draft explains the blocker before any request", async () => {
  for (const members of [
    [liveTip],
    [baseLayer],
    [baseLayer, { ...liveTip, isDraft: true }],
    [{ ...baseLayer, isDraft: true }, liveTip],
  ]) {
    const { panel, pick, done, calls } = actionPanel(() => ({}));
    panel.session.pulls = members;
    pick("Stack actions…");
    await done();
    const page = visiblePage(panel, "merge");
    expect(page.error).toContain(members.length < 2 ? "Incomplete stack" : "Draft");
    expect(panel.rows(page).map((row) => row.title)).toEqual(["Open stack on GitHub ↗"]);
    expect(calls).toEqual([]);
  }
});

test("heading confirmation rechecks both stack revisions and session links before any write", async () => {
  for (const change of ["unlink", "revision"]) {
    let confirmed = false;
    const { panel, pick, done, calls, cx } = actionPanel((args) => {
      const layer = args[3].endsWith("/10") ? baseLayer : liveTip;
      const response = rest(layer);
      if (confirmed && change === "revision") {
        response.head.sha = "changed";
      }
      return { ...response, stack: layer.stack };
    });
    panel.session.pulls = [liveTip, baseLayer];
    pick("Stack actions…");
    await done();
    pick("Squash and merge…");
    confirmed = true;
    if (change === "unlink") {
      panel.session.review.update(10, (entry) => {
        entry.reason = "Hidden";
      });
    }
    panel.navigate("last", cx);
    pick("Squash and merge");
    await done();
    expect(currentPage(panel).error).toContain("changed");
    expect(calls.some((args) => args.includes("PUT"))).toBeFalse();
  }
});

test("native stack merges require every lower layer, show the full impact and poll the accepted request only", async () => {
  const stack = { number: 34, size: 2, base: { ref: "master" } };
  const lower = { ...foundation, stack: { ...stack, position: 1 } };
  const upper = { ...middle, stack: { ...stack, position: 2 } };
  const uuid = "630b9d5e-3f2a-4f7e-8b0c-2d5f9a8c1e42";
  const { panel, calls, pick, done, refreshed, cx } = actionPanel(
    (args) => {
      if (args.includes("PUT")) {
        return { status: "pending", details: { uuid } };
      }
      if (args[3].endsWith(uuid)) {
        return { status: "enqueued" };
      }
      const pr = args[3].endsWith("/10") ? lower : upper;
      return { ...rest(pr), stack: pr.stack };
    },
    undefined,
    () => queueResponse(true),
  );
  cx.sleep = async () => {};
  place(panel, { kind: "detail", pr: upper });
  for (const members of [[upper], [upper, { ...lower, isDraft: true }]]) {
    panel.session.pulls = members;
    expect(panel.rows(currentPage(panel)).some((r) => r.title === "Merge pull request…")).toBeFalse();
  }
  panel.session.pulls = [upper, lower];
  pick("Merge pull request…");
  await done();
  pick("Add to merge queue…");
  expect(panel.rows(currentPage(panel))[1].text).toContain("every open lower layer");
  pick("Queue 2 PRs");
  await done();
  expect(calls.map((args) => args[3])).toEqual([
    `repos/${repo}/pulls/10`,
    `repos/${repo}/pulls/11`,
    `repos/${repo}/pulls/11/merge-async`,
    `repos/${repo}/pulls/11/merge-async/${uuid}`,
  ]);
  expect(calls[2].slice(-6)).toEqual(["--method", "PUT", "-f", "sha=b", "-f", "merge_action=merge_queue"]);
  expect(calls.filter((args) => args.includes("PUT"))).toHaveLength(1);
  expect(refreshed()).toContain("entered the merge queue");
});

test("one open stack layer accepts a single edited message on the SHA-pinned asynchronous merge", async () => {
  const { panel, calls, pick, done } = actionPanel(
    (args) =>
      args.includes("PUT") ? { status: "merged", details: {} } : { ...rest(baseLayer), stack: baseLayer.stack },
    undefined,
    undefined,
    { ...baseLayer, squashTitle: "Foundation (#10)", squashBody: "" },
  );
  panel.session.pulls = [liveTip, baseLayer];
  place(panel, { kind: "detail", pr: baseLayer });
  pick("Merge pull request…");
  await done();
  pick("Squash and merge…");
  expect(panel.commitTitle.value()).toBe("Foundation (#10)");
  panel.commitBody.set_value("First layer only");
  pick("Confirm squash and merge");
  await done();
  expect(calls.map((args) => args[3])).toEqual([`repos/${repo}/pulls/10`, `repos/${repo}/pulls/10/merge-async`]);
  expect(calls[1].slice(-10)).toEqual([
    "-f",
    "sha=a",
    "-f",
    "merge_action=direct_merge",
    "-f",
    "merge_method=squash",
    "-f",
    "commit_title=Foundation (#10)",
    "-f",
    "commit_message=First layer only",
  ]);
});

test("an interrupted confirmation refreshes the same request in place, even if the result later fails", async () => {
  for (const final of ["merged", "failed"]) {
    const uuid = "630b9d5e-3f2a-4f7e-8b0c-2d5f9a8c1e42";
    let dropped = false;
    const { panel, pick, done, calls, cx } = actionPanel((args) => {
      if (args.includes("PUT")) {
        return { status: "pending", details: { uuid } };
      }
      if (args[3].endsWith(uuid)) {
        if (!dropped) {
          dropped = true;
          throw new Error("Offline");
        }
        return { status: final, details: { message: "Approval required" } };
      }
      const pr = args[3].endsWith("/10") ? baseLayer : liveTip;
      return { ...rest(pr), stack: pr.stack };
    });
    cx.sleep = async () => {};
    panel.session.pulls = [baseLayer, liveTip];
    pick("Stack actions…");
    await done();
    pick("Squash and merge…");
    panel.navigate("last", cx);
    pick("Squash and merge");
    await done();
    const page = visiblePage(panel, "confirm-action");
    expect(page.result?.uuid).toBe(uuid);
    pick("Refresh result");
    panel.refreshMerge(page, cx);
    await done();
    expect(currentPage(panel)).toBe(page);
    expect(page.title).toBe(final === "merged" ? "Merged 2 PRs" : "Merge failed");
    expect(page.error ?? null).toBe(final === "merged" ? null : "Approval required");
    expect(panel.rows(page).some((item) => item.title === "Refresh result")).toBeFalse();
    panel.publish(page, cx);
    panel.refreshMerge(page, cx);
    await done();
    expect(calls.filter((args) => args.includes("PUT"))).toHaveLength(1);
    expect(calls.filter((args) => args[3].endsWith(uuid))).toHaveLength(2);
  }
});
