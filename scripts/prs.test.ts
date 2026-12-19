import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import * as github from "../defaults/mods/prs/github.js";
import * as review from "../defaults/mods/prs/review.js";

const repo = "Owner/Repo";
function pull(number: number, head: string, base: string, source = repo) {
  return {
    number,
    url: github.urlFor(repo, number),
    title: "untrusted title",
    body: "untrusted body",
    headRepository: { nameWithOwner: source },
    headRefName: head,
    baseRefName: base,
    headRefOid: "123456789",
    baseRefOid: "abcdef012",
  };
}
const parent = pull(10, "parent", "master");
const pr = pull(11, "topic", "parent");
const child = pull(12, "child", "topic");
const fork = pull(13, "topic", "parent", "Elsewhere/repo");
const patch = "@@ -3,3 +4,3 @@\n one\n-old\n+new\n two\n@@ -30 +90 @@\n-old\n\\ No newline at end of file\n+new";
const file = { filename: "@some path", patch };
const anchor = github.patchRows(pr, file)[2].anchor;
const draft = { id: "local", anchor, body: "@not-a-file\n$(not a command) {owner}" };
function store() {
  const data = new Map<string, string>();
  return { getItem: (key: string) => data.get(key), setItem: (key: string, value: string) => data.set(key, value) };
}

test("only GitHub.com origins with unambiguous owner/repo paths", () => {
  for (const prefix of ["git@github.com:", "ssh://git@github.com/", "https://github.com/"])
    expect(github.origin(`${prefix}${repo}.git\n`)).toBe(repo);
  for (const url of [
    "/local/repo",
    "https://github.com.evil/a/b",
    "https://github.com/a/..",
    "https://github.com/a/b?q",
    "git@github.com:a/b/c",
  ])
    expect(() => github.origin(url)).toThrow();
});

test("reported PRs belong to the closest session pane, not a parent in another session", () => {
  const terminals = [
    { address: "a", labels: { "herdr.pr.10": parent.url } },
    {
      address: "b",
      parent: "a",
      labels: { "herdr.pr.11": pr.url, "herdr.pr.12": "https://github.com/other/repo/pull/12" },
    },
    { address: "c", parent: "b", labels: { "herdr.pr.12": child.url } },
    { address: "d", parent: "d", labels: { "herdr.pr.13": fork.url } },
  ];
  const panes = [
    { terminal: "a", tab: "x" },
    { terminal: "c", tab: "y" },
  ];
  expect([...review.reported({ tabs: [{ id: "x" }] }, panes, terminals, repo)]).toEqual([10, 11]);
  expect([...review.reported({ tabs: [{ id: "y" }] }, panes, terminals, repo)]).toEqual([12]);
});

test("stack links and session matching respect the source repository and explicit removal", () => {
  const db = store();
  const r = new review.Review(db, "session", repo);
  const pulls = [child, fork, pr, parent];
  expect(review.neighbors(pr, pulls, repo)).toEqual([
    { label: "Next", pr: child },
    { label: "Base", pr: parent },
  ]);
  expect(review.neighbors(child, pulls, repo)).toEqual([{ label: "Base", pr }]);
  r.update(11, (item) => {
    item.reason = "Branch";
  });
  r.save(11, draft);
  r.save(13, draft);
  r.update(12, (item) => {
    item.reason = "Pinned";
  });
  r.associate([10, 12]);
  expect(r.rows(pulls).map((e) => [e.number, e.reason])).toEqual([
    [10, "Reported"],
    [12, "Linked"],
  ]);
  r.update(10, (item) => {
    item.reason = "Hidden";
  });
  r.save(10, draft);
  r.associate([10, 11]);
  const reopened = new review.Review(db, "session", repo.toLowerCase());
  expect(reopened.rows([]).map((e) => e.number)).toEqual([11, 12]);
  expect(reopened.drafts(10)).toEqual([draft]);
  expect(reopened.drafts(11)).toEqual([draft]);
  expect(reopened.drafts(13)).toEqual([draft]);
});

test("drafts survive reload without crossing sessions, repositories, or PRs; late success cannot erase an edit", () => {
  const db = store();
  const r = new review.Review(db, "s", repo);
  r.save(11, draft);
  expect(new review.Review(db, "s", repo).drafts(11)).toEqual([draft]);
  expect(new review.Review(db, "s", "another/repo").drafts(11)).toEqual([]);
  expect(new review.Review(db, "s2", repo).drafts(11)).toEqual([]);
  expect(r.drafts(10)).toEqual([]);
  r.save(11, { ...draft, body: "edited" });
  r.remove(11, draft);
  expect(r.drafts(11)[0].body).toBe("edited");
  r.save(11, { ...draft, body: "" });
  expect(r.rows([])).toEqual([]);
});

test("old/new side line numbers reset at each hunk and skip metadata", () => {
  expect(
    github
      .patchRows(pr, file)
      .filter((r) => r.anchor)
      .map((r) => [r.oldLine, r.newLine]),
  ).toEqual([
    [3, 4],
    [4, null],
    [null, 5],
    [5, 6],
    [30, null],
    [null, 90],
  ]);
  expect(github.patchRows(pr, file).map((r) => r.anchor && [r.anchor.side, r.anchor.line])).toEqual([
    undefined,
    ["RIGHT", 4],
    ["LEFT", 4],
    ["RIGHT", 5],
    ["RIGHT", 6],
    undefined,
    ["LEFT", 30],
    undefined,
    ["RIGHT", 90],
  ]);
});

const result = (value: unknown) => ({ code: 0, stdout: JSON.stringify(value), stderr: "" });
function service(snapshot = pr) {
  const calls: string[][] = [];
  const api = github.github(async (cmd: string, args: string[]) => {
    calls.push([cmd, ...args]);
    return result(args[0] === "pr" ? snapshot : []);
  }, repo);
  return { api, calls };
}

test("explicit raw GitHub posts target the reviewed SHA/side or the PR conversation", async () => {
  const { api, calls } = service();
  await api.post(pr, draft);
  expect(calls[1]).toEqual([
    "gh",
    "api",
    "--hostname",
    "github.com",
    `repos/${repo}/pulls/11/comments`,
    "--method",
    "POST",
    "-f",
    `body=${draft.body}`,
    "-f",
    "commit_id=123456789",
    "-f",
    "path=@some path",
    "-f",
    "side=LEFT",
    "-F",
    "line=4",
  ]);
  await api.post(pr, { body: "general" });
  expect(calls[3].slice(4)).toEqual([`repos/${repo}/issues/11/comments`, "--method", "POST", "-f", "body=general"]);
});

test("never publish, or offer a mixed-revision patch, if the PR moved", async () => {
  for (const update of [{ headRefOid: "new" }, { baseRefOid: "new" }, { url: parent.url }]) {
    const { api, calls } = service({ ...pr, ...update });
    await expect(api.files(pr, 1)).rejects.toThrow();
    await expect(api.post(pr, draft)).rejects.toThrow();
    expect(calls.some((args) => args.includes("POST"))).toBe(false);
  }
  const missing = { ...pr, baseRefOid: "" };
  await expect(service(missing).api.post(missing, { body: "general" })).rejects.toThrow("diff changed");
  const { api, calls } = service();
  await expect(api.post(pr, { ...draft, anchor: { ...anchor, base: "older" } })).rejects.toThrow();
  expect(calls).toEqual([]);
});

// Exercise the shared cursor and real visit guard without running any helpers.
const dialog = readFileSync(new URL("../defaults/shared/dialog-keys.js", import.meta.url), "utf8")
  .replace(/^import [^;]+;/gm, "")
  .replace(/^export /gm, "");
const { ListSelection, listIndex } = new Function(`${dialog}\nreturn {ListSelection, listIndex};`)();
function view(overrides = {}) {
  let id = "s";
  const actions: unknown[] = [];
  const bindings = {
    ...github,
    ...review,
    View: class {},
    checking: () => false,
    ListSelection,
    listIndex,
    window: () => ({ visible: true }),
    shared: () => "main",
    settings: () => ({ font_size: 14 }),
    focused: () => ({ space: id, tab: "tab", pane: "p" }),
    panes: () => [{ tab: "tab", pane: "p", terminal: "t", cwd: "/checkout" }],
    spaces: () => [{ active: true, id }],
    layout: () => ({ type: "block", id: "prs", content: { mod: "prs" } }),
    run: (...args: unknown[]) => {
      actions.push(args);
    },
    ...overrides,
  };
  const source = readFileSync(new URL("../defaults/mods/prs/main.js", import.meta.url), "utf8")
    .replace(/^import [^;]+;/gm, "")
    .replace("export default class", "class");
  const create = new Function(
    ...Object.keys(bindings),
    `${source}\nreturn {panel: new PullRequests(), visit: context()};`,
  );
  const { panel, visit } = create(...Object.values(bindings));
  panel.nav = { select() {} };
  panel.reset(visit);
  return {
    panel,
    actions,
    switchSession() {
      id = "other";
    },
  };
}

test("handoff only starts the chosen installed agent with local notes, never PR prose or keystrokes", () => {
  const { panel, actions, switchSession } = view();
  const page = { pr, drafts: [draft, { body: "general" }], parent: {} };
  const agent = { run: ["example-agent", "--profile", "test"] };
  panel.page = page;
  panel.start(page, agent, { notify() {} });
  expect(actions).toEqual([
    [
      "tab.new",
      { space: "s", folder: "/checkout", name: "Review #11", argv: agent.run, task: review.handoff(pr, page.drafts) },
    ],
  ]);
  const task = review.handoff(pr, page.drafts);
  for (const text of [pr.url, "@some path:4 (LEFT", draft.body, "general"]) expect(task).toContain(text);
  expect(task).not.toContain("untrusted");
  panel.page = page;
  switchSession();
  panel.start(page, agent, { notify() {} });
  expect(actions).toHaveLength(1);
});

test("late visit responses never replace the next session's selection", async () => {
  const { panel, switchSession } = view();
  const pending = Promise.withResolvers<object>();
  const page = { pr: null };
  let work: Promise<void> | undefined;
  const cx = {
    notify() {},
    spawn(fn: (c: unknown) => Promise<void>) {
      work = fn(cx);
    },
  };
  panel.load(page, cx, () => pending.promise);
  switchSession();
  pending.resolve({ pr });
  await work;
  expect(page.pr).toBeNull();
  expect(panel.visit).toBeNull();
});

test("checks, hidden panels and remote sessions never start local discovery", () => {
  const block = { type: "block", id: "prs", content: { mod: "prs" } };
  for (const host of [
    { checking: () => true },
    { window: () => ({ visible: false }) },
    { spaces: () => [{ id: "remote/s", active: true, machine: "remote" }] },
    { layout: () => ({ type: "column", hidden: true, children: [block] }) },
    { layout: () => ({ type: "stack", active: "files", children: [block, { id: "files" }] }) },
  ]) {
    const { panel } = view(host);
    panel.refresh({
      spawn() {
        throw new Error("unexpected helper");
      },
    });
    expect(panel.page).toBeNull();
  }
});

test("loading requires activation and a replacement pane cannot continue a request", async () => {
  let terminal = "a";
  const calls: string[] = [];
  const remote = Promise.withResolvers<ReturnType<typeof result>>();
  const { panel } = view({
    panes: () => [{ tab: "tab", pane: "p", terminal, cwd: "/checkout" }],
    exec: (program: string) => {
      calls.push(program);
      return remote.promise;
    },
  });
  const tasks: Promise<void>[] = [];
  const cx = {
    notify() {},
    spawn(fn: (c: unknown) => Promise<void>) {
      tasks.push(fn(cx));
    },
  };
  const ready = panel.page;
  const rows = panel.rows(ready);
  ready.at = ready.selection.reconcile(rows, 0, (r: { id: string }) => r.id);
  expect(rows[0].title).toBe("Load pull requests");
  expect(calls).toEqual([]);
  panel.pick(ready, 0, cx);
  terminal = "b";
  remote.resolve({ code: 0, stdout: "git@github.com:Owner/Repo.git", stderr: "" });
  await Promise.all(tasks);
  expect(calls).toEqual(["git"]);
  expect(panel.page).toBeNull();
});

test("a hidden PR cannot publish after async SHA verification", async () => {
  const block = { type: "block", id: "prs", content: { mod: "prs" }, hidden: false };
  const calls: string[][] = [];
  const { panel } = view({
    layout: () => block,
    exec: async (_program: string, args: string[]) => {
      calls.push(args);
      block.hidden = true;
      return result(pr);
    },
  });
  panel.review = new review.Review(store(), "s", repo);
  const api = panel.client(panel.page);
  await expect(api.post(pr, draft)).rejects.toThrow("no longer visible");
  expect(calls).toHaveLength(1);
  expect(calls[0].slice(0, 3)).toEqual(["pr", "view", "11"]);
});

test("a report moving another PR ahead of the selected one cannot redirect Enter or a click", () => {
  const { panel } = view();
  panel.review = new review.Review(store(), "s", repo);
  panel.pulls = [pr, parent];
  panel.review.associate([pr.number]);
  const page = panel.page;
  page.kind = "list";
  const rows = panel.rows(page);
  const id = (r: { id: string }) => r.id;
  page.at = page.selection.reconcile(rows, 0, id);
  const opened: number[] = [];
  panel.open = (n: number) => opened.push(n);
  panel.review.associate([parent.number]);
  panel.navigate("pick", { notify() {} });
  page.at = page.selection.reconcile(panel.rows(page), page.at, id);
  expect(page.at).toBe(1);
  panel.pick(page, 0, { notify() {} }, rows[0].id);
  panel.review.update(pr.number, (item) => {
    item.reason = "Hidden";
  });
  panel.navigate("pick", { notify() {} });
  expect(opened).toEqual([11, 11]);
});

test("Back is reachable from every PR child, including a loading page and a virtual diff", () => {
  const { panel } = view();
  const parent = panel.page;
  const cx = { notify() {} };
  for (const kind of ["link", "detail", "files", "diff", "conversation", "edit", "confirm", "agents"]) {
    const page = { kind, parent, at: 0, rows: [{}, {}], selection: { listIds: ["a", "b"] } };
    panel.page = page;
    for (const key of ["up", "up", "down", "down"]) panel.navigate(key, cx);
    expect(page.at).toBe(1);
    panel.navigate("first", cx);
    panel.navigate("pick", cx);
    expect(panel.page).toBe(parent);
  }
  panel.page = { kind: "detail", parent, loading: true, at: 1 };
  panel.navigate("up", cx);
  panel.page.loading = false;
  panel.navigate("pick", cx);
  expect(panel.page).toBe(parent);
});

test("a queued activation cannot run a replacement agent command under the same name", () => {
  const { panel, actions } = view();
  const page = panel.page;
  Object.assign(page, { kind: "agents", pr, drafts: [draft], agents: [{ name: "A", key: "a", run: ["agent"] }] });
  const rows = panel.rows(page);
  page.at = page.selection.reconcile(rows, 2, (r: { id: string }) => r.id);
  page.agents[0].run = ["other"];
  panel.navigate("pick", { notify() {} });
  panel.pick(page, 2, { notify() {} }, rows[2].id);
  expect(actions).toEqual([]);
});

test("a failed publish keeps the draft and never retries on a second activation", async () => {
  const { panel } = view();
  panel.sending = new Set();
  panel.review = new review.Review(store(), "s", repo);
  panel.review.save(pr.number, draft);
  const page = { kind: "confirm", pr, draft, parent: {} };
  panel.page = page;
  const pending = Promise.withResolvers<void>();
  const work: Promise<void>[] = [];
  const cx = {
    notify() {},
    spawn(fn: (c: unknown) => Promise<void>) {
      work.push(fn(cx));
    },
  };
  panel.client = () => ({ post: () => pending.promise });
  panel.post(page, cx);
  panel.post(page, cx);
  expect(work).toHaveLength(1);
  pending.reject(new Error("offline"));
  await Promise.all(work);
  expect(panel.page.error).toContain("offline");
  expect(panel.rows(page).map((r: { title: string }) => r.title)).toEqual(["Go back"]);
  expect(panel.review.drafts(pr.number)).toEqual([draft]);
});

test("link only exact same-origin pull URLs or positive safe numbers", () => {
  for (const value of ["11", " #11 ", pr.url, pr.url.toUpperCase()]) expect(github.linkNumber(value, repo)).toBe(11);
  for (const value of [
    "0",
    "#01",
    "1.5",
    "1e2",
    "9007199254740992",
    "--repo",
    `${pr.url}?a`,
    "https://github.com/x/y/pull/11",
    pr.url.replace("pull", "issues"),
  ])
    expect(() => github.linkNumber(value, repo)).toThrow();
});

test("general and inline comments retain their threads, without attaching a different side or revision", () => {
  const comment = {
    id: 1,
    created_at: "2026-01-02",
    path: anchor.path,
    line: anchor.line,
    side: anchor.side,
    commit_id: anchor.head,
  };
  const reply = { ...comment, id: 2, in_reply_to_id: 1 };
  const general = { id: 1, created_at: "2026-01-01" };
  const groups = github.threads([general], [comment, reply]);
  expect(groups).toEqual([[general], [comment, reply]]);
  expect(github.lineThreads(groups, anchor)).toEqual([[comment, reply]]);
  for (const change of [{ side: "RIGHT" }, { head: "new" }, { path: "other" }, { line: 90 }])
    expect(github.lineThreads(groups, { ...anchor, ...change })).toEqual([]);
  expect(github.lineThreads(github.threads([], [reply]), anchor)).toEqual([]);
});

test("check runs and status contexts handle pending, neutral, failed and successful results", async () => {
  expect(
    [
      { status: "IN_PROGRESS" },
      { conclusion: "NEUTRAL" },
      { state: "ERROR" },
      { state: "SUCCESS" },
      { conclusion: "TIMED_OUT" },
    ].map(github.checkStatus),
  ).toEqual(["Pending", "Skipped", "Failed", "Passed", "Failed"]);
  await expect(service({ ...pr, headRefOid: "other" }).api.activity(pr)).rejects.toThrow("diff changed");
});

function tasks() {
  const pending: Promise<void>[] = [];
  const cx = {
    notify() {},
    spawn(fn: (c: unknown) => Promise<void>) {
      pending.push(fn(cx));
    },
  };
  return { cx, done: () => Promise.all(pending) };
}

test("no repository feed, including on an empty session or a late report", async () => {
  const db = store();
  const calls: string[][] = [];
  let labels = {};
  const { panel } = view({
    spaces: () => [{ active: true, id: "s", tabs: [{ id: "tab" }] }],
    terminals: () => [{ address: "t", labels }],
    localStorage: db,
    exec: async (cmd: string, args: string[]) => {
      calls.push([cmd, ...args]);
      return cmd === "git" ? { code: 0, stdout: "git@github.com:Owner/Repo.git" } : result(pr);
    },
  });
  const { cx, done } = tasks();
  panel.refresh(cx);
  await done();
  expect(calls).toEqual([["git", "remote", "get-url", "origin"]]);
  expect(panel.listRows()[0].text).toContain("No pull requests");
  labels = { "herdr.pr.11": pr.url };
  panel.importReports(panel.page, panel.visit.space);
  expect(panel.listRows()[0].id).toBe("pr:11");
  expect(calls).toHaveLength(1);
  panel.refresh(cx);
  await done();
  expect(calls.map((c) => c.slice(0, 4))).toEqual([
    ["git", "remote", "get-url", "origin"],
    ["git", "remote", "get-url", "origin"],
    ["gh", "pr", "view", "11"],
  ]);
  expect(panel.listRows()[0].pr).toEqual(pr);
});

test("explicit linking verifies the response before restoring hidden drafts, and retires a hidden owner", async () => {
  for (const mode of ["success", "wrong", "hidden"]) {
    const { panel, switchSession } = view({ exec: async () => result(mode === "wrong" ? parent : pr) });
    const reviewStore = new review.Review(store(), "s", repo);
    panel.review = reviewStore;
    reviewStore.save(11, draft);
    reviewStore.update(11, (entry) => {
      entry.reason = "Hidden";
    });
    const { cx, done } = tasks();
    panel.page.kind = "list";
    panel.show({ kind: "link", parent: panel.page }, cx);
    expect(panel.rows(panel.page).at(-1).title).toBe("Relink #11");
    panel.link(panel.page, cx, "#11");
    if (mode === "hidden") switchSession();
    await done();
    expect(reviewStore.rows([]).map((r) => r.number)).toEqual(mode === "success" ? [11] : []);
    expect(reviewStore.drafts(11)).toEqual([draft]);
    if (mode === "success") expect(panel.page.kind).toBe("list");
  }
});

test("links are immediately available and a round trip retires the remaining detail lookups", async () => {
  const db = store();
  new review.Review(db, "s", repo).associate([10, 11]);
  const pending = Promise.withResolvers<ReturnType<typeof result>>();
  const started = Promise.withResolvers<void>();
  const calls: string[] = [];
  const { panel } = view({
    spaces: () => [{ active: true, id: "s", tabs: [{ id: "tab" }] }],
    terminals: () => [],
    localStorage: db,
    exec: async (cmd: string, args: string[]) => {
      if (cmd === "git") return { code: 0, stdout: "git@github.com:Owner/Repo.git" };
      calls.push(args[2]);
      started.resolve();
      return pending.promise;
    },
  });
  const { cx, done } = tasks();
  panel.refresh(cx);
  await started.promise;
  const list = panel.page;
  expect(
    panel
      .rows(list)
      .map((r: { id: string }) => r.id)
      .slice(0, 2),
  ).toEqual(["pr:10", "pr:11"]);
  panel.show({ kind: "link", parent: list }, cx);
  panel.back(cx);
  pending.resolve(result(pr));
  await done();
  expect(calls).toEqual(["11"]);
  expect(panel.pulls).toEqual([]);
});

test("tab motions never launch helpers and Back keeps priority over a pending activation", () => {
  const { panel } = view();
  const list = panel.page;
  const page = { kind: "detail", pr, parent: list, at: 1, selection: new ListSelection() };
  panel.page = page;
  panel.pulls = [pr];
  panel.review = new review.Review(store(), "s", repo);
  const cx = { notify() {} };
  const calls: number[] = [];
  panel.files = (_pr: object, n: number) => calls.push(n);
  page.selection.reconcile(panel.rows(page), 1, (r: { id: string }) => r.id);
  for (const key of ["last", "page-up", "page-down", "left", "right", "first"]) panel.navigate(key, cx);
  expect(calls).toEqual([]);
  panel.navigate("pick", cx);
  expect(panel.page).toBe(list);
  panel.page = page;
  for (const key of ["down", "right", "pick"]) panel.navigate(key, cx);
  expect(calls).toEqual([1]);
});

test("virtual diff page motions use the viewport, clamp, and leave the header reachable", () => {
  const { panel } = view();
  const cx = { notify() {} };
  const page = { kind: "diff", at: 5, parent: panel.page, rows: Array.from({ length: 10 }), onBack: false };
  panel.page = page;
  panel.lines = { viewport_size: () => ({ height: 72 }) };
  for (const [key, index] of [
    ["page-down", 8],
    ["page-down", 9],
    ["down", 9],
    ["page-up", 6],
    ["page-up", 3],
    ["page-up", 0],
  ]) {
    panel.navigate(key, cx);
    expect(page.at).toBe(index);
    expect(page.onBack).toBe(false);
  }
  panel.navigate("page-up", cx);
  expect(page.onBack).toBe(true);
  panel.navigate("last", cx);
  expect(page.at).toBe(9);
  expect(page.onBack).toBe(false);
  panel.navigate("first", cx);
  panel.navigate("pick", cx);
  expect(panel.page).toBe(page.parent);
});

test("Overview keeps G then Enter on refresh even with local drafts", () => {
  const { panel } = view();
  const cx = { notify() {} };
  const page = { kind: "detail", pr, parent: panel.page, at: 1, selection: new ListSelection() };
  panel.page = page;
  panel.review = new review.Review(store(), "s", repo);
  panel.review.associate([pr.number]);
  panel.review.save(pr.number, draft);
  const seen: number[] = [];
  panel.open = (number: number) => seen.push(number);
  page.selection.reconcile(panel.rows(page), page.at, (r: { id: string }) => r.id);
  panel.navigate("last", cx);
  panel.navigate("pick", cx);
  expect(seen).toEqual([pr.number]);
  expect(panel.review.rows([])[0].reason).toBe("Reported");
});

test("a large deleted line reserves both line-number gutters without counting patch metadata", () => {
  const { panel } = view();
  panel.page.parent = {};
  panel.horizontal = { scroll_to_item() {} };
  panel.diff(pr, { filename: "long.txt", patch: "@@ -100000,1 +1,0 @@\n-old" }, { notify() {} });
  expect(panel.page.digits).toBe(6);
  expect(panel.page.rows[1].oldLine).toBe(100000);
  expect(panel.page.rows[1].newLine).toBeNull();
});
