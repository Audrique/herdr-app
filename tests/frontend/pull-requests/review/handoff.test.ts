import { preparePage } from "../../../../defaults/mods/prs/pages/navigation.ts";
import { Review, handoff } from "../../../../defaults/mods/prs/review/drafts.ts";
import { currentPage, pickAction, place, view, visiblePage } from "../fixtures/panel";
import { draft, pr, repo, store } from "../fixtures/pulls";
import { expect, test } from "bun:test";

test("handoff only starts the chosen installed agent with local notes, never PR prose or keystrokes", () => {
  const { panel, actions, switchSession } = view();
  const page = preparePage({
    kind: "agents",
    pr,
    drafts: [draft, { id: "general", body: "general" }],
    agents: [],
    parent: currentPage(panel),
  });
  panel.session.checkout = new Review(store(), "s", repo);
  for (const note of page.drafts) {
    panel.session.review.save(pr.number, note);
  }
  const agent = { run: ["example-agent", "--profile", "test"] };
  panel.page = page;
  panel.start(page, agent, { notify() {} });
  expect(actions).toEqual([
    [
      "tab.new",
      { space: "s", folder: "/checkout", name: "Review #11", argv: agent.run, task: handoff(pr, page.drafts) },
    ],
  ]);
  const task = handoff(pr, page.drafts);
  for (const text of [pr.url, "@some path:4 (LEFT", draft.body, "general"]) {
    expect(task).toContain(text);
  }
  expect(task).not.toContain("untrusted");
  panel.page = page;
  switchSession();
  panel.start(page, agent, { notify() {} });
  expect(actions).toHaveLength(1);
});

test("review offers three explicit destinations, confirms exact agent and keeps notes after sending", async () => {
  const target = {
    terminal: "t12",
    name: "Agent",
    tab: "tab",
    pane: "p",
    status: "idle",
    cwd: "/checkout",
    app: "agent",
    program: { agent: true, name: "Agent" },
    viewport: { left: 0, right: 500, top: 0, bottom: 400 },
  };
  const sent: Array<Array<unknown>> = [];
  const { panel, actions } = view({
    panes: () => [target],
    exec: async (...args: Array<unknown>) => {
      sent.push(args);
      return { code: 0, stdout: "", stderr: "" };
    },
  });

  panel.session.checkout = new Review(store(), "s", repo);
  panel.session.review.save(pr.number, draft);
  const general = { id: "general", body: "another note" };
  panel.session.review.save(pr.number, general);
  const tasks: Array<Promise<void>> = [];
  const cx = {
    notify() {},
    spawn(fn: (cx: unknown) => Promise<void>) {
      tasks.push(fn(cx));
    },
  };
  place(panel, { kind: "detail", pr });
  panel.navigate("review", cx);
  const tray = currentPage(panel);
  const rows = panel.rows(tray);
  expect(rows.map((item) => item.title)).toEqual(
    expect.arrayContaining(["New agent…", "Send to Agent…", "Post to GitHub…"]),
  );
  pickAction(panel, "Send to Agent…", cx);
  const page = visiblePage(panel, "deliver");
  expect(page.kind).toBe("deliver");
  expect(panel.rows(page)[0].title).toBe("Cancel");
  expect(sent).toHaveLength(0);
  panel.deliver(page, cx);
  panel.deliver(page, cx);
  await Promise.all(tasks);
  expect(sent).toHaveLength(1);
  expect(sent[0]).toEqual([
    "hc",
    ["send", "--if", "idle", target.terminal, handoff(pr, [draft, general])],
    { timeout: 90_000 },
  ]);
  expect(actions).toEqual([]);
  expect(panel.session.review.drafts(pr.number)).toEqual([draft, general]);
  expect(currentPage(panel)).toBe(tray);
});
