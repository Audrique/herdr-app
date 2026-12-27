import { draft, readForm } from "../../../../defaults/shared/automations/rule-form.ts";
import { ok } from "node:assert/strict";
import { expect, test } from "bun:test";
import { validate, command } from "../../../../defaults/shared/automations/rules.ts";
import { before, daily, fields, fixture, panel, pr } from "./fixtures";

test("bad calendar, checkout and agent fields fail before writing", () => {
  for (const trigger of [
    null,
    { kind: "unknown" },
    { ...daily, start: "2025-02-29" },
    { ...daily, time: "24:00" },
    { ...daily, time: ["09:00"] },
    { ...daily, every: 0 },
    { ...daily, every: 1.5 },
    { ...daily, every: 3651 },
    { ...daily, kind: "weekly", days: [] },
    { ...daily, kind: "weekly", days: [7] },
    { ...pr, space: "" },
    { ...pr, branch: [] },
    { ...pr, repo: "a/.." },
    { ...pr, repo: "a/b?other" },
  ]) {
    expect(() => validate({ ...fields, trigger })).toThrow();
  }
  for (const invalid of [
    { agent: "unknown" },
    { agent: ["pi"] },
    { cwd: "relative" },
    { prompt: " " },
    { stop: "\0" },
  ]) {
    expect(() => validate({ ...fields, ...invalid })).toThrow();
  }
});

test("presets pass model, effort, canonical URL and stop instructions as literal arguments", () => {
  const options = { ...fields, prompt: "-flag $(never run)", model: "model", effort: "high", stop: "Report once" };
  const url = "https://github.com/Example/Repo/pull/42";
  const task = options.prompt + "\n\nPull request: " + url + "\n\nStop when: " + options.stop;
  expect(command(fields)).toEqual(["codex", "--no-daemon", "exec", "--", fields.prompt]);
  expect(command(options, url)).toEqual([
    "codex",
    "--no-daemon",
    "exec",
    "--model",
    "model",
    "-c",
    'model_reasoning_effort="high"',
    "--",
    task,
  ]);
  expect(command({ ...options, agent: "pi" }, url)).toEqual([
    "pi",
    "--print",
    "--model",
    "model",
    "--thinking",
    "high",
    " " + task,
  ]);
  expect(command({ ...options, agent: "claude" }, url)).toEqual([
    "claude",
    "--print",
    "--model",
    "model",
    "--effort",
    "high",
    "--",
    task,
  ]);
});

test("custom argv substitutes once without a shell and requires placeholders for configured options", () => {
  const options = {
    ...fields,
    agent: "custom" as const,
    model: "a {effort}",
    effort: "high",
    prompt: "{model}\n$&",
    command: JSON.stringify(["local-tool", "--model={model}", "{effort}", "{prompt}"]),
  };
  expect(command(options)).toEqual(["local-tool", "--model=a {effort}", "high", "{model}\n$&"]);
  for (const argv of [
    [],
    [""],
    [1],
    ["run", 2],
    ["run", "a\0b"],
    ["{prompt}"],
    ["run", "{prompt}"],
    ["run", "{prompt}", "{model}"],
  ]) {
    expect(() => validate({ ...options, command: JSON.stringify(argv) })).toThrow();
  }
  expect(() => validate({ ...options, command: "program {prompt}" })).toThrow("JSON");
});

test("Pi receives a message, never a flag or file reference, and Codex never waits for stdin", () => {
  for (const prompt of ["plain", "--continue", "@private.txt", "-"]) {
    const argv = command({ ...fields, agent: "pi", prompt });
    expect(argv).toEqual(["pi", "--print", /^[-@]/.test(prompt) ? " " + prompt : prompt]);
  }
  expect(command({ ...fields, prompt: "-" }).at(-1)).toBe(" -");
});

test("a new schedule defaults to the local pane folder even when focus reports a different cwd", () => {
  const pane = { pane: "p1", tab: "tab1", terminal: "t1", cwd: fields.cwd };
  const view = panel({
    spaces: () => [{ id: pr.space, active: true, folder: "/project" }],
    focused: () => ({ ...pane, space: pr.space, cwd: "/different" }),
    panes: () => [pane],
  });
  view.edit({ notify() {} });
  expect(view.inputs.cwd.state.value()).toBe(fields.cwd);
});

test("a remote pane cannot supply a local PR checkout or schedule folder", () => {
  const pane = { pane: "p1", tab: "tab1", terminal: "peer/t1", cwd: "/remote" };
  const view = panel({
    spaces: () => [{ id: pr.space, active: true, folder: "/project" }],
    focused: () => ({ ...pane, space: pr.space }),
    panes: () => [pane],
  });
  const cx = { notify() {} };
  view.newPR(cx);
  expect(view.page.error).toContain("local terminal");
  view.edit(cx);
  expect(view.inputs.cwd.state.value()).toBe("/project");
});

test("switching schedules cannot retain stale repeat options or mutate the saved rule", async () => {
  const { store } = fixture();
  const saved = await store.save(
    undefined,
    { ...fields, trigger: { kind: "weekly", start: daily.start, time: daily.time, days: [1, 4] } },
    before,
  );
  const { form, initial } = draft("/other", saved);
  form.days.push(6);
  form.mode = "once";
  const updated = readForm(form, (key) => initial[key]);
  expect(updated.trigger).toEqual({ kind: "once", start: daily.start, time: daily.time });
  expect(updated.cwd).toBe(fields.cwd);
  expect(saved.trigger).toMatchObject({ days: [1, 4] });
  form.mode = "days";
  initial.every = " 3 ";
  expect(readForm(form, (key) => initial[key]).trigger).toEqual({ ...daily, every: 3 });
});

test("cycling and choosing an option share the same rule draft", () => {
  const view = panel({ spaces: () => [], home: () => fields.cwd });
  const cx = { notify() {} };
  view.edit(cx);
  const form = view.page;
  ok(form.kind === "form");
  const pick = (id: string, key?: string) => {
    const p = view.page;
    p.selection.reconcile(view.rows(p), p.at);
    view.pick(p, cx, id, key);
  };
  pick("agent", "right");
  expect(form.agent).toBe("pi");
  pick("agent");
  expect(view.page.kind).toBe("options");
  pick("custom");
  expect(view.page).toBe(form);
  expect(form.agent).toBe("custom");
  expect(view.rows(form).some((row) => row.id === "command")).toBe(true);
  pick("mode");
  pick("weekly");
  expect(view.page).toBe(form);
  expect(form.mode).toBe("weekly");
  expect(view.rows(form).some((row) => row.id === "days")).toBe(true);
});
