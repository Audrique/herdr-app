import { isObject, parseJson } from "../../../../defaults/shared/json";
import { RuleList } from "../../../../defaults/shared/automations/panel/rule-list.ts";
import { fields as formFields } from "../../../../defaults/shared/automations/rule-form.ts";
import { ok } from "node:assert/strict";
import { expect } from "bun:test";
import type { Panel } from "../../../../defaults/shared/automations/panel/view.ts";
import { mountInstalled } from "../../fixtures/mount";
import { urlFor } from "../../../../defaults/shared/projects/checkout.ts";
import { Rules } from "../../../../defaults/shared/automations/rules.ts";
import { Runner } from "../../../../defaults/mods/automation-runner/runner.ts";
import type { Fields, LocalTerminal } from "../../../../defaults/types/automations.ts";

export const day = (date: string) => Date.parse(date + "T00:00:00Z") / 86_400_000;

export const time = (date: string, hour = "09:00") => Date.parse(date + "T" + hour + ":00");

export const daily = { kind: "days" as const, start: "2026-01-05", every: 1, time: "09:00" };

export const pr = { kind: "pr" as const, space: "s1", repo: "Example/Repo", branch: "topic/fix+test" };

export const fields: Fields = {
  name: "Prices",
  cwd: "/fixture/my project",
  agent: "codex",
  prompt: "Compare prices",
  model: "",
  effort: "",
  command: "",
  stop: "",
  trigger: daily,
};

export const before = time(daily.start, "08:00");

export const due = time(daily.start);

export const later = time("2026-01-08", "11:00");

export const result = (data: unknown) => ({ code: 0, stdout: JSON.stringify(data), stderr: "" });

const file = "/fixture/app/data/automations/rules.json";

export function fixture() {
  const data = {
    raw: null as string | null,
    layout: "main",
    ready: true,
    session: pr.space,
    remote: false,
    branch: pr.branch,
    repo: pr.repo,
    pulls: [] as Array<object>,
    live: Array<LocalTerminal>(),
    found: [] as Array<object>,
    info: {} as object,
    writes: 0,
    helpers: [] as Array<Array<string>>,
    checkoutError: "",
    core: [] as Array<Array<string>>,
    notices: [] as Array<object>,
  };
  const host = {
    appHome: () => "/fixture/app",
    shared: () => data.layout,
    machines: () => [
      { name: null, layout: data.ready ? "ready" : "loading" },
      { name: "remote", layout: "ready" },
    ],
    spaces: () => [{ id: data.session, machine: data.remote ? "remote" : null }],
    terminals: () => data.live,
    notify: (notice: object) => data.notices.push(notice),
    readTextFile: async (path: string) => {
      expect(path).toBe(file);
      return data.raw;
    },
    writeTextFile: async (path: string, text: string, expected: string | null) => {
      expect(path).toBe(file);
      if (expected !== data.raw) {
        throw new Error("stale snapshot");
      }
      data.writes++;
      data.raw = text;
    },
    hc: async (args: Array<string>) => {
      data.core.push(args);
      if (args[0] === "run") {
        return result({ text: "private task output" });
      }
      if (args[0] === "ls") {
        return result({ terminals: data.found });
      }
      if (args[0] === "get") {
        return result(data.info);
      }
      throw new Error("unexpected Core request");
    },
    exec: async (program: string, args: Array<string>, options?: { cwd?: string }) => {
      data.helpers.push([program, ...args]);
      if (program === "node") {
        expect(args.slice(0, 2)).toEqual(["/fixture/app/mods/automation-runner/artifacts.mjs", "query"]);
        const request = parseJson(args[2]);
        ok(isObject(request) && isObject(request.run) && typeof request.run.id === "string");
        expect(request.action).toBe("prepare");
        if (data.checkoutError) {
          return { code: 78, stdout: "", stderr: data.checkoutError };
        }
        return result({
          runtime: "/bin/node",
          root: "/fixture/agent-artifacts",
          instructions: "Brief for " + request.run.id,
        });
      }
      if (program === "git") {
        expect(options).toEqual({ cwd: fields.cwd });
        const origin = args.join(" ") === "remote get-url origin";
        if (!origin) {
          expect(args).toEqual(["branch", "--show-current"]);
        }
        return { code: 0, stdout: origin ? "git@github.com:" + data.repo + ".git\n" : data.branch + "\n", stderr: "" };
      }
      expect(program).toBe("gh");
      expect(options).toBeUndefined();
      return result(data.pulls);
    },
  };
  const store = new Rules(host);
  const read = async (index = 0) => (await store.read()).rules[index];
  return { data, host, store, read, runner: new Runner(host, store) };
}

export const watch = { ...fields, trigger: pr, stop: "Report the findings" };

export function pull(number: number) {
  return {
    number,
    state: "open",
    created_at: new Date(due).toISOString(),
    title: "never use PR prose",
    body: "never use PR prose",
    html_url: urlFor(pr.repo, number),
    head: { ref: pr.branch, repo: { full_name: pr.repo } },
  };
}

export function panel(host: object) {
  const view = mountInstalled<Panel, { notify(): void; spawn?(fn: (cx: object) => Promise<void>): void }>(
    "mods/automations/shared/automations/panel/view.js",
    { View: class {}, ...host },
    { name: "Panel", methods: ["home", "rows", "pick"] },
  );
  view.page = view.home();
  view.list = new RuleList();
  const inputs = Object.fromEntries(
    Object.keys(formFields).map((key) => {
      let text = "";
      return [
        key,
        {
          state: {
            value: () => text,
            set_value: (s: string) => {
              text = s;
            },
          },
        },
      ];
    }),
  );
  Object.assign(view, { inputs, nav: { select() {} } });
  view.shown = () => true;
  return view;
}

export function panelTasks() {
  const work: Array<Promise<void>> = [];
  return {
    notify() {},
    spawn(fn: (cx: object) => Promise<void>) {
      work.push(fn(this));
    },
    next() {
      const job = work.shift();
      ok(job, "Expected a queued panel task");
      return job;
    },
  };
}
