import { github } from "../../../../defaults/mods/prs/github/client.ts";
import type PullRequests from "../../../../defaults/mods/prs/main.ts";
import type { NewPage, Page, PageOf } from "../../../../defaults/mods/prs/pages/navigation.ts";
import { preparePage } from "../../../../defaults/mods/prs/pages/navigation.ts";
import type { Windowless } from "../../fixtures/mount";
import { mountInstalled } from "../../fixtures/mount";
import { repo, store } from "./pulls";
import { ok } from "node:assert/strict";

interface TestHost {
  notify(): void;
  spawn?: (fn: (cx: unknown) => Promise<void>) => void;
  sleep?: (ms: number) => Promise<void>;
  open_url?: (url: string) => void;
}

export function required<T>(value: T | null | undefined): T {
  ok(value !== undefined && value !== null, "Expected fixture data");
  return value;
}

export function fakeClient(overrides: Partial<ReturnType<typeof github>>) {
  return {
    ...github(() => {
      throw new Error("Unexpected GitHub request");
    }, repo),
    ...overrides,
  };
}

export function pickAction(panel: ReturnType<typeof view>["panel"], title: string, cx: TestHost, id?: string) {
  const page = currentPage(panel);
  const rows = panel.rows(page);
  const index = rows.findIndex((r) => (id ? r.id === id : r.title === title));
  ok(index >= 0 && rows[index].action, `Expected action: ${title}`);
  page.selection.reconcile(rows, index);
  panel.pick(page, index, cx);
}

export function currentPage(panel: { page: Page | null }): Page {
  const { page } = panel;
  if (!page) {
    throw new Error("Expected an active PR page");
  }
  return page;
}

function isPage<K extends Page["kind"]>(page: Page, kind: K): page is PageOf<K> {
  return page.kind === kind;
}

export function visiblePage<K extends Page["kind"]>(panel: { page: Page | null }, kind: K): PageOf<K> {
  const page = currentPage(panel);
  if (!isPage(page, kind)) {
    throw new Error(`Expected ${kind}, got ${page.kind}`);
  }
  return page;
}

export function place<K extends Page["kind"]>(panel: { page: Page | null }, page: NewPage & { kind: K }): PageOf<K> {
  panel.page = preparePage(page);
  return visiblePage(panel, page.kind);
}

export function view(host: object = {}) {
  let id = "s";
  const actions: Array<unknown> = [];
  const bindings = {
    localStorage: store(),
    View: class {},
    checking: () => false,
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
    ...host,
  };
  type Panel = Omit<PullRequests, "changes" | "requests"> & {
    changes: Windowless<PullRequests["changes"], TestHost>;
    requests: Windowless<PullRequests["requests"], TestHost>;
  };
  const panel = mountInstalled<Panel, TestHost>("mods/prs/main.js", bindings, {
    methods: ["syncVisit", "reset", "navigate", "pick"],
  });
  Object.assign(panel, {
    nav: { select() {} },
    input: { set_value() {}, focus() {} },
    fileInput: { set_value() {}, focus() {} },
  });
  panel.syncVisit();
  return {
    panel,
    actions,
    switchSession: () => {
      id = "other";
    },
  };
}

export function tasks() {
  const pending: Array<Promise<void>> = [];
  const cx: TestHost = {
    notify() {},
    spawn(fn: (c: unknown) => Promise<void>) {
      pending.push(fn(cx));
    },
  };
  // Event contexts expire when the handler returns. A task gets a fresh context.
  let expired = 0;
  function dispatch(handler: (event: TestHost) => void) {
    let active = true;
    try {
      handler({
        ...cx,
        notify() {
          if (!active) {
            expired++;
          }
        },
      });
    } finally {
      active = false;
    }
  }

  async function done() {
    while (pending.length) {
      await Promise.all(pending.splice(0));
    }
    ok(!expired, "A background task notified an expired event context");
  }

  return { cx, dispatch, done, pending };
}
