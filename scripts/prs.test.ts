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
  r.associate(pulls, "topic", [10]);
  expect(r.rows(pulls).map((e) => [e.number, e.reason])).toEqual([
    [10, "Reported"],
    [11, "Branch"],
    [12, null],
    [13, null],
  ]);
  r.update(10, (item) => {
    item.reason = "Hidden";
  });
  r.associate(pulls, "child", [10]);
  expect(new review.Review(db, "session", repo.toLowerCase()).rows([]).map((e) => e.number)).toEqual([11, 12]);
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
  const page = panel.page;
  page.kind = "list";
  const rows = panel.rows(page);
  const id = (r: { id: string }) => r.id;
  page.at = page.selection.reconcile(rows, 1, id);
  const opened: number[] = [];
  panel.open = (n: number) => opened.push(n);
  panel.review.associate([], null, [parent.number]);
  panel.navigate("pick", { notify() {} });
  page.at = page.selection.reconcile(panel.rows(page), page.at, id);
  expect(page.at).toBe(3);
  panel.pick(page, 1, { notify() {} }, rows[1].id);
  panel.pulls = [parent];
  panel.navigate("pick", { notify() {} });
  expect(opened).toEqual([11, 11]);
});

test("Back is reachable from every PR child, including a loading page and a virtual diff", () => {
  const { panel } = view();
  const parent = panel.page;
  const cx = { notify() {} };
  for (const kind of ["detail", "files", "diff", "conversation", "edit", "confirm", "agents"]) {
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
