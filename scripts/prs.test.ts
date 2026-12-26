import { visibleMod } from "../defaults/shared/visibility.ts";
import type { Detail, FileChange, Activity } from "../defaults/types/pulls.ts";
import { ok, rejects } from "node:assert/strict";

import {
  backLabel,
  preparePage,
  previousPage,
  viewContext,
  rowId,
  publicationKeys,
} from "../defaults/mods/prs/navigation.ts";
import { listIndex, ListSelection } from "../defaults/shared/selection.ts";
import { frontend } from "./frontend";
import { expect, test } from "bun:test";
import { selectedRows, visualLines } from "../defaults/shared/visual-lines.ts";
import type PullRequests from "../defaults/mods/prs/main.ts";
import type { Page, PageOf, NewPage } from "../defaults/mods/prs/navigation.ts";
import { mountView } from "./view-fixture";
import {
  mergeLayers,
  mergeMethods,
  mergeOptions,
  methodsFor,
  planBatch,
  publishAction,
  publishBatch,
} from "../defaults/mods/prs/actions.ts";
import { ReviewCache } from "../defaults/mods/prs/cache.ts";
import { PullSession } from "../defaults/mods/prs/session.ts";
import { cardSizes, cardStep } from "../defaults/mods/prs/card-list.ts";
import { emphasize, lineThreads, patchRows, patchView, readingCenter } from "../defaults/mods/prs/diff.ts";
import { commonDirectory, FileBrowser, fileBatches } from "../defaults/mods/prs/file-browser.ts";
import { checkStatus, github, linkNumber, matches, mergeStatus, threads } from "../defaults/mods/prs/github.ts";
import { origin, urlFor } from "../defaults/mods/prs/checkout.ts";
import {
  Review,
  handoff,
  location,
  neighbors,
  rangeAnchor,
  reported,
  sessionStacks,
  trackedBy,
} from "../defaults/mods/prs/review.ts";

const repo = "Owner/Repo";
function pull(number: number, head: string, base: string, source = repo) {
  return {
    number,
    url: urlFor(repo, number),
    title: "untrusted title",
    isDraft: false,
    state: "OPEN",
    changedFiles: 4,
    additions: 19,
    deletions: 5,
    body: "untrusted body",
    headRepository: { nameWithOwner: source },
    headRefName: head,
    baseRefName: base,
    headRefOid: "123456789",
    baseRefOid: "abcdef012",
  };
}
function rest(pr: ReturnType<typeof pull>) {
  return {
    number: pr.number,
    html_url: pr.url,
    draft: pr.isDraft,
    changed_files: pr.changedFiles,
    additions: pr.additions,
    deletions: pr.deletions,
    title: pr.title,
    body: pr.body,
    state: "open",
    mergeable: true,
    mergeable_state: "clean",
    head: { ref: pr.headRefName, sha: pr.headRefOid, repo: { full_name: pr.headRepository.nameWithOwner } },
    base: { ref: pr.baseRefName, sha: pr.baseRefOid },
  };
}

const parent = pull(10, "parent", "master");
const pr = pull(11, "topic", "parent");
const child = pull(12, "child", "topic");
const fork = pull(13, "topic", "parent", "Elsewhere/repo");
const patch = "@@ -3,3 +4,3 @@\n one\n-old\n+new\n two\n@@ -30 +90 @@\n-old\n\\ No newline at end of file\n+new";
const file = { filename: "@some path", patch, status: "modified", additions: 2, deletions: 2 };
const anchor = patchRows(pr, file)[2].anchor;
if (!anchor) {
  throw new Error("Missing inline anchor in fixture");
}
const draft = { id: "local", anchor, body: "@not-a-file\n$(not a command) {owner}" };
function store() {
  const data = new Map<string, string>();
  return {
    getItem: (key: string) => data.get(key) ?? null,
    setItem: (key: string, value: string) => data.set(key, value),
  };
}

test("unreadable local reviews cannot be overwritten by checkout discovery or a later edit", () => {
  const db = store();
  const notes = new Review(db, "s", repo);
  for (const raw of [
    "{",
    "null",
    "[]",
    JSON.stringify({ 11: { drafts: [{ ...draft, anchor: { ...anchor, line: "3" } }] } }),
    JSON.stringify({ 11: { drafts: [{ id: "pending" }] } }),
  ]) {
    db.setItem(notes.key, raw);
    expect(() => notes.associate([12])).toThrow();
    expect(() => notes.save(11, draft)).toThrow();
    expect(db.getItem(notes.key)).toBe(raw);
  }
});

test("only GitHub.com origins with unambiguous owner/repo paths", () => {
  for (const prefix of ["git@github.com:", "ssh://git@github.com/", "https://github.com/"]) {
    expect(origin(`${prefix}${repo}.git\n`)).toBe(repo);
  }
  for (const url of [
    "/local/repo",
    "https://github.com.evil/a/b",
    "https://github.com/a/..",
    "https://github.com/a/b?q",
    "git@github.com:a/b/c",
  ]) {
    expect(() => origin(url)).toThrow();
  }
});

test("session icons prioritize linked open, draft, closed, then merged regardless of list order", () => {
  const sharedState = new Map<string, unknown>();
  const { panel } = view({
    shared: (key: string) => sharedState.get(key),
    setShared: (key: string, value: unknown) => {
      sharedState.set(key, value);
    },
  });
  place(panel, { kind: "list" });
  panel.session.checkout = new Review(store(), "s", repo);
  panel.session.review.associate([10, 11, 12, 14]);
  panel.session.pulls = [
    { ...parent, state: "MERGED" },
    { ...pr, state: "CLOSED", isDraft: true },
    { ...child, state: "OPEN", isDraft: true },
    { ...pr, number: 14, state: "OPEN", mergeable: "CONFLICTING" },
    { ...fork, state: "OPEN" },
  ];
  for (const [number, color] of [
    [14, "ansi2"],
    [12, "muted"],
    [11, "ansi1"],
    [10, "ansi5"],
  ] as const) {
    expect(panel.sessionColor()).toBe(color);
    expect(sharedState.get("prs.session-colors")).toEqual({ s: color });
    panel.session.pulls.reverse();
    panel.session.review.update(number, (entry) => {
      entry.reason = "Hidden";
    });
  }
  expect(panel.sessionColor()).toBeUndefined();
  expect(sharedState.get("prs.session-colors")).toEqual({});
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
  expect([...reported({ tabs: [{ id: "x" }] }, panes, terminals, repo)]).toEqual([10, 11]);
  expect([...reported({ tabs: [{ id: "y" }] }, panes, terminals, repo)]).toEqual([12]);
});

test("stack links and session matching respect the source repository and explicit removal", () => {
  const db = store();
  const r = new Review(db, "session", repo);
  const pulls = [child, fork, pr, parent];
  expect(neighbors(pr, pulls, repo)).toEqual([
    { label: "Next", pr: child },
    { label: "Base", pr: parent },
  ]);
  expect(neighbors(child, pulls, repo)).toEqual([{ label: "Base", pr }]);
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
  const reopened = new Review(db, "session", repo.toLowerCase());
  expect(reopened.rows([]).map((e) => e.number)).toEqual([11, 12]);
  expect(reopened.drafts(10)).toEqual([draft]);
  expect(reopened.drafts(11)).toEqual([draft]);
  expect(reopened.drafts(13)).toEqual([draft]);
});

test("drafts survive reload without crossing sessions, repositories, or PRs; late success cannot erase an edit", () => {
  const db = store();
  const r = new Review(db, "s", repo);
  r.save(11, draft);
  expect(new Review(db, "s", repo).drafts(11)).toEqual([draft]);
  expect(new Review(db, "s", "another/repo").drafts(11)).toEqual([]);
  expect(new Review(db, "s2", repo).drafts(11)).toEqual([]);
  expect(r.drafts(10)).toEqual([]);
  r.save(11, { ...draft, body: "edited" });
  r.remove(11, draft);
  expect(r.drafts(11)[0].body).toBe("edited");
  r.save(11, { ...draft, body: "" });
  expect(r.rows([])).toEqual([]);
});

test("old/new side line numbers reset at each hunk and skip metadata", () => {
  expect(
    patchRows(pr, file)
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
  expect(patchRows(pr, file).map((r) => r.anchor && [r.anchor.side, r.anchor.line])).toEqual([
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
const readPull = (args: Array<string>) => args[3] === "graphql" && args[5]?.startsWith("query=query HerdrPull(");
const snapshotResult = (pullRequest: unknown) => result({ data: { repository: { pullRequest } } });
function service(snapshot = pr) {
  const calls: Array<Array<string>> = [];
  const api = github(async (cmd: string, args: Array<string>) => {
    calls.push([cmd, ...args]);
    return readPull(args) ? snapshotResult(snapshot) : result(args.includes("POST") ? { id: 3 } : []);
  }, repo);
  return { api, calls };
}

test("a successful process without a GitHub comment ID is not a publication receipt", async () => {
  for (const response of [{}, null, { id: 0 }, { id: "wrong" }]) {
    const client = github(async (_cmd, args) => (readPull(args) ? snapshotResult(pr) : result(response)), repo);
    await rejects(
      client.post(pr, draft, () => {}),
      /Cannot verify/,
    );
    await rejects(
      client.post(pr, { id: "general", body: "Comment" }, () => {}),
      /Cannot verify/,
    );
  }
});

test("explicit raw GitHub posts target the reviewed SHA/side or the PR conversation", async () => {
  const { api, calls } = service();
  await api.post(pr, draft, () => {});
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
  await api.post(pr, { id: "general", body: "general" }, () => {});
  expect(calls[3].slice(4)).toEqual([`repos/${repo}/issues/11/comments`, "--method", "POST", "-f", "body=general"]);
});

test("never publish, or offer a mixed-revision patch, if the PR moved", async () => {
  for (const update of [{ headRefOid: "new" }, { baseRefOid: "new" }, { url: parent.url }]) {
    const { api, calls } = service({ ...pr, ...update });
    await rejects(api.files(pr, 1));
    await rejects(api.post(pr, draft, () => {}));
    expect(calls.some((args) => args.includes("POST"))).toBe(false);
  }
  const missing = { ...pr, baseRefOid: "" };
  await rejects(
    service(missing).api.post(missing, { id: "general", body: "general" }, () => {}),
    /diff changed/,
  );
  const { api, calls } = service();
  await rejects(api.post(pr, { ...draft, anchor: { ...anchor, base: "older" } }, () => {}));
  expect(calls).toEqual([]);
});

interface TestHost {
  notify(): void;
  spawn?: (fn: (cx: unknown) => Promise<void>) => void;
  sleep?: (ms: number) => Promise<void>;
  open_url?: (url: string) => void;
}

function required<T>(value: T | null | undefined): T {
  ok(value !== undefined && value !== null, "Expected fixture data");
  return value;
}

function fakeClient(overrides: Partial<ReturnType<typeof github>>) {
  return {
    ...github(() => {
      throw new Error("Unexpected GitHub request");
    }, repo),
    ...overrides,
  };
}

function pickAction(panel: ReturnType<typeof view>["panel"], title: string, cx: TestHost, id?: string) {
  const page = currentPage(panel);
  const rows = panel.rows(page);
  const index = rows.findIndex((r) => (id ? r.id === id : r.title === title));
  ok(index >= 0 && rows[index].action, `Expected action: ${title}`);
  page.selection.reconcile(rows, index, rowId);
  panel.pick(page, index, cx);
}

function currentPage(panel: { page: Page | null }): Page {
  const { page } = panel;
  if (!page) {
    throw new Error("Expected an active PR page");
  }
  return page;
}

function isPage<K extends Page["kind"]>(page: Page, kind: K): page is PageOf<K> {
  return page.kind === kind;
}

function visiblePage<K extends Page["kind"]>(panel: { page: Page | null }, kind: K): PageOf<K> {
  const page = currentPage(panel);
  if (!isPage(page, kind)) {
    throw new Error(`Expected ${kind}, got ${page.kind}`);
  }
  return page;
}

function place<K extends Page["kind"]>(panel: { page: Page | null }, page: NewPage & { kind: K }): PageOf<K> {
  panel.page = preparePage(page);
  return visiblePage(panel, page.kind);
}

function view(overrides = {}) {
  let id = "s";
  const actions: Array<unknown> = [];
  const bindings = {
    visibleMod,
    PullSession,
    localStorage: store(),
    checkStatus,
    github,
    linkNumber,
    matches,
    mergeStatus,
    urlFor,
    mergeLayers,
    mergeMethods,
    mergeOptions,
    methodsFor,
    planBatch,
    publishAction,
    publishBatch,
    patchView,
    readingCenter,
    backLabel,
    publicationKeys,
    rowId,
    preparePage,
    previousPage,
    viewContext,
    commonDirectory,
    FileBrowser,
    fileBatches,
    cardSizes,
    cardStep,
    selectedRows,
    visualLines,
    recipient: () => null,
    sendNotes: () => {
      throw new Error("unexpected agent send");
    },
    handoff,
    location,
    neighbors,
    rangeAnchor,
    reported,
    sessionStacks,
    trackedBy,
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
    run: (...args: Array<unknown>) => {
      actions.push(args);
    },
    ...overrides,
  };
  const source = frontend("mods/prs/main.ts")
    .replaceAll(/^import [^;]+;/gm, "")
    .replace("export default class", "return class");
  const panel = mountView<PullRequests, TestHost>(source, bindings, "syncVisit", "reset", "navigate", "pick");
  Object.assign(panel, {
    nav: { select() {} },
    input: { set_value() {}, focus() {} },
    fileInput: { set_value() {}, focus() {} },
  });
  panel.syncVisit();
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

test("late visit responses never replace the next session's selection", async () => {
  const { panel, switchSession } = view();
  const pending = Promise.withResolvers<{ pr: typeof pr }>();
  const page: PageOf<"detail"> = preparePage({ kind: "detail" });
  let work: Promise<void> | undefined;
  const cx = {
    notify() {},
    spawn(fn: (c: unknown) => Promise<void>) {
      work = fn(cx);
    },
  };
  panel.schedule(page, cx, () => pending.promise);
  switchSession();
  pending.resolve({ pr });
  await work;
  expect(page.pr).toBeUndefined();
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
      notify() {},
      spawn() {
        throw new Error("unexpected helper");
      },
    });
    expect(panel.page).toBeNull();
  }
});

test("opening starts discovery automatically and a replacement pane cannot continue a request", async () => {
  let terminal = "a";
  const calls: Array<string> = [];
  const remote = Promise.withResolvers<ReturnType<typeof result>>();
  const { panel } = view({
    panes: () => [{ tab: "tab", pane: "p", terminal, cwd: "/checkout" }],
    exec: (program: string) => {
      calls.push(program);
      return remote.promise;
    },
  });
  const tasks: Array<Promise<void>> = [];
  const cx = {
    notify() {},
    spawn(fn: (c: unknown) => Promise<void>) {
      tasks.push(fn(cx));
    },
  };
  expect(panel.rows(currentPage(panel))).toEqual([]);
  panel.tick(cx);
  panel.tick(cx);
  terminal = "b";
  remote.resolve({ code: 0, stdout: "git@github.com:Owner/Repo.git", stderr: "" });
  await Promise.all(tasks);
  expect(calls).toEqual(["git"]);
  expect(panel.page).toBeNull();
});

test("a hidden PR cannot publish after async SHA verification", async () => {
  const block = { type: "block", id: "prs", content: { mod: "prs" }, hidden: false };
  const calls: Array<Array<string>> = [];
  const { panel } = view({
    layout: () => block,
    exec: async (_program: string, args: Array<string>) => {
      calls.push(args);
      block.hidden = true;
      return snapshotResult(pr);
    },
  });
  panel.session.checkout = new Review(store(), "s", repo);
  const api = panel.client(currentPage(panel));
  await rejects(
    api.post(pr, draft, () => {}),
    /no longer visible/,
  );
  expect(calls).toHaveLength(1);
  expect(readPull(calls[0])).toBeTrue();
  expect(calls[0].at(-1)).toBe("number=11");
});

test("a report moving another PR ahead of the selected one cannot redirect Enter or a click", () => {
  const { panel } = view();
  panel.session.checkout = new Review(store(), "s", repo);
  // Once unlinked, a closed PR disappears instead of moving to Other open PRs.
  panel.session.pulls = [{ ...pr, state: "CLOSED" }, parent];
  panel.session.review.associate([pr.number]);
  const page = place(panel, { kind: "list" });

  const rows = panel.rows(page);
  const id = rowId;
  page.at = page.selection.reconcile(rows, 1, id);
  const opened: Array<number> = [];
  panel.open = (n: number) => opened.push(n);
  panel.session.review.associate([parent.number]);
  panel.navigate("pick", { notify() {} });
  page.at = page.selection.reconcile(panel.rows(page), page.at, id);
  expect(page.at).toBe(2);
  panel.pick(page, 1, { notify() {} }, rows[1].id);
  panel.session.review.update(pr.number, (item) => {
    item.reason = "Hidden";
  });
  panel.navigate("pick", { notify() {} });
  expect(opened).toEqual([11, 11]);
});

test("navigation immediately after a fold uses the new rows before the next paint", () => {
  const { panel } = view();
  panel.session.checkout = new Review(store(), "s", repo);
  panel.session.pulls = [{ ...pr, state: "OPEN" }];
  const page = place(panel, { kind: "list" });

  const paint = () => {
    const rows = panel.rows(page);
    page.at = page.selection.reconcile(rows, page.at, (r: { id?: string; text?: string }) => r.id ?? `text:${r.text}`);
    return rows[page.at];
  };
  const keys = (...sequence: Array<string>) => {
    for (const key of sequence) {
      panel.navigate(key, { notify() {} });
    }
  };
  expect(paint().id).toBe("repository");
  keys("pick", "down");
  expect(paint()?.title).toBe("Link a pull request");
  keys("up", "pick", "first", "down");
  expect(paint()?.id).toBe(`pr:${pr.number}`);
});

test("Back is reachable from every PR child, including a loading page and a virtual diff", () => {
  const { panel } = view();
  const list = preparePage({ kind: "list" });
  const detail = preparePage({ kind: "detail", pr, parent: list });
  const files = preparePage({ kind: "files", pr, parent: detail, n: 1, files: [file] });
  const edit = preparePage({ kind: "edit", pr, parent: detail, draft });
  const cx = { notify() {} };
  const children: Array<NewPage> = [
    { kind: "link", parent: list },
    detail,
    files,
    { kind: "diff", parent: files, pr, file, ...patchView(pr, file, []), pan: 0 },
    { kind: "conversation", parent: detail, pr },
    edit,
    { kind: "confirm", pr, draft, parent: edit },
    { kind: "agents", pr, parent: detail, drafts: [draft], agents: [] },
    { kind: "stack", key: "example", member: pr.number, parent: list },
  ];
  Object.assign(panel, { lines: { offset: () => ({ y: 0 }), viewport_size: () => ({ height: 300 }) } });
  for (const child of children) {
    const page = place(panel, child);
    page.selection.listIds = ["a", "b"];

    for (const key of ["up", "up", "down", "down"]) {
      panel.navigate(key, cx);
    }
    expect(page.at).toBe(1);
    panel.navigate("first", cx);
    panel.navigate("pick", cx);
    expect(currentPage(panel)).toBe(required(page.parent));
  }
  place(panel, { kind: "detail", parent: list, loading: true, at: 1 });
  panel.navigate("up", cx);
  currentPage(panel).loading = false;
  panel.navigate("pick", cx);
  expect(currentPage(panel)).toBe(list);
});

test("a queued activation cannot run a replacement agent command under the same name", () => {
  const { panel, actions } = view();
  const page = place(panel, { kind: "agents", pr, drafts: [draft], agents: [{ name: "A", key: "a", run: ["agent"] }] });

  const rows = panel.rows(page);
  page.at = page.selection.reconcile(rows, 2, rowId);
  page.agents[0].run = ["other"];
  panel.navigate("pick", { notify() {} });
  panel.pick(page, 2, { notify() {} }, rows[2].id);
  expect(actions).toEqual([]);
});

test("a failed publish keeps the draft and never retries on a second activation", async () => {
  const { panel } = view();

  panel.session.checkout = new Review(store(), "s", repo);
  panel.session.review.save(pr.number, draft);
  const page = preparePage({
    kind: "confirm",
    pr,
    draft,
    parent: preparePage({ kind: "edit", pr, draft, parent: currentPage(panel) }),
  });
  panel.page = page;
  const pending = Promise.withResolvers<void>();
  const work: Array<Promise<void>> = [];
  const cx = {
    notify() {},
    spawn(fn: (c: unknown) => Promise<void>) {
      work.push(fn(cx));
    },
  };
  panel.client = () => fakeClient({ post: () => pending.promise });
  panel.post(page, cx);
  panel.post(page, cx);
  expect(work).toHaveLength(1);
  pending.reject(new Error("offline"));
  await Promise.all(work);
  expect(currentPage(panel).error).toContain("offline");
  expect(panel.rows(page).map((r) => r.title)).toEqual(["Go back"]);
  expect(panel.session.review.drafts(pr.number)).toEqual([draft]);
});

test("a concurrent edit while checking the revision cancels the single comment POST", async () => {
  const ready = Promise.withResolvers<ReturnType<typeof result>>();
  const calls: Array<string> = [];
  const { panel } = view({
    exec: async (_cmd: string, args: Array<string>) => {
      calls.push(args[3]);
      return ready.promise;
    },
  });
  const review = new Review(store(), "s", repo);
  panel.session.checkout = review;
  review.save(pr.number, draft);
  const parent = preparePage({ kind: "edit", pr, draft, parent: currentPage(panel) });
  const page = place(panel, { kind: "confirm", pr, draft, parent });
  const { cx, done } = tasks();
  panel.post(page, cx);
  const replacement = { ...draft, body: "Edited elsewhere" };
  review.save(pr.number, replacement);
  ready.resolve(snapshotResult(pr));
  await done();
  expect(calls).toEqual(["graphql"]);
  expect(page.error).toContain("Local comment changed");
  expect(review.drafts(pr.number)).toEqual([replacement]);
});

test("reopening the same draft cannot submit it again before the first receipt", async () => {
  const ready = Promise.withResolvers<void>();
  let sends = 0;
  const { panel } = view();
  const review = new Review(store(), "s", repo);
  panel.session.checkout = review;
  review.save(pr.number, draft);
  const parent = preparePage({ kind: "edit", pr, draft, parent: currentPage(panel) });
  const { cx, done } = tasks();
  panel.client = () =>
    fakeClient({
      post: () => {
        sends++;
        return ready.promise;
      },
    });
  const first = place(panel, { kind: "confirm", pr, draft, parent });
  panel.post(first, cx);
  const second = place(panel, { kind: "confirm", pr, draft, parent });
  panel.post(second, cx);
  ready.resolve();
  await done();
  expect(sends).toBe(1);
  expect(review.drafts(pr.number)).toEqual([]);
  expect(panel.page).toBe(second);
  expect(first.posting).toBeFalse();
  expect(panel.sending.size).toBe(0);
});

test("link only exact same-origin pull URLs or positive safe numbers", () => {
  for (const value of ["11", " #11 ", pr.url, pr.url.toUpperCase()]) {
    expect(linkNumber(value, repo)).toBe(11);
  }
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
  ]) {
    expect(() => linkNumber(value, repo)).toThrow();
  }
});

test("general and inline comments retain their threads, without attaching a different side or revision", () => {
  const comment = {
    id: 1,
    body: "inline",
    created_at: "2026-01-02",
    path: anchor.path,
    line: anchor.line,
    side: anchor.side,
    commit_id: anchor.head,
  };
  const reply = { ...comment, id: 2, in_reply_to_id: 1 };
  const general = { id: 1, body: "general", created_at: "2026-01-01" };
  const groups = threads([general], [comment, reply]);
  expect(groups).toEqual([[general], [comment, reply]]);
  expect(lineThreads(groups, anchor)).toEqual([[comment, reply]]);
  for (const change of [{ side: "RIGHT" as const }, { head: "new" }, { path: "other" }, { line: 90 }]) {
    expect(lineThreads(groups, { ...anchor, ...change })).toEqual([]);
  }
  expect(lineThreads(threads([], [reply]), anchor)).toEqual([]);
});

test("check runs and status contexts handle pending, neutral, failed and successful results", async () => {
  expect(
    [
      { status: "IN_PROGRESS" },
      { conclusion: "NEUTRAL" },
      { state: "ERROR" },
      { state: "SUCCESS" },
      { conclusion: "TIMED_OUT" },
    ].map(checkStatus),
  ).toEqual(["Pending", "Skipped", "Failed", "Passed", "Failed"]);
  await rejects(service({ ...pr, headRefOid: "other" }).api.activity(pr), /diff changed/);
});

test("revision and activity queries work without the gh pr view baseRefOid export", async () => {
  const calls: Array<Array<string>> = [];
  const checks = [
    { name: "Build", conclusion: "SUCCESS" },
    { context: "Deploy", state: "PENDING" },
  ];
  const reviews = [{ author: { login: "rory" }, state: "APPROVED", body: "Ready" }];
  let oid = pr.headRefOid;
  const api = github(async (cmd, args) => {
    calls.push(args);
    expect(cmd).toBe("gh");
    if (args[0] === "pr") {
      return { code: 1, stdout: "", stderr: 'Unknown JSON field: "baseRefOid"' };
    }
    if (args[3].includes("/files?")) {
      return result([file]);
    }
    expect(readPull(args)).toBeTrue();
    expect(args[5]).toContain("number url id headRefOid baseRefOid");
    expect(args.slice(6)).toEqual(["-f", "owner=Owner", "-f", "name=Repo", "-F", "number=11"]);
    if (!args[5].includes("reviewDecision")) {
      return snapshotResult(pr);
    }
    return snapshotResult({
      ...pr,
      reviewDecision: "APPROVED",
      reviews: { totalCount: 1, nodes: reviews },
      commits: {
        nodes: [
          {
            commit: {
              oid,
              statusCheckRollup: { state: "FAILURE", contexts: { totalCount: 101, nodes: checks } },
            },
          },
        ],
      },
    });
  }, repo);
  const activity = await api.activity(pr);
  expect(activity).toMatchObject({
    reviews,
    reviewCount: 1,
    reviewDecision: "APPROVED",
    checkCount: 101,
    checkState: "FAILURE",
    statusCheckRollup: checks,
  });
  const clean = { ...pr, mergeable: "MERGEABLE" as const, mergeStateStatus: "CLEAN", state: "OPEN" };
  expect(mergeStatus(clean, activity).label).toBe("Checks failed");
  expect(calls[0][5]).toContain("... on StatusContext");
  expect(calls[0][5]).toContain("... on CheckRun");
  expect(await api.files(pr, 1)).toEqual([file]);
  expect(calls[2][5]).not.toContain("statusCheckRollup");
  expect(calls).toHaveLength(3);
  oid = "different";
  await rejects(api.activity(pr), /diff changed/);
});

function tasks() {
  const pending: Array<Promise<void>> = [];
  const cx: TestHost = {
    notify() {},
    spawn(fn: (c: unknown) => Promise<void>) {
      pending.push(fn(cx));
    },
  };
  return { cx, done: () => Promise.all(pending) };
}

function feed(nodes: Array<unknown>, endCursor: string | null = null) {
  const pageInfo = { hasNextPage: !!endCursor, endCursor };
  return result({ data: { repository: { pullRequests: { nodes, pageInfo } } } });
}

test("revisiting Overview, Changes and a file uses successful reads, while Refresh rechecks everything", async () => {
  const calls: Array<string> = [];
  const { panel } = view({
    exec: async (_program: string, args: Array<string>) => {
      if (readPull(args)) {
        calls.push(args[5].includes("reviews") ? "checks" : "verify");
        return snapshotResult(pr);
      }
      const path = args[3];
      calls.push(path);
      if (path.includes("/files?")) {
        return result([file]);
      }
      if (path.includes("/comments?")) {
        return result([]);
      }
      return result(rest(pr));
    },
  });
  const { cx, done } = tasks();
  panel.session.checkout = new Review(store(), "s", repo);
  const visit = panel.visit;
  const open = async () => {
    panel.open(11, cx);
    await done();
    expect(required(currentPage(panel).pr).number).toBe(11);
    panel.files(required(currentPage(panel).pr), 1, cx);
    await done();
    expect(visiblePage(panel, "files").files).toEqual([file]);
    panel.back(cx);
  };
  await open();
  expect(calls).toHaveLength(6);
  expect(calls.at(-1)).toBe("verify");
  panel.back(cx);
  await open();
  expect(calls).toHaveLength(6);
  pickAction(panel, "Refresh", cx, "refresh");
  await done();
  expect(calls).toHaveLength(10);
  panel.files(required(currentPage(panel).pr), 1, cx);
  await done();
  expect(calls).toHaveLength(12);
  panel.reset(null);
  panel.reset(visit);
  panel.session.checkout = new Review(store(), "s", repo);
  await open();
  expect(calls).toHaveLength(18);
});

test("review cache keys include both revisions, the PR, and the page, and expire without a sliding deadline", async () => {
  const real = Date.now;
  let now = 1000;
  Date.now = () => now;
  try {
    const calls: Array<string> = [];
    const buffer = new ReviewCache();
    const api = buffer.forPage(
      fakeClient({
        files: async (target, page) => {
          calls.push(`${target.number}.${page}`);
          return [file];
        },
        activity: async (target) => {
          calls.push("activity");
          return target;
        },
      }),
      () => true,
    );
    await api.files(pr, 1);
    await api.files(pr, 1);
    await api.files(parent, 1);
    await api.files(pr, 2);
    await api.files({ ...pr, baseRefOid: "another-base" }, 1);
    await api.files({ ...pr, headRefOid: "another-head" }, 1);
    expect(calls).toEqual(["11.1", "10.1", "11.2", "11.1", "11.1"]);
    await api.activity(pr);
    now += 19_999;
    await api.activity(pr);
    expect(calls).toHaveLength(6);
    now++;
    await api.activity(pr);
    await api.activity({ ...pr, updatedAt: "changed" });
    expect(calls).toHaveLength(8);
    buffer.reset();
    await api.files(pr, 1);
    expect(calls).toHaveLength(8);
    now += 280_000;
    await api.files(pr, 1);
    expect(calls).toHaveLength(9);
  } finally {
    Date.now = real;
  }
});

test("failed, abandoned, oversized and evicted responses are never served from the review cache", async () => {
  let current = true;
  const calls: Array<number> = [];
  const api = new ReviewCache().forPage(
    fakeClient({
      files: async (_target, page) => {
        calls.push(page);
        if (calls.length === 1) {
          throw new Error("offline");
        }
        if (calls.length === 2) {
          current = false;
        }
        return [{ ...file, patch: page === 30 ? "x".repeat(3_000_001) : patch }];
      },
    }),
    () => current,
  );
  await rejects(api.files(pr, 1), /offline/);
  await api.files(pr, 1);
  current = true;
  await api.files(pr, 1);
  await api.files(pr, 1);
  expect(calls).toEqual([1, 1, 1]);
  for (let i = 2; i <= 24; i++) {
    await api.files(pr, i);
  }
  await api.files(pr, 1);
  await api.files(pr, 25);
  await api.files(pr, 2);
  await api.files(pr, 30);
  await api.files(pr, 30);
  expect(calls.slice(-5)).toEqual([24, 25, 2, 30, 30]);
});

test("a cached review does not satisfy a write preflight, even within its freshness window", async () => {
  const calls: Array<Array<string>> = [];
  const { panel } = view({
    exec: async (_program: string, args: Array<string>) => {
      calls.push(args);
      if (readPull(args)) {
        return snapshotResult({ ...pr, headRefOid: "changed" });
      }
      return result(rest(pr));
    },
  });
  panel.session.checkout = new Review(store(), "s", repo);
  const raw = panel.client(currentPage(panel));
  const cached = panel.session.cache.forPage(raw, () => true);
  await cached.pull(pr.number);
  await cached.pull(pr.number);
  expect(calls).toHaveLength(1);
  await rejects(
    raw.post(pr, draft, () => {}),
    /diff changed/,
  );
  expect(calls).toHaveLength(2);
  expect(readPull(calls[1])).toBeTrue();
  expect(calls[1].at(-1)).toBe("number=11");
});

test("all open pages include drafts and fork PRs, deduplicate numbers and verify the destination", async () => {
  const calls: Array<Array<string>> = [];
  const first = Array.from({ length: 100 }, (_, i) => ({ ...pull(i + 20, "feature", "main"), state: "OPEN" }));
  const api = github(async (cmd: string, args: Array<string>) => {
    expect(cmd).toBe("gh");
    calls.push(args);
    return calls.length === 1
      ? feed(first, "another")
      : feed([first[99], { ...fork, state: "OPEN", isDraft: true }, { ...parent, state: "CLOSED" }]);
  }, repo);
  const open = await api.openPulls();
  expect(open).toHaveLength(101);
  expect(open.at(-1)).toMatchObject({ number: 13, isDraft: true });
  expect(calls[0].slice(0, 4)).toEqual(["api", "--hostname", "github.com", "graphql"]);
  expect(calls[0][5]).toContain("states: [OPEN]");
  expect(calls[0].slice(-4)).toEqual(["-f", "owner=Owner", "-f", "name=Repo"]);
  expect(calls[1].slice(-2)).toEqual(["-f", "cursor=another"]);
  const wrong = github(async () => feed([{ ...pr, state: "OPEN", url: urlFor("Other/Repo", 11) }]), repo);
  await rejects(wrong.openPulls(), /different PR/);
});

test("a repeated pagination cycle stops even when it spans several cursors", async () => {
  const cursors = ["a", "b", "a"];
  let reads = 0;
  const client = github(async () => feed([], cursors[reads++]), repo);
  await rejects(client.openPulls(), /cursor/);
  expect(reads).toBe(3);
});

test("incomplete GitHub replies cannot authorize further review or merge commands", async () => {
  for (const change of [{ draft: undefined }, { head: { sha: null } }, { stack: { number: 1, position: 0 } }]) {
    const client = github(async () => result({ ...rest(pr), ...change }), repo);
    await rejects(client.pull(pr.number));
  }
  const commands: Array<string> = [];
  const client = github(async (_, args) => {
    commands.push(args[3]);
    return result({ errors: [{ message: "Partial result" }], data: { repository: { pullRequest: pr } } });
  }, repo);
  await rejects(
    client.post(pr, draft, () => {}),
    /could not complete/,
  );
  expect(commands).toEqual(["graphql"]);
});

function listing() {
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
      calls.push(args[3]);
      if (args[3] === "graphql") {
        return host.offline ? { code: 1, stdout: "", stderr: "offline" } : feed(host.open);
      }
      return result(host.details.get(Number(args[3].split("/").at(-1))));
    },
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

test("page movement counts the actual card heights, including from the pinned refresh button", () => {
  const sizes = [38, 68, 122, 122, 158, 158, 38];
  expect(cardStep(sizes, 0, 228, 1)).toBe(3);
  expect(cardStep(sizes, 3, 228, -1)).toBe(-3);
  expect(cardStep(sizes, sizes.length, 250, -1)).toBe(-3);
  expect(cardStep(sizes, 2, 80, 1)).toBe(1);
});

test("long Changes lists page by file height and preserve file identity below the pinned tabs", () => {
  const { panel } = view();
  const { cx } = tasks();
  const files = Array.from({ length: 100 }, (_, i) => ({ ...file, filename: `batch-${i}.ts`, status: "modified" }));
  place(panel, {
    kind: "files",
    files,
    parent: currentPage(panel),
    n: 1,
    selection: new ListSelection(),
    pr: { ...pr, changedFiles: 103 },
    at: 2,
  });
  const page = visiblePage(panel, "files");
  const rows = panel.rows(page);
  page.selection.reconcile(rows, page.at, rowId);
  page.cardSizes = cardSizes(rows);
  expect(page.cardSizes?.slice(0, 4)).toEqual([0, 0, 62, 62]);
  Object.assign(panel, { cards: { viewport_size: () => ({ height: 5 * 62 }) } });
  panel.navigate("page-down", cx);
  expect(rows[page.at].file).toBe(files[5]);
  panel.navigate("page-up", cx);
  expect(page.at).toBe(2);
  panel.navigate("left", cx);
  expect(rows[page.at].tabs).toBeTruthy();
  expect(viewContext(page, rows).row).toBe("tabs");
  panel.navigate("page-down", cx);
  expect(rows[page.at].file).toBe(files[5]);
  expect(viewContext(page, rows)).toEqual({ page: "files", lines: 0, row: "file" });
  expect(viewContext({ ...page, onBack: true }, rows).row).toBe("back");
  panel.navigate("last", cx);
  expect(viewContext(page, rows).row).not.toBe("file");
  panel.navigate("up", cx);
  expect(rows[page.at].file).toBe(files.at(-1));
  const last = files.at(-1);
  files.reverse();
  panel.pick(page, page.at, cx, rows[page.at].id);
  expect(visiblePage(panel, "diff").file).toBe(required(last));
});

test("one list query covers 16 linked open PRs and proposes the two layers above the GitHub tip", async () => {
  const count = 16;
  const stack = { number: 30, size: count - 2, baseRefName: "main" };
  const chain = Array.from({ length: count }, (_, i) => ({
    ...pull(100 + i, `topic-${i}`, i ? `topic-${i - 1}` : "main"),
    ...ready,
    state: "OPEN",
    headRefOid: `commit-${i + 1}`,
    baseRefOid: `commit-${i}`,
    isDraft: false,
    updatedAt: "same",
    stackEntry: i < stack.size ? { position: i + 1, stack } : null,
  }));
  const { host, panel, tick, rows, calls, cx } = listing();
  const tip = required(chain.at(-1));
  const withoutMembership = listing();
  withoutMembership.host.open = chain.map(({ stackEntry, ...card }) => {
    withoutMembership.host.details.set(card.number, {
      ...rest(card),
      draft: false,
      stack: stackEntry && {
        number: stack.number,
        size: stack.size,
        base: { ref: "main" },
        position: stackEntry.position,
      },
    });
    return card;
  });
  withoutMembership.host.branch = tip.headRefName;
  await withoutMembership.tick();
  expect(withoutMembership.calls).toHaveLength(count + 1);
  expect(withoutMembership.rows()[1].banner).toMatchObject({ number: 30, size: count, proposed: 2 });

  host.open = chain.slice().reverse();
  host.branch = tip.headRefName;
  await tick();
  expect(calls).toEqual(["graphql"]);
  expect(rows()[1].banner).toMatchObject({ number: 30, base: "main", size: count, proposed: 2 });
  expect(rows().filter((r: { pr?: unknown }) => r.pr)).toHaveLength(count);
  expect(cardSizes(rows().slice(0, -1))?.slice(0, 3)).toEqual([38, 68, 122]);
  expect(cardSizes(rows().slice(0, 4))).toBeUndefined();
  expect(panel.session.pulls[0].stack).toBeNull();
  expect(panel.session.pulls.at(-1)?.stack).toMatchObject({ number: 30, position: 1, size: count - 2 });
  expect(panel.session.pulls[0]).not.toHaveProperty("stackEntry");

  // An addition changes membership while leaving the refs and updatedAt
  // untouched. The previous map must never replace a new list response.
  stack.size = count;
  host.open = chain.map((pr, i) => ({ ...pr, stackEntry: { stack, position: i + 1 } }));
  currentPage(panel).nextRefresh = 0;
  await tick();
  expect(calls).toEqual(["graphql", "graphql"]);
  expect(rows()[1].banner).toMatchObject({ number: 30, size: count, proposed: 0 });

  // Even a just-loaded summary isn't a full detail response.
  host.details.set(tip.number, {
    ...rest(tip),
    body: "Fresh description",
    draft: false,
    stack: { number: 30, size: count, position: count, base: { ref: "main" } },
  });
  panel.open(tip.number, cx);
  await tick();
  expect(required(currentPage(panel).pr).body).toBe("Fresh description");
  expect(calls[2]).toBe("repos/Owner/Repo/pulls/115");
});

test("incomplete membership falls back to one REST detail, and post-write refresh checks linked PRs", async () => {
  const { host, panel, calls, tick, cx } = listing();
  const card = {
    ...pr,
    state: "OPEN",
    stackEntry: { position: 0, stack: { number: 17, size: 2, baseRefName: "main" } },
  };
  host.labels = { "herdr.pr.11": pr.url };
  host.open = [card];
  await tick();
  expect(calls).toEqual(["graphql", "repos/Owner/Repo/pulls/11"]);
  host.open = [{ ...card, stackEntry: null }];
  panel.refresh(cx, false, "Created GitHub stack #17.");
  await tick();
  expect(calls.slice(2)).toEqual(["graphql", "repos/Owner/Repo/pulls/11"]);
});

test("only an unsupported stack field falls back to the older query throughout pagination", async () => {
  const calls: Array<string> = [];
  const client = github(async (_cmd: string, args: Array<string>) => {
    calls.push(args[5]);
    if (calls.length === 1) {
      return { code: 1, stdout: "", stderr: "gh: Field 'stackEntry' doesn't exist on type 'PullRequest'" };
    }
    return calls.length === 2 ? feed([{ ...pr, state: "OPEN" }], "next") : feed([{ ...fork, state: "OPEN" }]);
  }, repo);
  const rows = await client.openPulls();
  expect(rows).toHaveLength(2);
  expect(rows[0].stack).toBeUndefined();
  expect(calls[0]).toContain("stackEntry { position stack { number size baseRefName } }");
  expect(calls[1]).not.toContain("stackEntry");
  expect(calls[2]).toBe(calls[1]);
  let requests = 0;
  const limited = github(async () => {
    requests++;
    return { code: 1, stdout: "", stderr: "rate limited" };
  }, repo);
  await rejects(limited.openPulls(), /rate limited/);
  expect(requests).toBe(1);
});

test("the visible list auto-loads, imports late reports, folds the session and refreshes without duplicates", async () => {
  const { panel, host, calls, tick, rows, ids, cx } = listing();
  await tick();
  expect(calls).toEqual(["graphql"]);
  expect(ids()).toEqual(["repository", "pr:11", "pr:13", "action:Link a pull request", "refresh"]);
  expect(rows()[2].pr?.isDraft).toBeTrue();
  expect(rows().at(-1)?.title).toBe("");
  host.labels = { "herdr.pr.11": pr.url };
  await tick();
  expect(calls).toEqual(["graphql", "graphql", "repos/Owner/Repo/pulls/11"]);
  expect(ids().slice(0, 4)).toEqual(["session", "pr:11", "repository", "pr:13"]);
  const page = currentPage(panel);
  page.at = page.selection.reconcile(rows(), 0, rowId);
  panel.navigate("pick", cx);
  expect(ids().slice(0, 3)).toEqual(["session", "repository", "pr:13"]);
  panel.navigate("last", cx);
  panel.navigate("pick", cx);
  await tick();
  expect(calls.filter((name) => name === "graphql")).toHaveLength(3);
  expect(rows()[0].collapsed).toBeTrue();
  panel.pick(currentPage(panel), 0, cx, "session");
  expect(ids().slice(0, 4)).toEqual(["session", "pr:11", "repository", "pr:13"]);
  await tick();
  expect(calls.filter((name) => name === "graphql")).toHaveLength(3);
  host.active = false;
  await tick();
  expect(panel.page).toBeNull();
  expect(calls.filter((name) => name === "graphql")).toHaveLength(3);
});

test("repository folding survives a late session link without hiding either header or the actions", async () => {
  const { panel, host, tick, rows, ids, cx } = listing();
  await tick();
  const select = () => currentPage(panel).selection.reconcile(rows(), 0, rowId);
  select();
  panel.navigate("pick", cx);
  expect(ids()).toEqual(["repository", "action:Link a pull request", "refresh"]);
  host.labels = { "herdr.pr.11": pr.url };
  await tick();
  expect(rows()[2]).toMatchObject({ heading: "Other open PRs", tag: "1", collapsed: true });
  select();
  panel.pick(currentPage(panel), 0, cx, "session");
  expect(ids()).toEqual(["session", "repository", "action:Link a pull request", "refresh"]);
  panel.pick(currentPage(panel), 2, cx, "repository");
  expect(ids().slice(0, 3)).toEqual(["session", "repository", "pr:13"]);
});

test("returning to one checkout reuses the list until its original deadline and always rediscovers origin", async () => {
  const { host, panel, tick, ids, calls, cx } = listing();
  await tick();
  const visit = panel.visit;
  const deadline = currentPage(panel).nextRefresh;
  const reopen = async () => {
    panel.reset(null);
    panel.reset(visit);
    await tick();
  };
  await reopen();
  expect(currentPage(panel).recent).toBeTrue();
  expect(currentPage(panel).nextRefresh).toBe(deadline);
  expect(calls).toEqual(["graphql"]);
  panel.refresh(cx);
  await tick();
  expect(calls).toEqual(["graphql", "graphql"]);
  host.branch = "changed";
  await reopen();
  expect(calls).toHaveLength(3);
  host.status = "working";
  await reopen();
  expect(calls).toHaveLength(4);
  host.labels = { "herdr.pr.11": pr.url };
  await reopen();
  expect(calls.at(-1)).toBe("repos/Owner/Repo/pulls/11");
  expect(ids()).toContain("session");
  host.origin = "https://github.com/New/Checkout.git";
  host.open = [];
  await reopen();
  expect(calls.at(-1)).toBe("graphql");
  expect(panel.session.review.repo).toBe("New/Checkout");
  expect(ids()).not.toContain("session");
  expect(ids()).not.toContain("pr:11");
});

test("a stale list is labeled when offline and a failed update is never cached as fresh", async () => {
  const real = Date.now;
  let now = 0;
  Date.now = () => now;
  try {
    const { host, panel, tick, ids, calls } = listing();
    await tick();
    const visit = panel.visit;
    host.offline = true;
    now += 30_000;
    panel.reset(visit);
    await tick();
    expect(currentPage(panel).note).toContain("previous results");
    expect(ids()).toContain("pr:11");
    expect(currentPage(panel).recent).toBeUndefined();
    host.offline = false;
    host.open = [];
    panel.reset(visit);
    await tick();
    expect(calls).toHaveLength(3);
    expect(ids()).not.toContain("pr:11");
    expect(currentPage(panel).note).toBeUndefined();
  } finally {
    Date.now = real;
  }
});

test("automatic refresh compares both SHAs and limits the lifetime of stack and closed metadata", async () => {
  const real = Date.now;
  let now = 10;
  Date.now = () => now;
  try {
    const { host, panel, tick, calls } = listing();
    const card = {
      ...pr,
      updatedAt: "same",
      state: "OPEN",
      isDraft: false,
      mergeable: "MERGEABLE",
      mergeStateStatus: "CLEAN",
    };
    const setCard = () => {
      host.open = [{ ...card }];
      host.details.set(11, { ...rest(card), draft: false, updated_at: card.updatedAt });
    };
    const detailCount = () => calls.filter((name) => name.endsWith("/pulls/11")).length;
    const poll = async (delta = 30_000) => {
      now += delta;
      await tick();
    };
    host.labels = { "herdr.pr.11": pr.url };
    setCard();
    await tick();
    await poll();
    expect(detailCount()).toBe(1);
    card.baseRefOid = "moved-base";
    setCard();
    await poll();
    expect(detailCount()).toBe(2);
    card.headRefOid = "moved-head";
    setCard();
    await poll();
    expect(detailCount()).toBe(3);
    expect(panel.session.pulls[0].headRefOid).toBe("moved-head");
    await poll(90_000);
    expect(detailCount()).toBe(4);
    host.open = [];
    host.details.set(11, { ...rest(card), state: "closed" });
    await poll();
    await poll();
    expect(detailCount()).toBe(5);
    await poll(300_000);
    expect(detailCount()).toBe(6);
  } finally {
    Date.now = real;
  }
});

test("plain gh branch chains survive closing and merging, while explicit unlinks and forks stay out", async () => {
  const { panel, host, tick, rows, ids } = listing();
  host.branch = "lint/rust-conditional-names";
  const base = { ...pull(250, "small-refactors", "naming/contract-clarity"), state: "OPEN" };
  const tip = { ...pull(252, host.branch, "small-refactors"), state: "OPEN", baseRefOid: base.headRefOid };
  const other = { ...pull(251, host.branch, "main", "Fork/repo"), state: "OPEN" };
  host.open = [other, base];
  host.details.set(250, rest(base));
  host.details.set(252, rest(tip));
  await tick();
  expect(ids()).not.toContain("session");
  host.status = "working";
  await tick();
  host.open = [tip, other, base];
  host.status = "done";
  await tick();
  expect(ids().slice(0, 6)).toEqual([
    "session",
    expect.stringContaining("stack:"),
    "pr:252",
    "pr:250",
    "repository",
    "pr:251",
  ]);
  host.open = [other];
  host.branch = "main";
  host.details.set(250, { ...rest(base), state: "closed", merged: true });
  host.details.set(252, { ...rest(tip), state: "closed" });
  currentPage(panel).nextRefresh = 0;
  await tick();
  expect(rows().slice(1, 3)).toMatchObject([{ pr: { state: "MERGED" } }, { pr: { state: "CLOSED" } }]);
  panel.session.review.update(252, (entry) => {
    entry.reason = "Hidden";
  });
  host.branch = tip.headRefName;
  host.open = [other, tip];
  currentPage(panel).nextRefresh = 0;
  await tick();
  expect(ids().slice(0, 5)).toEqual(["session", "pr:250", "repository", "pr:251", "pr:252"]);
});

test("a repository card can be linked directly from Overview without losing a draft", async () => {
  const { panel, tick, cx, ids } = listing();
  await tick();
  const list = currentPage(panel);
  panel.session.review.save(pr.number, draft);
  panel.show({ kind: "detail", parent: list, pr }, cx);
  const detail = visiblePage(panel, "detail");
  const rows = panel.rows(detail);
  const at = rows.findIndex((r) => r.title === "Link to session");
  detail.selection.reconcile(rows, at, rowId);
  panel.pick(detail, at, cx);
  expect(currentPage(panel)).toBe(list);
  expect(ids().slice(0, 4)).toEqual(["session", "pr:11", "repository", "pr:13"]);
  expect(panel.session.review.drafts(11)).toEqual([draft]);
});

test("a failed repository read keeps linked history available and a later poll recovers", async () => {
  const { host, panel, rows, tick } = listing();
  host.labels = { "herdr.pr.11": pr.url };
  host.offline = true;
  await tick();
  expect(currentPage(panel).note).toContain("offline");
  expect(rows()[1].pr?.number).toBe(11);
  host.offline = false;
  currentPage(panel).nextRefresh = 0;
  await tick();
  expect(currentPage(panel).note).toBeUndefined();
  expect(rows()[3].pr?.number).toBe(13);
});

test("explicit linking verifies the response before restoring hidden drafts, and retires a hidden owner", async () => {
  for (const mode of ["success", "wrong", "hidden"]) {
    const { panel, switchSession } = view({ exec: async () => result(rest(mode === "wrong" ? parent : pr)) });
    const reviewStore = new Review(store(), "s", repo);
    panel.session.checkout = reviewStore;
    reviewStore.save(11, draft);
    reviewStore.update(11, (entry) => {
      entry.reason = "Hidden";
    });
    const { cx, done } = tasks();
    place(panel, { kind: "list" });
    panel.show({ kind: "link", parent: visiblePage(panel, "list") }, cx);
    expect(panel.rows(currentPage(panel)).at(-1)?.title).toBe("Relink #11");
    panel.link(visiblePage(panel, "link"), cx, "#11");
    if (mode === "hidden") {
      switchSession();
    }
    await done();
    expect(reviewStore.rows([]).map((r) => r.number)).toEqual(mode === "success" ? [11] : []);
    expect(reviewStore.drafts(11)).toEqual([draft]);
    if (mode === "success") {
      expect(currentPage(panel).kind).toBe("list");
    }
  }
});

test("links are immediately available and a round trip retires the remaining detail lookups", async () => {
  const db = store();
  new Review(db, "s", repo).associate([10, 11]);
  const pending = Promise.withResolvers<ReturnType<typeof result>>();
  const started = Promise.withResolvers<void>();
  const calls: Array<string> = [];
  const { panel } = view({
    spaces: () => [{ active: true, id: "s", tabs: [{ id: "tab" }] }],
    terminals: () => [],
    localStorage: db,
    exec: async (cmd: string, args: Array<string>) => {
      if (cmd === "git") {
        return { code: 0, stdout: "git@github.com:Owner/Repo.git" };
      }
      calls.push(args[3]);
      started.resolve();
      return pending.promise;
    },
  });
  const { cx, done } = tasks();
  panel.refresh(cx);
  await started.promise;
  const list = visiblePage(panel, "list");
  expect(
    panel
      .rows(list)
      .map((r) => r.id)
      .slice(1, 3),
  ).toEqual(["pr:10", "pr:11"]);
  panel.show({ kind: "link", parent: list }, cx);
  panel.back(cx);
  pending.resolve(feed([], "next"));
  await done();
  expect(calls).toEqual(["graphql"]);
  expect(panel.session.pulls).toEqual([]);
});

test("tab motions never launch helpers and Back keeps priority over a pending activation", () => {
  const { panel } = view();
  const list = currentPage(panel);
  const page = preparePage({ kind: "detail", pr, parent: list, at: 1, selection: new ListSelection() });
  panel.page = page;
  panel.session.pulls = [pr];
  panel.session.checkout = new Review(store(), "s", repo);
  const cx = { notify() {} };
  const calls: Array<number> = [];
  panel.files = (_pr: object, n: number) => calls.push(n);
  page.selection.reconcile(panel.rows(page), 1, rowId);
  for (const key of ["last", "page-up", "page-down", "left", "right", "first"]) {
    panel.navigate(key, cx);
  }
  expect(calls).toEqual([]);
  panel.navigate("pick", cx);
  expect(currentPage(panel)).toBe(list);
  panel.page = page;
  for (const key of ["down", "right", "pick"]) {
    panel.navigate(key, cx);
  }
  expect(calls).toEqual([1]);
});

test("virtual diff page motions use the viewport, clamp, and leave the header reachable", () => {
  const { panel } = view();
  const cx = { notify() {} };
  const files = preparePage({ kind: "files", pr, files: [file], parent: currentPage(panel), n: 1 });
  const page = place(panel, {
    kind: "diff",
    pr,
    file,
    ...patchView(pr, file, []),
    pan: 0,
    at: 5,
    parent: files,
    rows: Array.from({ length: 10 }, () => ({ text: "line" })),
    onBack: false,
  });
  Object.assign(panel, { lines: { viewport_size: () => ({ height: 72 }), offset: () => ({ y: 0 }) } });

  for (const [key, index] of [
    ["page-down", 8],
    ["page-down", 9],
    ["down", 9],
    ["page-up", 6],
    ["page-up", 3],
    ["page-up", 0],
  ] as const) {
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
  expect(currentPage(panel)).toBe(page.parent);
});

test("Overview keeps G then Enter on refresh even with local drafts", () => {
  const { panel } = view();
  const cx = { notify() {} };
  const page = preparePage({ kind: "detail", pr, parent: currentPage(panel), at: 1, selection: new ListSelection() });
  panel.page = page;
  panel.session.checkout = new Review(store(), "s", repo);
  panel.session.review.associate([pr.number]);
  panel.session.review.save(pr.number, draft);
  const seen: Array<number> = [];
  panel.open = (number: number) => seen.push(number);
  page.selection.reconcile(panel.rows(page), page.at, rowId);
  panel.navigate("last", cx);
  panel.navigate("pick", cx);
  expect(seen).toEqual([pr.number]);
  expect(panel.session.review.rows([])[0].reason).toBe("Reported");
});

test("a large deleted line reserves both line-number gutters without counting patch metadata", () => {
  const { panel } = view();
  panel.page = preparePage({ kind: "files", parent: currentPage(panel), files: [], n: 1, pr });
  panel.diff(
    visiblePage(panel, "files"),
    { ...file, filename: "long.txt", patch: "@@ -100000,1 +1,0 @@\n-old" },
    { notify() {} },
  );
  expect(visiblePage(panel, "diff").digits).toBe(6);
  expect(visiblePage(panel, "diff").rows[1].oldLine).toBe(100_000);
  expect(visiblePage(panel, "diff").rows[1].newLine).toBeNull();
});

const ready = { mergeable: "MERGEABLE", mergeStateStatus: "CLEAN" } as const;
const foundation = { ...parent, ...ready, state: "OPEN", headRefOid: "a" };
const middle = { ...pr, ...ready, state: "OPEN", baseRefOid: "a", headRefOid: "b" };
const top = { ...child, state: "OPEN", baseRefOid: "b", isDraft: true };
const stackMembers = [middle, top, foundation];

test("a suggestion follows branch targets from top to trunk, independent of fetch or PR number order", () => {
  const chain = [{ ...top, number: 8 }, foundation, middle];
  const stacks = sessionStacks(chain, repo.toLowerCase());
  expect(stacks.size).toBe(3);
  const stack = required(stacks.get(10));
  expect(stack).toBe(required(stacks.get(8)));
  expect(stack.number).toBeNull();
  expect(stack.base).toBe("master");
  expect(stack.layers.map((l) => [l.pr.number, l.position])).toEqual([
    [8, 3],
    [11, 2],
    [10, 1],
  ]);
  expect(stack.layers).toMatchObject([
    { above: false, below: true },
    { above: true, below: true },
    { above: true, below: false },
  ]);
  expect(sessionStacks(chain.reverse(), repo).get(11)?.key).toBe(stack.key);
});

test("no stack suggestion for siblings, forks, cycles, stale refs, competing parents, or closed layers", () => {
  for (const list of [
    [foundation, { ...middle, baseRefName: "master" }],
    [foundation, { ...middle, headRepository: fork.headRepository }],
    [foundation, { ...middle, headRepository: null }],
    [foundation, { ...middle, baseRefOid: "stale" }],
    [foundation, { ...middle, state: "MERGED" }],
    [foundation, { ...middle, state: "CLOSED" }],
    [foundation, { ...middle, baseRefName: "PARENT" }],
    [{ ...foundation, baseRefName: "topic", baseRefOid: "b" }, middle],
    [foundation, middle, { ...middle, number: 55, headRefName: "sibling" }],
    [foundation, middle, { ...foundation, number: 55, baseRefName: "release" }],
  ]) {
    expect(sessionStacks(list, repo).size).toBe(0);
  }
});

test("actual stack positions survive partial session visibility and cannot be folded into another suggestion", () => {
  const stack = { number: 31, size: 4, base: { ref: "release" } };
  const known = { ...middle, stack: { ...stack, position: 2 } };
  const fourth = { ...top, stack: { ...stack, position: 4 } };
  const map = sessionStacks([known, foundation, fourth], repo);
  expect(map.has(10)).toBe(false);
  expect(map.get(11)).toMatchObject({ number: 31, size: 4, base: "release" });
  expect(map.get(11)?.layers.map((l: { position: number }) => l.position)).toEqual([4, 2]);
  expect(map.get(11)?.layers).toMatchObject([
    { above: false, below: false },
    { above: false, below: false },
  ]);
  expect(sessionStacks([known, { ...fourth, stack: known.stack }], repo).size).toBe(0);
  expect(sessionStacks([known, { ...fourth, stack: { ...fourth.stack, size: 6 } }], repo).size).toBe(0);
  expect(sessionStacks([{ ...known, stack: { ...known.stack, position: 0 } }, foundation], repo).size).toBe(0);
});

test("GitHub can retain a merged base layer after its branch disappears", () => {
  const stack = { number: 7, size: 2, base: { ref: "master" } };
  const lower = { ...foundation, state: "MERGED", headRepository: null, stack: { ...stack, position: 1 } };
  const upper = { ...middle, stack: { ...stack, position: 2 } };
  const map = sessionStacks([lower, upper], repo);
  expect(map.get(10)).toBe(map.get(11));
  expect(map.get(10)?.layers).toMatchObject([
    { position: 2, below: true, pr: { state: "OPEN" } },
    { position: 1, above: true, pr: { state: "MERGED" } },
  ]);
  const remaining = { ...lower, stack: { ...lower.stack, size: 1 } };
  expect(sessionStacks([remaining], repo).get(10)?.size).toBe(1);
});

test("individual REST reads preserve draft, merge, origin and revision metadata including native stack position", async () => {
  const stack = { number: 23, size: 3, base: { ref: "main" }, position: 2 };
  const data = {
    ...rest(pr),
    stack,
    draft: true,
    user: { login: "maya" },
    changed_files: 4,
    additions: 19,
    deletions: 5,
  };
  const read = (response: object) => github(async () => result(response), repo).pull(pr.number);
  expect(await read(data)).toMatchObject({
    ...pr,
    stack,
    isDraft: true,
    state: "OPEN",
    author: data.user,
    changedFiles: 4,
    additions: 19,
    deletions: 5,
  });
  expect((await read({ ...data, state: "closed", merged: true })).state).toBe("MERGED");
  expect((await read({ ...data, state: "closed", merged: false })).state).toBe("CLOSED");
  await rejects(read({ ...data, html_url: parent.url }), /different PR/);
  await rejects(read({ ...data, html_url: null }), /different PR/);
  const calls: Array<string> = [];
  const api = github(async (cmd: string) => {
    calls.push(cmd);
    return result(data);
  }, repo);
  for (const n of [0, -1, 1.5, "11/comments"]) {
    await rejects(api.pull(n), /Invalid PR number/);
  }
  expect(calls).toEqual([]);
});

test("preview is local, follows keyboard selection through regrouping and rejects a stale stack click", () => {
  const { panel, actions } = view();
  const cx = { notify() {} };
  const page = place(panel, { kind: "list" });
  panel.session.checkout = new Review(store(), "s", repo);
  panel.session.review.associate([10, 11]);
  panel.session.pulls = stackMembers;

  const id = rowId;
  const before = panel.rows(page);
  expect(before.map(id)).toEqual([
    "session",
    expect.stringContaining("stack:"),
    "pr:11",
    "pr:10",
    "repository",
    "pr:12",
    "action:Link a pull request",
    "refresh",
  ]);
  page.at = page.selection.reconcile(before, 2, id);
  panel.session.review.associate([12]);
  page.at = page.selection.reconcile(panel.rows(page), page.at, id);
  expect(page.at).toBe(3);
  panel.pick(page, 1, cx, before[1].id);
  expect(currentPage(panel)).toBe(page);
  panel.navigate("first", cx);
  panel.navigate("down", cx);
  panel.navigate("pick", cx);
  expect(currentPage(panel).kind).toBe("stack");
  const map = visiblePage(panel, "stack");
  const layers = panel.rows(map);
  expect(layers.flatMap((r) => (r.pr ? [r.pr.number] : []))).toEqual([12, 11, 10]);
  map.at = map.selection.reconcile(layers, 1, id);
  panel.session.review.update(12, (e) => {
    e.reason = "Hidden";
  });
  panel.navigate("pick", cx);
  expect(currentPage(panel)).toBe(map);
  expect(panel.rows(map)[0].text).toContain("changed");
  panel.navigate("cancel", cx);
  expect(currentPage(panel)).toBe(page);
  expect(actions).toEqual([]);
});

test("a stack preview from Overview starts on the current layer and Back preserves the original tab", () => {
  const { panel } = view();
  panel.session.checkout = new Review(store(), "s", repo);
  panel.session.review.associate([10, 11, 12]);
  panel.session.pulls = stackMembers;
  const cx = { notify() {} };
  const detail = preparePage({
    kind: "detail",
    pr: middle,
    parent: currentPage(panel),
    selection: new ListSelection(),
    at: 1,
    tab: 0,
  });
  panel.page = detail;
  const rows = panel.rows(detail);
  expect(rows[2]).toMatchObject({ title: "Preview stack", tag: "2 of 3" });
  detail.selection.reconcile(rows, 1, rowId);
  panel.navigate("down", cx);
  panel.navigate("pick", cx);
  expect(currentPage(panel).kind).toBe("stack");
  expect(panel.rows(currentPage(panel))[currentPage(panel).at]).toMatchObject({ current: true, position: 2 });
  panel.navigate("first", cx);
  panel.navigate("pick", cx);
  expect(currentPage(panel)).toBe(detail);
  expect(detail.tab).toBe(0);
});

test("a partial GitHub stack keeps the real layer number and hides unlinked PRs, even at the base", () => {
  const { panel, actions } = view();
  const cx = { notify() {} };
  const page = place(panel, { kind: "list" });

  panel.session.checkout = new Review(store(), "s", repo);
  panel.session.review.associate([11]);
  panel.session.pulls = stackMembers.map((pr) => ({
    ...pr,
    stack: { number: 31, position: pr.number - 9, size: 3, base: { ref: "master" } },
  }));
  const rows = panel.rows(page);
  expect(rows[1]).toMatchObject({ title: "View stack", tag: "1 of 3 loaded" });
  expect(rows[2]).toMatchObject({ number: 11, position: 2, above: false, below: false });
  page.at = page.selection.reconcile(rows, 1, rowId);
  panel.navigate("pick", cx);
  expect(currentPage(panel).title).toBe("Stack #31");
  const map = panel.rows(currentPage(panel));
  expect(map[0]).toMatchObject({ heading: "GitHub stack", tag: "1 of 3 loaded" });
  expect(map[1]).toMatchObject({ position: 2, above: false, below: false, pr: { number: 11 } });
  expect(map[2]).toMatchObject({ trunk: "master", above: false });
  expect(map[3].text).toContain("this session");
  expect(actions).toEqual([]);
});

test("unlinking from a nested preview retires the old map and preserves the local draft", () => {
  const { panel } = view();
  const list = place(panel, { kind: "list" });

  panel.session.checkout = new Review(store(), "s", repo);
  panel.session.review.associate([10, 11, 12]);
  panel.session.review.save(11, draft);
  panel.session.pulls = stackMembers;
  const original = preparePage({ kind: "detail", pr: middle, parent: list });
  const page = place(panel, {
    kind: "detail",
    pr: middle,
    parent: preparePage({ kind: "stack", member: middle.number, key: "stack", parent: original }),
  });

  const rows = panel.rows(page);
  const index = rows.findIndex((r) => r.title === "Unlink from session");
  page.selection.reconcile(rows, index, rowId);
  panel.pick(page, index, { notify() {} });
  expect(currentPage(panel)).toBe(list);
  const ids = panel.rows(list).map((r) => r.id);
  expect(ids.slice(0, 5)).toEqual(["session", "pr:10", "pr:12", "repository", "pr:11"]);
  expect(panel.session.review.drafts(11)).toEqual([draft]);
});

const repository = {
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
function queueResponse(enabled: boolean) {
  return { data: { repository: { nameWithOwner: repo, mergeQueue: enabled ? { id: "queue" } : null } } };
}

function actionPanel(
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
    page.at = page.selection.reconcile(rows, at, rowId);
    panel.navigate("pick", cx);
  }
  return { calls, policyCalls, queueCalls, panel, switchSession, cx, done, pick, refreshed: () => refreshed };
}

function selectedPulls(response: (args: Array<string>, number: number, card: ReturnType<typeof pull>) => object) {
  const cards = [10, 11, 12].map((n) => ({
    ...pull(n, `feature-${n}`, "master"),
    headRefOid: `head-${n}`,
    state: "OPEN",
    isDraft: false,
  }));
  const fixture = actionPanel((args) => {
    const number = Number(args[3].split("/")[4]);
    return response(args, number, cards.find((card) => card.number === number)!);
  });
  const { panel, cx } = fixture;
  panel.session.pulls = cards;
  const list = visiblePage(panel, "list");
  const rows = panel.rows(list);
  list.at = list.selection.reconcile(rows, 0, (row) => row.id ?? `text:${row.text}`);
  const key = (key: string) => panel.navigate(key, cx);
  key("visual");
  key("last");
  expect(viewContext(list)).toEqual({ page: "list", lines: 0, pulls: 3 });
  return { ...fixture, key, list };
}

test("PR range skips cards, confirms a method, merges serially and accepts only our new base", async () => {
  let base = "abcdef012";
  const progress: Array<string> = [];
  const { panel, key, list, pick, done, calls, cx, refreshed } = selectedPulls((args, number, card) => {
    if (!args.includes("PUT")) {
      return { ...rest({ ...card, baseRefOid: base }), draft: false };
    }
    progress.push(required(currentPage(panel).note));
    expect(args).toContain(`sha=head-${number}`);
    expect(args).toContain("merge_method=squash");
    base = `merged-${number}`;
    return { merged: true, sha: base };
  });
  key("up");
  key("skip");
  key("down");
  expect(viewContext(list).pulls).toBe(2);
  key("merge-options");
  await done();
  expect(calls).toHaveLength(2);
  pick("Squash and merge…");
  expect(panel.rows(currentPage(panel))[0].title).toBe("Cancel");
  expect(calls.every((args) => !args.includes("PUT"))).toBeTrue();
  pick("Merge 2 PRs");
  panel.submitBatch(visiblePage(panel, "batch"), cx);
  await done();
  expect(progress).toEqual(["Merging #10 · 1 / 2", "Merging #12 · 2 / 2"]);
  expect(visiblePage(panel, "batch").result).toBe("Merged 2 of 2 PRs.");
  expect(panel.rows(currentPage(panel)).filter((row) => row.text?.startsWith("✓"))).toHaveLength(2);
  key("cancel");
  expect(refreshed()).toBe("Merged 2 of 2 PRs.");
});

test("PR range cancels on reorder, empty ranges and Escape never act on the card underneath", () => {
  const { panel, list, key, calls } = selectedPulls(() => ({}));
  key("cancel");
  expect(list.range).toBeUndefined();
  key("visual");
  key("skip");
  key("close-selection");
  expect(viewContext(list).pulls).toBe(0);
  key("first");
  panel.session.review.update(10, (item) => {
    item.reason = "Hidden";
  });
  key("merge-options");
  expect(list.range).toBeUndefined();
  expect(calls).toHaveLength(0);
  expect(currentPage(panel)).toBe(list);
});

test("closing PRs requires confirmation, preserves drafts and stops at the first changed head", async () => {
  const closed: Array<number> = [];
  const { panel, key, pick, done } = selectedPulls((args, number, card) => {
    if (!args.includes("PATCH")) {
      return { ...rest(closed.length ? { ...card, headRefOid: "moved" } : card), draft: false };
    }
    expect(args).toContain("state=closed");
    closed.push(number);
    return { number, state: "closed", merged: false };
  });
  panel.session.review.save(10, draft);
  key("close-list");
  await done();
  expect(closed).toEqual([]);
  pick("Close 3 PRs");
  await done();
  expect(closed).toEqual([10]);
  expect(visiblePage(panel, "batch").result).toContain("Closed 1 of 3. Stopped at #11");
  expect(panel.session.review.drafts(10)).toEqual([draft]);
  expect(panel.rows(currentPage(panel)).at(-1)?.text).toStartWith("Not attempted · #12");
});

test("batch preflight rejects conflicts and native stacks; later base changes and hidden visits stop writes", async () => {
  for (const reason of ["dirty", "stack", "base", "hidden"]) {
    let writes = 0;
    const { panel, key, pick, done, switchSession } = selectedPulls((args, number, card) => {
      if (args.includes("PUT")) {
        writes++;
        if (reason === "hidden") {
          switchSession();
        }
        return { merged: true, sha: "expected" };
      }
      const snapshot = { ...rest({ ...card, baseRefOid: writes ? "unrelated" : card.baseRefOid }), draft: false };
      if (number === 12 && reason === "dirty") {
        return { ...snapshot, mergeable: false, mergeable_state: "dirty" };
      }
      return number === 12 && reason === "stack" ? { ...snapshot, stack: baseStack } : snapshot;
    });
    key("merge-options");
    await done();
    if (reason === "dirty" || reason === "stack") {
      expect(currentPage(panel).error).toContain("#12");
      expect(writes).toBe(0);
      continue;
    }
    pick("Squash and merge…");
    pick("Merge 3 PRs");
    await done();
    expect(writes).toBe(1);
    expect(visiblePage(panel, "batch").result).toContain("Merged 1 of 3");
  }
});

test("Merge loads the branch queue and repository settings on demand, then filters disallowed methods", async () => {
  for (const [changes, queued, titles] of [
    [{ allow_merge_commit: false, allow_rebase_merge: false }, false, ["Squash and merge…"]],
    [{ allow_squash_merge: false }, false, ["Create a merge commit…", "Rebase and merge…"]],
    [{ permissions: { push: false } }, true, []],
    [{ archived: true }, false, []],
    [{}, true, ["Add to merge queue…"]],
    [{ allow_merge_commit: false, allow_rebase_merge: false, allow_squash_merge: false }, false, []],
  ] as const) {
    const { panel, pick, done, calls, policyCalls, queueCalls } = actionPanel(
      () => {
        throw Error("unexpected PR request");
      },
      () => ({ ...repository, ...changes }),
      () => queueResponse(queued),
    );
    place(panel, { kind: "detail", pr: middle });
    panel.rows(currentPage(panel));
    expect(policyCalls).toHaveLength(0);
    expect(queueCalls).toHaveLength(0);
    pick("Merge pull request…");
    expect(panel.rows(currentPage(panel))).toEqual([]);
    await done();
    expect(policyCalls.map((args) => args.slice(3))).toEqual([
      [`repos/${repo}`, "-H", "X-GitHub-Api-Version: 2026-03-10"],
    ]);
    expect(queueCalls[0].slice(-6)).toEqual(["-f", "owner=Owner", "-f", "name=Repo", "-f", "branch=parent"]);
    expect(
      panel
        .rows(currentPage(panel))
        .filter((row) => row.action)
        .map((row) => row.title),
    ).toEqual(["Cancel", ...titles]);
    pick("Cancel");
    expect(calls).toHaveLength(0);
  }
});

test("unknown queue status is explicit and a different or incomplete repository cannot open merge options", async () => {
  for (const bad of [null, { id: 0 }, { default_branch: "" }, { full_name: "Someone/Else" }]) {
    const { panel, pick, done } = actionPanel(
      () => ({}),
      () => (bad ? { ...repository, ...bad } : repository),
      () => {
        throw Error("access denied");
      },
    );
    place(panel, { kind: "detail", pr: middle });
    pick("Merge pull request…");
    await done();
    const rows = panel.rows(currentPage(panel));
    if (bad) {
      expect(currentPage(panel).error).toContain("Cannot verify repository settings");
      expect(rows.map((row) => row.title)).toEqual(["Go back"]);
    } else {
      expect(rows.some((row) => row.text?.includes("queue status unavailable"))).toBeTrue();
      expect(rows.some((row) => row.title === "Add to merge queue…")).toBeFalse();
      expect(rows.some((row) => row.title === "Squash and merge…")).toBeTrue();
    }
  }
});

test("even admins can only choose merge methods, not change repository settings", async () => {
  const { panel, pick, done, calls, policyCalls } = actionPanel(
    () => ({}),
    () => ({ ...repository, permissions: { admin: true, push: true }, delete_branch_on_merge: true }),
  );
  place(panel, { kind: "detail", pr: middle });
  pick("Merge pull request…");
  await done();
  const rows = () =>
    panel
      .rows(currentPage(panel))
      .map((row) => row.title ?? row.text)
      .join(" ");
  expect(rows()).not.toMatch(/cleanup|delete|remote branches/i);
  pick("Squash and merge…");
  expect(rows()).not.toMatch(/cleanup|delete|remote branches/i);
  expect(calls).toHaveLength(0);
  expect(policyCalls).toHaveLength(1);
  expect(policyCalls[0]).not.toContain("PATCH");
});

test("a policy change between selection and confirmation stops the write even with an unchanged PR", async () => {
  for (const change of [
    { id: 999 },
    { default_branch: "another" },
    { archived: true },
    { permissions: { push: false } },
    { allow_squash_merge: false },
    { queue: true },
  ]) {
    let confirmed = false;
    const { panel, pick, done, calls, policyCalls, queueCalls } = actionPanel(
      () => {
        throw Error("a write was attempted");
      },
      () => (confirmed ? { ...repository, ...change } : repository),
      () => queueResponse(confirmed && !!change.queue),
    );
    place(panel, { kind: "detail", pr: middle });
    pick("Merge pull request…");
    await done();
    pick("Squash and merge…");
    confirmed = true;
    pick("Merge #11");
    await done();
    expect(policyCalls).toHaveLength(2);
    expect(queueCalls).toHaveLength(2);
    expect(calls).toHaveLength(0);
    expect(currentPage(panel).error).toContain("settings changed");
  }
});

test("REST conflict detection is independent of merge restrictions, checks, reviews and draft state", async () => {
  for (const [mergeable, mergeable_state, label, methods] of [
    [true, "clean", "Mergeable", "all"],
    [true, "draft", "Draft", "none"],
    [false, "dirty", "Conflicts", "none"],
    [false, "clean", "Conflicts", "none"],
    [null, "unknown", "Checking", "none"],
    [true, "behind", "Behind", "queue"],
    [true, "blocked", "Blocked", "queue"],
    [true, "unstable", "Check status", "all"],
    [true, "has_hooks", "Hooks", "all"],
    [true, "unknown", "No conflicts", "all"],
  ]) {
    const api = github(async () => result({ ...rest(pr), mergeable, mergeable_state }), repo);
    const response = await api.pull(11);
    expect(mergeStatus(response)).toMatchObject({ label, methods });
  }
  for (const [activity, label] of [
    [{ ...middle, statusCheckRollup: [{ ...middle, status: "IN_PROGRESS" }] }, "Checks pending"],
    [{ ...middle, statusCheckRollup: [{ ...middle, conclusion: "FAILURE" }] }, "Checks failed"],
    [{ ...middle, reviewDecision: "CHANGES_REQUESTED" }, "Changes requested"],
    [{ ...middle, reviewDecision: "REVIEW_REQUIRED" }, "Review required"],
  ] satisfies Array<[Activity, string]>) {
    expect(mergeStatus(middle, activity).label).toBe(label);
  }
  expect(mergeStatus({ ...middle, isDraft: true }).label).toBe("Draft");
  expect(mergeStatus({ ...middle, state: "MERGED" }).label).toBe("Merged");
  expect(mergeStatus({ ...middle, state: "CLOSED" }).label).toBe("Closed");
});

test("when GitHub resolves mergeability between reads, only activity for the same commits can complete it", async () => {
  for (const moved of [false, true]) {
    const { panel } = view({
      exec: async (_: string, args: Array<string>) => {
        if (readPull(args)) {
          return snapshotResult({ ...middle, headRefOid: moved ? "moved" : middle.headRefOid });
        }
        return result(
          args[3].includes("/comments?") ? [] : { ...rest(middle), mergeable: null, mergeable_state: "unknown" },
        );
      },
    });
    const { cx, done } = tasks();
    panel.session.checkout = new Review(store(), "s", repo);
    panel.open(11, cx);
    await done();
    expect(required(currentPage(panel).pr).mergeable).toBe(moved ? "UNKNOWN" : "MERGEABLE");
    const title = moved ? "Refresh merge status" : "Merge pull request…";
    expect(panel.rows(currentPage(panel)).some((row) => row.title === title)).toBeTrue();
  }
});

test("Overview updates a clean REST badge when newer activity reports a blocker on the same revision", async () => {
  const { panel } = view({
    exec: async (_: string, args: Array<string>) => {
      if (readPull(args)) {
        return snapshotResult({ ...middle, mergeStateStatus: "BLOCKED" });
      }
      return result(args[3].includes("/comments?") ? [] : rest(middle));
    },
  });
  const { cx, done } = tasks();
  panel.session.checkout = new Review(store(), "s", repo);
  panel.open(11, cx);
  await done();
  expect(required(currentPage(panel).pr).mergeStateStatus).toBe("BLOCKED");
  expect(panel.rows(currentPage(panel)).find((row) => row.id === "merge-options")?.tag).toBe("Queue only");
});

test("blocked rules leave a queue route while conflicts and unknown lower layers prevent merging", async () => {
  const { panel, pick, calls, done } = actionPanel(
    () => {
      throw Error("unexpected request");
    },
    undefined,
    () => queueResponse(true),
  );
  place(panel, { kind: "detail", pr: liveTip });
  for (const mergeable of ["UNKNOWN", "CONFLICTING"] as const) {
    panel.session.pulls = [{ ...baseLayer, mergeable }, liveTip];
    expect(panel.rows(currentPage(panel)).some((row) => row.title === "Review #10")).toBeTrue();
    expect(panel.rows(currentPage(panel)).some((row) => row.id === "merge-options")).toBeFalse();
  }
  panel.session.pulls = [{ ...baseLayer, mergeStateStatus: "BLOCKED" }, liveTip];
  pick("Merge pull request…");
  await done();
  expect(
    panel
      .rows(currentPage(panel))
      .filter((row) => row.action)
      .map((row) => row.title),
  ).toEqual(["Cancel", "Add to merge queue…"]);
  expect(calls).toHaveLength(0);
});

test("a changed merge status invalidates an otherwise identical confirmation before the PUT", async () => {
  for (const change of [
    { mergeable: false },
    { mergeable: null },
    { mergeable_state: "blocked" },
    { mergeable_state: "unstable" },
  ]) {
    const { panel, pick, calls, done, refreshed } = actionPanel(() => ({ ...rest(middle), ...change }));
    place(panel, { kind: "detail", pr: middle });
    pick("Merge pull request…");
    await done();
    pick("Squash and merge…");
    pick("Merge #11");
    await done();
    expect(calls).toHaveLength(1);
    expect(calls[0].includes("PUT")).toBeFalse();
    expect(currentPage(panel).error).toContain("#11");
    expect(refreshed()).toBeUndefined();
  }
});

test("the merge shortcut opens only visible options and never submits a confirmation", async () => {
  const { panel, cx, done, policyCalls, calls } = actionPanel(() => ({}));
  place(panel, { kind: "detail", pr: middle });
  const detail = visiblePage(panel, "detail");
  const draw = () => {
    const rows = panel.rows(detail);
    detail.selection.reconcile(rows, 1, rowId);
    return viewContext(detail, rows);
  };
  panel.navigate("merge-options", cx);
  expect(currentPage(panel)).toBe(detail);
  expect(draw()).toEqual({ page: "detail", lines: 0, action: "merge" });
  detail.pr = { ...middle, isDraft: true };
  panel.navigate("merge-options", cx);
  expect(currentPage(panel)).toBe(detail);
  expect(draw()).toEqual({ page: "detail", lines: 0 });
  expect(policyCalls).toHaveLength(0);
  detail.pr = middle;
  draw();
  panel.navigate("merge-options", cx);
  await done();
  expect(currentPage(panel).kind).toBe("merge");
  expect(panel.rows(currentPage(panel))[currentPage(panel).at].title).toBe("Cancel");
  panel.navigate("merge-options", cx);
  expect(policyCalls).toHaveLength(1);
  expect(calls).toHaveLength(0);
});

test("Overview requires method and confirmation, pins the head and preserves drafts on merge", async () => {
  const { panel, calls, pick, done, refreshed, cx } = actionPanel((args) =>
    args.includes("PUT") ? { merged: true } : rest(middle),
  );
  panel.session.review.save(11, draft);
  const page = place(panel, { kind: "detail" });

  for (const change of [{ isDraft: true }, { state: "MERGED" }, { state: "CLOSED" }]) {
    page.pr = { ...middle, ...change };
    expect(panel.rows(page).some((row) => row.title === "Merge pull request…")).toBeFalse();
  }
  page.pr = middle;
  pick("Merge pull request…");
  await done();
  pick("Squash and merge…");
  expect(currentPage(panel).at).toBe(0);
  expect(panel.rows(currentPage(panel))[0].title).toBe("Cancel");
  expect(panel.rows(currentPage(panel))[2].text).toContain("topic (b) → parent");
  pick("Cancel");
  pick("Squash and merge…");
  expect(calls).toHaveLength(0);
  pick("Merge #11");
  panel.publish(visiblePage(panel, "confirm-action"), cx);
  await done();
  expect(calls.map((args) => args.slice(3))).toEqual([
    [`repos/${repo}/pulls/11`, "-H", "X-GitHub-Api-Version: 2026-03-10"],
    [
      `repos/${repo}/pulls/11/merge`,
      "-H",
      "X-GitHub-Api-Version: 2026-03-10",
      "--method",
      "PUT",
      "-f",
      "sha=b",
      "-f",
      "merge_method=squash",
    ],
  ]);
  expect(refreshed()).toContain("Merged #11 into parent");
  expect(panel.session.review.drafts(11)).toEqual([draft]);
});

test("creating a suggested GitHub stack confirms every layer bottom to top including drafts", async () => {
  const { panel, calls, pick, done, refreshed } = actionPanel((args) => {
    if (args.includes("POST")) {
      return { number: 41 };
    }
    const layer = required(stackMembers.find((pr) => args[3].endsWith(`/${pr.number}`)));
    return { ...rest(layer), draft: layer.isDraft };
  });
  pick("Preview stack");
  pick("Create stack on GitHub…");
  expect(calls).toHaveLength(0);
  const rows = panel.rows(currentPage(panel));
  expect(rows.slice(2, 5).map((r) => r.text?.split(" ")[0])).toEqual(["#10", "#11", "#12"]);
  pick("Create stack on GitHub");
  await done();
  expect(calls.slice(0, 3).map((args) => args[3])).toEqual([10, 11, 12].map((n) => `repos/${repo}/pulls/${n}`));
  expect(calls[3].slice(3)).toEqual([
    `repos/${repo}/stacks`,
    "-H",
    "X-GitHub-Api-Version: 2026-03-10",
    "--method",
    "POST",
    "-F",
    "pull_requests[]=10",
    "-F",
    "pull_requests[]=11",
    "-F",
    "pull_requests[]=12",
  ]);
  expect(refreshed()).toContain("Created GitHub stack #41");
});

const baseStack = { number: 42, size: 2, base: { ref: "master" } };
const baseLayer = { ...foundation, stack: { ...baseStack, position: 1 } };
const liveTip = { ...middle, stack: { ...baseStack, position: 2 } };
const extension = {
  ...pull(13, "last", top.headRefName),
  state: "OPEN",
  headRefOid: "next",
  baseRefOid: top.headRefOid,
};
const additions: Array<ReturnType<typeof pull> & Pick<Detail, "stack">> = [baseLayer, liveTip, top, extension];

test("one preview combines native and proposed layers without changing native merge scope", () => {
  const stacks = sessionStacks([top, liveTip, extension, baseLayer], repo);
  const stack = required(stacks.get(13));
  expect(stack).toMatchObject({ number: 42, proposed: 2, size: 4 });
  expect(stack.layers.map((l) => [l.pr.number, l.position])).toEqual([
    [13, 4],
    [12, 3],
    [11, 2],
    [10, 1],
  ]);
  expect(stacks.get(10)).toBe(stack);
  expect(mergeLayers(liveTip, stack)).toEqual([baseLayer, liveTip]);
  expect(mergeLayers(extension, stack)).toEqual([extension]);
  const partial = required(sessionStacks([liveTip, top], repo).get(11));
  expect(partial).toMatchObject({ number: 42, proposed: 1, size: 3 });
  expect(partial.layers.map((l) => [l.pr.number, l.position])).toEqual([
    [12, 3],
    [11, 2],
  ]);
  expect(mergeLayers(liveTip, partial)).toEqual([]);
});

test("siblings, ambiguous tips, moved refs, forks, cycles and non-tip targets cannot extend native stacks", () => {
  for (const list of [
    [baseLayer, liveTip, { ...top, baseRefName: baseLayer.headRefName, baseRefOid: baseLayer.headRefOid }],
    [baseLayer, liveTip, { ...top, baseRefOid: "moved" }],
    [liveTip, { ...top, headRepository: fork.headRepository }],
    [liveTip, { ...top, headRefName: "master" }],
    [liveTip, top, { ...top, number: 14, headRefName: "other" }],
    [liveTip, top, { ...liveTip, number: 14, stack: { ...liveTip.stack, number: 43 } }],
    [liveTip, top, { ...extension, baseRefOid: "moved" }],
    [liveTip, { ...top, state: "CLOSED" }],
    [{ ...liveTip, state: "MERGED" }, top],
  ]) {
    const map = sessionStacks(list, repo);
    expect([...map.values()].some((stack) => !!stack.proposed)).toBeFalse();
  }
});

test("adding two PRs to an existing stack pins its tip and sends only the additions in base-first order", async () => {
  const { panel, calls, pick, done, refreshed } = actionPanel((args) => {
    if (args.includes("POST")) {
      return { number: 42, pull_requests: additions.map(({ number }) => ({ number })) };
    }
    const layer = required(additions.find((layer) => args[3].endsWith("/" + layer.number)));
    return { ...rest(layer), draft: layer.isDraft, stack: layer.stack };
  });
  panel.session.pulls = additions;
  panel.session.review.associate([13]);
  const rows = panel.rows(currentPage(panel));
  expect(rows.filter((row) => row.banner)).toHaveLength(1);
  expect(rows[1]).toMatchObject({ title: "Preview stack", tag: "+2 new" });
  pick("Preview stack");
  expect(
    panel
      .rows(currentPage(panel))
      .filter((row) => row.proposed)
      .map((row) => row.pr?.number),
  ).toEqual([13, 12]);
  pick("Add to stack #42…");
  expect(currentPage(panel).at).toBe(0);
  expect(panel.rows(currentPage(panel))[1].text).toContain("above #11");
  pick("Cancel");
  pick("Add to stack #42…");
  expect(calls).toHaveLength(0);
  pick("Add to stack #42");
  await done();
  expect(calls.slice(0, 3).map((args) => args[3])).toEqual([12, 13, 11].map((n) => `repos/${repo}/pulls/${n}`));
  expect(calls[3].slice(3)).toEqual([
    `repos/${repo}/stacks/42/add`,
    "-H",
    "X-GitHub-Api-Version: 2026-03-10",
    "--method",
    "POST",
    "-F",
    "pull_requests[]=12",
    "-F",
    "pull_requests[]=13",
  ]);
  expect(refreshed()).toBe("Added 2 PRs to GitHub stack #42.");
});

test("stack append stops on stale tip, changed membership or navigation and never retries uncertain writes", async () => {
  for (const cause of ["tip", "revision", "joined", "unlink", "session", "conflict", "order", "wrong stack"]) {
    const { panel, calls, pick, done, refreshed, switchSession, cx } = actionPanel((args) => {
      if (args.includes("POST")) {
        if (cause === "conflict") {
          throw new Error("409 Conflict");
        }
        return {
          number: cause === "wrong stack" ? 77 : 42,
          pull_requests: cause === "order" ? [baseLayer, liveTip, extension, top] : additions,
        };
      }
      const layer = required(additions.find((layer) => args[3].endsWith("/" + layer.number)));
      const response = { ...rest(layer), draft: layer.isDraft, stack: layer.stack };
      if (cause === "tip" && layer === liveTip) {
        response.stack = { ...liveTip.stack, size: 3 };
      }
      if (cause === "revision" && layer === extension) {
        response.head.sha = "changed";
      }
      if (cause === "joined" && layer === top) {
        response.stack = { ...baseStack, position: 1 };
      }
      if (cause === "unlink") {
        panel.session.review.update(13, (entry) => {
          entry.reason = "Hidden";
        });
      }
      if (cause === "session") {
        switchSession();
      }
      return response;
    });
    panel.session.pulls = additions;
    panel.session.review.associate([13]);
    pick("Preview stack");
    pick("Add to stack #42…");
    pick("Add to stack #42");
    await done();
    panel.publish(visiblePage(panel, "confirm-action"), cx);
    await done();
    expect(calls.filter((args) => args.includes("POST"))).toHaveLength(
      ["conflict", "order", "wrong stack"].includes(cause) ? 1 : 0,
    );
    expect(refreshed()).toBeUndefined();
    if (cause !== "session") {
      expect(currentPage(panel).error).toContain("Check GitHub");
    }
  }
});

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
      pick("Merge #10");
    }
    await done();
    expect(calls).toHaveLength(1);
    expect(refreshed()).toBeUndefined();
    if (change !== "session") {
      expect(currentPage(panel).error).toContain("changed");
    }
  }
});

test("the native stack map offers one atomic merge through the tip for every direct method", async () => {
  for (const [title, method] of [
    ["Squash and merge…", "squash"],
    ["Rebase and merge…", "rebase"],
    ["Create a merge commit…", "merge"],
  ]) {
    const { panel, calls, pick, done, cx } = actionPanel((args) => {
      if (args.includes("PUT")) {
        return { status: "merged", details: {} };
      }
      const layer = args[3].endsWith("/10") ? baseLayer : liveTip;
      return { ...rest(layer), stack: layer.stack };
    });
    panel.session.pulls = [liveTip, baseLayer];
    pick("View stack");
    const map = visiblePage(panel, "stack");
    const rows = panel.rows(map);
    expect(rows.at(-1)?.title).toBe("Merge entire stack…");
    expect(viewContext(map, rows).action).toBe("merge");
    map.selection.reconcile(rows, 1, rowId);
    panel.navigate("merge-options", cx);
    await done();
    const methods = panel.rows(currentPage(panel));
    expect(methods[0].title).toBe("Cancel");
    expect(methods.find((row) => row.title === "Squash and merge…")?.subtitle).toContain("One commit per PR");
    pick(title);
    expect(calls).toHaveLength(0);
    pick("Merge 2 PRs");
    await done();
    expect(calls.map((args) => args[3])).toEqual([
      `repos/${repo}/pulls/10`,
      `repos/${repo}/pulls/11`,
      `repos/${repo}/pulls/11/merge-async`,
    ]);
    expect(calls[2].slice(-6)).toEqual([
      "-f",
      "sha=b",
      "-f",
      "merge_action=direct_merge",
      "-f",
      `merge_method=${method}`,
    ]);
  }
});

test("restacking opens the linked PR on GitHub without merging or changing the checkout", () => {
  const { panel, pick, cx, calls, policyCalls, switchSession } = actionPanel(() => ({}));
  const opened: Array<string> = [];
  cx.open_url = (url: string) => opened.push(url);
  panel.session.pulls = [baseLayer, { ...liveTip, mergeStateStatus: "BEHIND" }];
  pick("View stack");
  const map = visiblePage(panel, "stack");
  pick("Rebase stack on GitHub ↗");
  expect(currentPage(panel)).toBe(map);
  expect(opened).toEqual([`https://github.com/${repo}/pull/11`]);
  switchSession();
  panel.pick(map, map.at, cx, "rebase-stack:11");
  expect(opened).toHaveLength(1);
  expect(calls).toHaveLength(0);
  expect(policyCalls).toHaveLength(0);
});

test("a partial stack or one with a draft cannot be merged from its map", () => {
  for (const members of [
    [liveTip],
    [baseLayer],
    [baseLayer, { ...liveTip, isDraft: true }],
    [{ ...baseLayer, isDraft: true }, liveTip],
  ]) {
    const { panel, pick } = actionPanel(() => ({}));
    panel.session.pulls = members;
    pick("View stack");
    expect(panel.rows(currentPage(panel)).some((row) => row.id === "merge-options")).toBeFalse();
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
  expect(refreshed()).toContain("is in the merge queue");
});

test("a refused merge stays on the error page and cannot be retried by a late activation", async () => {
  const { panel, calls, pick, done, refreshed, cx } = actionPanel((args) =>
    args.includes("PUT") ? { merged: false, message: "Required review missing" } : rest(foundation),
  );
  place(panel, { kind: "detail", pr: foundation });
  pick("Merge pull request…");
  await done();
  pick("Create a merge commit…");
  pick("Merge #10");
  await done();
  expect(currentPage(panel).error).toContain("Required review missing");
  panel.publish(visiblePage(panel, "confirm-action"), cx);
  expect(calls).toHaveLength(2);
  expect(refreshed()).toBeUndefined();
});

test("paired patches emphasize only the changed span and leave unpaired and oversized lines untouched", () => {
  const long = "x".repeat(513);
  const input = {
    ...file,
    patch: `@@ -1,3 +1,4 @@\n-let value = "😀";\n-${long}true\n+let value = "😄";\n+${long}false\n+extra\n context`,
  };
  const rows = emphasize(patchRows(pr, input));
  expect(rows[1].emphasis).toEqual(['let value = "', "😀", '";']);
  expect(rows[3].emphasis).toEqual(['let value = "', "😄", '";']);
  expect(rows.filter((r) => r.emphasis)).toHaveLength(2);
  expect(rows.map((r) => r.text).join("\n")).toBe(input.patch);
});

test("returning to a file restores the saved viewport with the cursor on screen even after resizing", () => {
  expect(readingCenter(37, 32, 200, 21 * 24, 24)).toBe(42);
  expect(readingCenter(37, 32, 200, 3 * 24, 24)).toBe(36);
  expect(readingCenter(37, 63, 200, 7 * 24, 24)).toBe(40);
  expect(readingCenter(190, 188, 200, 25 * 24, 24)).toBe(199);
  expect(readingCenter(118, 98.5, 124, 612, 24)).toBe(123);
  expect(readingCenter(118, 98, 124, 617, 24)).toBe(123);
  expect(readingCenter(99, 98.5, 124, 312, 24)).toBe(105);
  expect(readingCenter(10, 0, 32, 15, 24)).toBe(10);
  expect(readingCenter(1, 0, 2, 0, 24)).toBe(1);
});

test("previous and next files share one Changes page and retain the cursor, scroll and pan per file", () => {
  const { panel } = view();
  const { cx } = tasks();
  const changed = { ...pr, changedFiles: 3 };
  const files = [file, { ...file, filename: "next" }, { ...file, filename: "image.png", patch: undefined }];
  const parent = preparePage({
    kind: "files",
    files,
    parent: currentPage(panel),
    n: 1,
    selection: new ListSelection(),
    pr: changed,
  });
  panel.page = parent;
  Object.assign(panel, { lines: { offset: () => ({ y: 48 }) } });
  panel.diff(visiblePage(panel, "files"), file, cx);
  visiblePage(panel, "diff").top = undefined;
  visiblePage(panel, "diff").pan = 48;
  currentPage(panel).at = 4;
  const first = visiblePage(panel, "diff");
  panel.navigate("previous-file", cx);
  expect(currentPage(panel)).toBe(first);
  panel.navigate("next-file", cx);
  expect(visiblePage(panel, "diff").file.filename).toBe("next");
  panel.stepFile(first, 1, cx);
  expect(visiblePage(panel, "diff").file.filename).toBe("next");
  panel.navigate("next-file", cx);
  expect(visiblePage(panel, "diff").rows[0].text).toContain("No patch");
  panel.navigate("previous-file", cx);
  panel.navigate("previous-file", cx);
  expect(currentPage(panel)).toMatchObject({ at: 4, top: 2, pan: 48, title: file.filename });
  panel.navigate("next-file", cx);
  panel.navigate("back", cx);
  expect(currentPage(panel)).toBe(parent);
  expect(panel.rows(currentPage(panel))[currentPage(panel).at].file?.filename).toBe("next");
});

test("the diff file browser is a reversible second cursor, even when compact or invoked by a late click", () => {
  const { panel, switchSession } = view();
  const { cx } = tasks();
  const files = Array.from({ length: 10 }, (_, n) => ({ ...file, filename: `dir-${n}/index.ts` }));
  const changed = { ...pr, changedFiles: files.length };
  place(panel, { kind: "files", files, parent: currentPage(panel), n: 1, selection: new ListSelection(), pr: changed });
  panel.diff(visiblePage(panel, "files"), files[2], cx);
  const original = visiblePage(panel, "diff");
  original.at = 4;
  original.pan = 80;
  original.visual = 2;
  expect(panel.fileCount(original)).toBe(3);
  panel.short = true;
  expect(panel.fileCount(original)).toBe(0);
  for (const key of ["browse-files", "down", "page-down"]) {
    panel.navigate(key, cx);
  }
  expect(panel.fileCount(original)).toBe(3);
  expect(required(original.browsing).at).toBe(6);
  expect(original.visual).toBeUndefined();
  panel.navigate("cancel", cx);
  expect(currentPage(panel)).toBe(original);
  expect(original).toMatchObject({ at: 4, pan: 80 });
  expect(original.browsing).toBeUndefined();
  for (const key of ["browse-files", "first", "up", "last", "down", "pick"]) {
    panel.navigate(key, cx);
  }
  expect(visiblePage(panel, "diff").file).toBe(files[9]);
  panel.chooseFile(original, files[0].filename, cx);
  expect(visiblePage(panel, "diff").file).toBe(files[9]);
  panel.chooseFile(visiblePage(panel, "diff"), files[2].filename, cx);
  expect(currentPage(panel)).toMatchObject({ file: files[2], at: 4, pan: 80 });
  panel.navigate("next-hunk", cx);
  expect(visiblePage(panel, "diff").rows[currentPage(panel).at].oldLine).toBe(30);
  panel.navigate("previous-hunk", cx);
  expect(currentPage(panel).at).toBe(1);
  switchSession();
  panel.chooseFile(visiblePage(panel, "diff"), files[5].filename, cx);
  expect(visiblePage(panel, "diff").file).toBe(files[2]);
});

const common = (...paths: Array<string>) => commonDirectory(paths.map((filename) => ({ ...file, filename })));

test("the side column shortens only whole directories shared by every file", () => {
  expect(common()).toBe("");
  expect(common("src/index.ts")).toBe("");
  expect(common("src/api/read.ts", "src/api/retry.ts")).toBe("src/api/");
  expect(common("src/a/file.ts", "src/ab/file.ts")).toBe("src/");
  expect(common("src/a/file.ts", "source/ab/file.ts")).toBe("");
  expect(common("src/a/file.ts", "LICENSE")).toBe("");
});

test("the side file column pages by its actual viewport and keeps the selected file on resize", () => {
  const { panel } = view();
  const { cx } = tasks();
  const files = Array.from({ length: 60 }, (_, i) => ({ ...file, filename: `src/${i}.ts` }));
  const changed = { ...pr, changedFiles: files.length };
  place(panel, { kind: "files", files, parent: currentPage(panel), n: 1, selection: new ListSelection(), pr: changed });
  panel.diff(visiblePage(panel, "files"), files[2], cx);
  const original = visiblePage(panel, "diff");
  original.at = 4;
  original.pan = 80;
  panel.columnWidth = 256;
  Object.assign(panel, { fileScroll: { viewport_size: () => ({ height: 493 }) } });
  expect(panel.fileColumn(original)).toBe(256);
  expect(panel.fileCount(original)).toBe(20);
  for (const key of ["browse-files", "page-down"]) {
    panel.navigate(key, cx);
  }
  expect(required(original.browsing).at).toBe(22);
  panel.columnWidth = 0;
  expect(panel.fileCount(original)).toBe(8);
  panel.navigate("page-up", cx);
  expect(required(original.browsing).at).toBe(14);
  panel.columnWidth = 280;
  panel.navigate("pick", cx);
  expect(visiblePage(panel, "diff").file).toBe(files[14]);
  panel.chooseFile(visiblePage(panel, "diff"), files[2].filename, cx);
  expect(currentPage(panel)).toMatchObject({ file: files[2], at: 4, pan: 80 });
  visiblePage(panel, "diff").parent.files = [files[2]];
  expect(panel.fileColumn(visiblePage(panel, "diff"))).toBe(0);
  expect(panel.fileCount(visiblePage(panel, "diff"))).toBe(0);
});

test("path filtering includes previous names, preserves matches and never treats the query as a pattern", async () => {
  const files = [
    { ...file, filename: "lib/input.test.ts" },
    { ...file, filename: "lib/input.ts", previous_filename: "source/[old].ts" },
  ];
  const chooser = new FileBrowser(1, files, files[1]);
  chooser.filter(" LIB input ");
  expect(chooser.at).toBe(1);
  chooser.filter("[old] input");
  expect(chooser.matches).toEqual([files[1]]);
  expect(chooser.at).toBe(0);
  chooser.filter("nothing");
  expect(chooser.matches).toEqual([]);
  chooser.filter("");
  expect(chooser.matches).toEqual(files);

  await chooser.turn(1, 2, async () => {
    throw new Error("diff changed");
  });
  expect(chooser.error).toContain("diff changed");
  expect(chooser.files).toBe(files);
  expect(chooser.n).toBe(1);
  expect(chooser.pending).toBeUndefined();
  expect(fileBatches(3003)).toBe(30);
  expect(fileBatches(100)).toBe(1);
});

test("browsing across batches keeps the patch in place until selection and ignores abandoned results", async () => {
  for (const action of ["cancel", "select", "return", "session"]) {
    const { panel, switchSession } = view();
    const { cx, done } = tasks();
    const changed = { ...pr, changedFiles: 101 };
    const overview = currentPage(panel);
    const files = Array.from({ length: 100 }, (_, i) => ({ ...file, filename: `folder/${i}.ts` }));
    const last = { ...file, filename: "folder/last.ts" };
    const request = Promise.withResolvers<Array<FileChange>>();
    const reads: Array<number> = [];
    panel.client = () =>
      fakeClient({
        files: async (target, n) => {
          expect(target).toBe(changed);
          reads.push(n);
          return request.promise;
        },
      });
    panel.session.checkout = new Review(store(), "s", repo);
    place(panel, { kind: "files", files, parent: overview, n: 1, pr: changed, at: 4, selection: new ListSelection() });
    panel.navigate("browse-files", cx);
    const original = visiblePage(panel, "diff");
    expect(original.file).toBe(files[2]);
    required(original.browsing).filter("last");
    panel.navigate("pick", cx);
    expect(currentPage(panel)).toBe(original);
    panel.navigate("right", cx);
    panel.navigate("right", cx);
    panel.navigate("pick", cx);
    expect(currentPage(panel)).toBe(original);
    if (action === "cancel") {
      panel.navigate("cancel", cx);
    }
    if (action === "session") {
      switchSession();
    }
    request.resolve([last]);
    await done();
    expect(reads).toEqual([2]);
    expect(currentPage(panel)).toBe(original);
    expect(visiblePage(panel, "diff").file).toBe(files[2]);
    if (action === "cancel") {
      expect(visiblePage(panel, "diff").browsing).toBeUndefined();
      continue;
    }
    if (action === "session") {
      panel.chooseFile(original, last.filename, cx);
      expect(currentPage(panel)).toBe(original);
      continue;
    }
    expect(required(original.browsing).matches).toEqual([last]);
    expect(required(original.browsing).query).toBe("last");
    if (action === "return") {
      panel.navigate("left", cx);
      await done();
      expect(required(original.browsing).n).toBe(1);
      expect(required(original.browsing).matches).toEqual([]);
      expect(reads).toEqual([2]);
      continue;
    }
    panel.navigate("pick", cx);
    expect(visiblePage(panel, "diff").file).toBe(last);
    panel.navigate("back", cx);
    expect(visiblePage(panel, "files").n).toBe(2);
    expect(panel.rows(currentPage(panel))[currentPage(panel).at].file).toBe(last);
    panel.navigate("back", cx);
    expect(currentPage(panel)).toBe(overview);
  }
});

test("file navigation crosses a verified page boundary, and leaving during the read cancels the transition", async () => {
  for (const canceled of [true, false]) {
    const { panel } = view();
    const { cx, done } = tasks();
    const changed = { ...pr, changedFiles: 101 };
    const files = Array.from({ length: 100 }, (_, i) => ({ ...file, filename: String(i) }));
    const overview = currentPage(panel);
    panel.session.checkout = new Review(store(), "s", repo);
    panel.client = () =>
      fakeClient({
        files: async (target: object, n: number) => {
          expect(target).toBe(changed);
          expect(n).toBe(2);
          return [file];
        },
      });
    place(panel, { kind: "files", files, parent: overview, n: 1, selection: new ListSelection(), pr: changed });
    panel.diff(visiblePage(panel, "files"), files[99], cx);
    const previous = visiblePage(panel, "diff");
    panel.navigate("next-file", cx);
    if (canceled) {
      panel.navigate("back", cx);
    }
    await done();
    if (canceled) {
      expect(currentPage(panel)).toBe(previous);
    } else {
      expect(visiblePage(panel, "diff").file.filename).toBe(file.filename);
      panel.navigate("back", cx);
      expect(visiblePage(panel, "files").n).toBe(2);
      expect(panel.rows(currentPage(panel))[currentPage(panel).at].file?.filename).toBe(file.filename);
      panel.navigate("back", cx);
      expect(currentPage(panel)).toBe(overview);
    }
  }
});

test("direct neighbor PRs preserve the referring Overview while a refresh replaces it", () => {
  const { panel } = view();
  const { cx } = tasks();
  const list = currentPage(panel);
  panel.loadReview = (page) => panel.show(page, cx);
  const detail = preparePage({ kind: "detail", pr, parent: list, at: 4 });
  panel.page = detail;
  panel.open(10, cx);
  expect(currentPage(panel).parent).toBe(detail);
  panel.navigate("back", cx);
  expect(currentPage(panel)).toBe(detail);
  panel.open(11, cx);
  expect(currentPage(panel).parent).toBe(list);
});

test("hunk controls reveal the next group with its heading and never wrap into another file", () => {
  const { panel } = view();
  const { cx } = tasks();
  place(panel, { kind: "files", files: [file], parent: currentPage(panel), n: 1, pr });
  panel.diff(visiblePage(panel, "files"), file, cx);
  const page = visiblePage(panel, "diff");
  panel.stepHunk(page, 1, cx);
  expect(page.rows[page.at].oldLine).toBe(30);
  expect(page.rows[required(page.top)].text).toStartWith("@@ -30");
  panel.stepHunk(page, 1, cx);
  expect(page.rows[page.at].oldLine).toBe(30);
  panel.stepHunk(page, -1, cx);
  expect(page.at).toBe(1);
  panel.stepHunk(page, -1, cx);
  expect(page.at).toBe(1);
});

test("Visual Line skips discussions, extends backwards, cancels and opens the local editor on c", () => {
  const { panel, actions } = view();
  const cx = { notify() {} };
  const source = {
    ...file,
    filename: "test.ts",
    patch: "@@ -1,2 +1,5 @@\n before\n+one\n+two\n+three\n after\n@@ -12 +15 @@\n end",
  };
  Object.assign(panel, { lines: { offset: () => ({ y: 0 }), viewport_size: () => ({ height: 120 }) } });
  place(panel, {
    kind: "files",
    pr,
    n: 1,
    files: [source],
    parent: preparePage({
      kind: "detail",
      pr,
      groups: [
        [
          {
            id: 1,
            created_at: "today",
            body: "example",
            path: source.filename,
            line: 3,
            side: "RIGHT",
            commit_id: pr.headRefOid,
          },
        ],
      ],
    }),
  });
  panel.diff(visiblePage(panel, "files"), source, cx);
  const page = visiblePage(panel, "diff");
  page.at = 5;
  for (const key of ["visual", "up", "up"]) {
    panel.navigate(key, cx);
  }
  expect(viewContext(page)).toEqual({ page: "diff", lines: 3, hunks: true });
  expect(viewContext(page)).not.toHaveProperty("row");
  expect(viewContext({ ...page, onBack: true }).row).toBe("back");
  expect(viewContext({ ...page, at: 0 }).row).toBe("heading");
  expect(viewContext({ ...page, at: 4 }).row).toBe("thread");
  expect(page.at).toBe(2);
  panel.navigate("cancel", cx);
  expect(currentPage(panel)).toBe(page);
  expect(page.visual).toBeUndefined();
  for (const key of ["visual", "down", "down", "comment"]) {
    panel.navigate(key, cx);
  }
  expect(currentPage(panel)).toMatchObject({
    kind: "edit",
    range: { from: 2, to: 5 },
    draft: { anchor: { path: "test.ts", side: "RIGHT", startLine: 2, line: 4 } },
  });
  expect(page.visual).toBeUndefined();
  const popup = currentPage(panel);
  panel.pick(page, 1, cx); // A click through the popup cannot retarget the draft.
  expect(currentPage(panel)).toBe(popup);
  expect(actions).toEqual([]);
  panel.back(cx);
  expect(currentPage(panel)).toBe(page);
  expect(page.at).toBe(5);
  for (const key of ["visual", "last"]) {
    panel.navigate(key, cx);
  }
  expect(page.at).toBe(6);
  panel.navigate("cancel", cx);
  panel.typing = true;
  panel.navigate("visual", cx);
  panel.navigate("comment", cx);
  panel.navigate("review", cx);
  expect(currentPage(panel)).toBe(page);
  expect(page.visual).toBeUndefined();
});

test("review offers three explicit destinations, confirms exact agent and keeps notes after sending", async () => {
  const target = { address: "t12", name: "Agent", pane: "p", status: "idle", cwd: "/checkout" };
  const sent: Array<Array<unknown>> = [];
  const { panel, actions } = view({
    recipient: () => target,
    sendNotes: async (...args: Array<unknown>) => {
      sent.push(args);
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
  expect(sent[0].slice(0, 2)).toEqual([target, handoff(pr, [draft, general])]);
  expect(actions).toEqual([]);
  expect(panel.session.review.drafts(pr.number)).toEqual([draft, general]);
  expect(currentPage(panel)).toBe(tray);
});

test("GitHub batch retains all drafts on failure and newer edits on success", async () => {
  for (const failed of [true, false]) {
    const { panel } = view({ recipient: () => null });

    panel.session.checkout = new Review(store(), "s", repo);
    panel.session.review.save(pr.number, draft);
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
    expect(rows.find((r) => r.title === "Agent beside this review")?.action).toBeNull();
    pickAction(panel, "Post to GitHub…", cx);
    const page = visiblePage(panel, "deliver");
    const pending = Promise.withResolvers<void>();
    panel.client = () => fakeClient({ postReview: () => pending.promise });
    panel.deliver(page, cx);
    panel.deliver(page, cx);
    expect(tasks).toHaveLength(1);
    if (failed) {
      pending.reject(new Error("network"));
    } else {
      panel.session.review.save(pr.number, { ...draft, body: "edited" });
      pending.resolve();
    }
    await Promise.all(tasks);
    if (failed) {
      expect(page.error).toContain("network");
    } else {
      expect(currentPage(panel)).toBe(tray);
    }
    expect(panel.session.review.drafts(pr.number)).toEqual([failed ? draft : { ...draft, body: "edited" }]);
  }
});

test("Show in diff and repeated Review shortcuts return to the same tray without nesting pages", async () => {
  const { panel } = view({ recipient: () => null });
  panel.session.checkout = new Review(store(), "s", repo);
  panel.session.review.save(pr.number, draft);
  Object.assign(panel, { lines: { offset: () => ({ y: 0 }) } });
  const tasks: Array<Promise<void>> = [];
  const cx = {
    notify() {},
    spawn(fn: (cx: unknown) => Promise<void>) {
      tasks.push(fn(cx));
    },
  };
  const overview = place(panel, { kind: "detail", pr });
  panel.navigate("review", cx);
  const tray = currentPage(panel);
  panel.client = () => fakeClient({ files: async () => [file] });
  for (const key of ["back", "review", "cancel"]) {
    pickAction(panel, "Show in diff", cx);

    await Promise.all(tasks);
    expect(currentPage(panel).kind).toBe("diff");
    expect(visiblePage(panel, "diff").rows[currentPage(panel).at].oldLine).toBe(anchor.line);
    panel.navigate(key, cx);
    expect(currentPage(panel)).toBe(tray);
  }
  panel.back(cx);
  expect(currentPage(panel)).toBe(overview);
});

test("older draft coordinates block the Overview shortcut and the review destinations", () => {
  const { panel, actions } = view();
  panel.session.checkout = new Review(store(), "s", repo);
  const stale = { ...draft, anchor: { ...anchor, head: "old" } };
  panel.session.review.save(pr.number, stale);
  const cx = { notify() {} };
  place(panel, { kind: "detail", pr });
  const titles = () => panel.rows(currentPage(panel)).map((r) => r.title);
  expect(titles()).not.toContain("Send 1 to a new agent…");
  panel.navigate("review", cx);
  expect(titles()).not.toContain("Post to GitHub…");
  expect(titles()).not.toContain("New agent…");
  place(panel, { kind: "agents", pr, drafts: [stale], agents: [] });
  panel.start(visiblePage(panel, "agents"), { run: ["agent"] }, cx);
  expect(actions).toHaveLength(0);
  expect(currentPage(panel).error).toContain("outdated");
});
