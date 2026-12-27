import { launchBrief, listBriefs, readBrief } from "../../../defaults/shared/automations/archive.ts";
import { afterEach, expect, test } from "bun:test";
import { execFileSync, spawnSync } from "node:child_process";
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";
import { transpileModule } from "../../../scripts/frontend/compiler";
import { briefPath, fromAnswer, instructions, parseBrief } from "../../../defaults/mods/automation-runner/brief.mts";
import {
  checkout,
  detail,
  list,
  location,
  prepare,
  publish,
} from "../../../defaults/mods/automation-runner/repository.mts";
import type { RunInfo } from "../../../defaults/types/artifacts.ts";

const roots: Array<string> = [];
afterEach(() => {
  for (const path of roots.splice(0)) {
    rmSync(path, { force: true, recursive: true });
  }
});
function fixture(init = true) {
  const dir = mkdtempSync(join(tmpdir(), "herdr briefs "));
  roots.push(dir);
  const root = join(dir, "agent-artifacts");
  if (init) {
    execFileSync("git", ["init", "-q", root]);
  }
  return { dir, root };
}

const run: RunInfo = {
  taskId: "flights",
  task: "Lisbon: return fares",
  id: "r2",
  started: Date.parse("2026-12-21T08:00:00.500Z"),
};
const first = { ...run, id: "r1", started: run.started - 86_400_000 };
const price = "metric: Fare\nvalue: 136\nunit: EUR\ntarget: 150\n";
const pathOf = (r: RunInfo) => briefPath(r.taskId, r.id, r.started);
const response = (r: RunInfo, measurement = "") =>
  [
    "Private command log",
    "BEGIN_BRIEF " + r.id,
    measurement + "# Brussels → Lisbon",
    "May",
    "## Conclusion",
    "The early flight is under target.",
    "## What changed",
    "The fare fell.",
    "## Evidence",
    "| Flight | Total |",
    "| --- | --- |",
    "| Morning | €136 |",
    "## Next check",
    "Confirm the baggage allowance.",
    "END_BRIEF " + r.id,
    "Private tail",
  ].join("\n");
function seed(root: string, r: RunInfo, metric = "", previous?: string) {
  const source = fromAnswer(response(r, metric), r, previous);
  mkdirSync(join(root, "scheduled", r.taskId), { recursive: true });
  writeFileSync(join(root, pathOf(r)), source);
  return source;
}

test("a missing or nested checkout is never created and a different project cannot be used", () => {
  const { root, dir } = fixture(false);
  expect(() => checkout(root)).toThrow(root);
  expect(existsSync(root)).toBeFalse();
  execFileSync("git", ["init", "-q", dir]);
  mkdirSync(root);
  expect(() => checkout(root)).toThrow(root);
  expect(() => checkout(dir)).toThrow("agent-artifacts");
  expect(() => checkout("../agent-artifacts")).toThrow("absolute");
  expect(existsSync(join(root, "scheduled"))).toBeFalse();
});

test("the configured checkout wins, otherwise use one local herdr-app sibling or the home default", () => {
  const { dir, root } = fixture(false);
  const config = join(dir, "spaces.json");
  expect(location(dir, "")).toBe(join(homedir(), "agent-artifacts"));
  const local = { folder: join(dir, "herdr-app") };
  writeFileSync(
    config,
    JSON.stringify([{ folder: "~/other" }, { folder: "~/remote/herdr-app", machine: "remote" }, local]),
  );
  expect(location(dir, "")).toBe(root);
  expect(() => checkout(location(dir, ""))).toThrow(root);
  writeFileSync(config, JSON.stringify([local, { folder: "~/another/herdr-app/" }]));
  expect(() => location(dir, "")).toThrow("HERDR_ARTIFACTS_DIR");
  writeFileSync(config, "invalid");
  expect(() => location(dir, "")).toThrow("spaces.json");
  expect(location(dir, root)).toBe(root);
});

test("one Markdown source contains run identity, evidence and no unrelated stdout", () => {
  const source = fromAnswer(response(run, price), run, first.id);
  const report = parseBrief(source);
  expect(report).toMatchObject({
    id: run.id,
    task: run.task,
    taskId: run.taskId,
    previous: "r1",
    path: "scheduled/flights/20261221T080000Z--r2.md",
    metric: { label: "Fare", unit: "EUR", value: 136, target: 150 },
    evidence: { columns: ["Flight", "Total"], rows: [["Morning", "€136"]] },
  });
  expect(source).not.toContain("Private");
  expect(source).not.toContain("BEGIN_BRIEF");
  expect(parseBrief(source.replaceAll("\n", "\r\n"))).toEqual(report);
  expect(parseBrief(fromAnswer(response(first), first)).metric).toBeUndefined();
});

test("incomplete or impersonated answers cannot select their destination or leak a transcript", () => {
  const text = response(run, price);
  for (const invalid of [
    "just stdout",
    instructions(run.id, false),
    response(first),
    text.replace("END_BRIEF", "missing"),
    text.replace("## Evidence", "## Other"),
    text.replace("metric:", "task_id: ../../x\nmetric:"),
    text.replace("unit: EUR", "unit: EUR\nvalue: 5"),
    text.replace("value: 136", "value: NaN"),
    text.replace("€136 |", "€136 | extra |"),
    text.replace("May", "a".repeat(65_537)),
  ]) {
    expect(() => fromAnswer(invalid, run)).toThrow();
  }
  expect(() => briefPath("../escape", "r1", 1)).toThrow();
  expect(() => briefPath(run.taskId, "bad/id", 1)).toThrow();
});

test("the archive includes untracked runs beyond Core history, separates duplicate names and survives renames", () => {
  const { root } = fixture();
  const old = Array.from({ length: 34 }, (_, i) => ({
    ...run,
    task: "Old name",
    id: "old-" + i,
    started: first.started - 1000 * i,
  }));
  for (const r of old) {
    seed(root, r);
  }
  seed(root, run);
  seed(root, { ...run, taskId: "other", id: "other", started: run.started + 86_400_000 });
  const all = list(root, undefined, 0),
    scoped = list(root, run.taskId, 0);
  expect(all.total).toBe(36);
  expect(all.items[0].taskId).toBe("other");
  expect(scoped.total).toBe(35);
  expect(scoped.items[0].task).toBe(run.task);
  expect(scoped.items[1].task).toBe("Old name");
  const page2 = list(root, run.taskId, scoped.items.length);
  expect([...scoped.items, ...page2.items].map((i) => i.path)).toEqual([run, ...old].map(pathOf));
  expect(prepare(root, { ...run, id: "new", started: run.started + 2000 })?.path).toBe(pathOf(run));
});

test("a delta requires the referenced earlier report, same metric and same unit", () => {
  const { root } = fixture();
  seed(root, run, price, first.id);
  expect(detail(root, pathOf(run)).comparison).toBeUndefined();
  seed(root, first, price.replace("EUR", "USD"));
  expect(detail(root, pathOf(run)).comparison).toBeUndefined();
  seed(root, first, price.replace("Fare", "Bag"));
  expect(detail(root, pathOf(run)).comparison).toBeUndefined();
  seed(root, first, price.replace("136", "168"));
  expect(detail(root, pathOf(run)).comparison).toBe(-32);
  const broken = join(root, pathOf(first));
  writeFileSync(broken, readFileSync(broken, "utf8").replace("task_id: flights", "task_id: other"));
  expect(list(root, undefined, 0)).toMatchObject({ skipped: 1, items: [{ id: run.id }] });
  expect(detail(root, pathOf(run)).comparison).toBeUndefined();
  expect(() => detail(root, pathOf(first))).toThrow("identity");
});

test.skipIf(process.platform === "win32")(
  "directory and file symlinks are never used as Briefs or destinations",
  () => {
    const { root, dir } = fixture();
    const outside = join(dir, "other");
    mkdirSync(outside);
    mkdirSync(join(root, "scheduled"));
    symlinkSync(outside, join(root, "scheduled", run.taskId));
    expect(() => prepare(root, run)).toThrow("Unsafe");
    expect(() => detail(root, "scheduled/../file.md")).toThrow();
    expect(() => detail(root, "scheduled/../" + pathOf(first).split("/").at(-1))).toThrow();
    expect(readdirSync(outside)).toEqual([]);
    const other = { ...run, taskId: "other" };
    prepare(root, other);
    const file = join(dir, "external.md");
    writeFileSync(file, fromAnswer(response(other), other));
    symlinkSync(file, join(root, pathOf(other)));
    expect(list(root, undefined, 0).items).toEqual([]);
    expect(() => detail(root, pathOf(other))).toThrow();
    expect(() => publish(root, other, readFileSync(file, "utf8"))).toThrow();
  },
);

test("publication is create-only and an identical late result is harmless", () => {
  const { root } = fixture();
  expect(prepare(root, run)).toBeUndefined();
  const text = fromAnswer(response(run), run);
  publish(root, run, text);
  publish(root, run, text);
  expect(() => publish(root, run, text.replace("May", "June"))).toThrow();
  expect(() => prepare(root, run)).toThrow("already");
  expect(readFileSync(join(root, pathOf(run)), "utf8")).toBe(text);
  expect(readdirSync(join(root, "scheduled", run.taskId))).toEqual(["20261221T080000Z--r2.md"]);
});

function installHelper(dir: string) {
  mkdirSync(dir, { recursive: true });
  for (const file of ["brief", "repository", "artifacts"]) {
    writeFileSync(join(dir, file + ".mjs"), transpileModule("mods/automation-runner/" + file + ".mts"));
  }
}

test.each(["node", "bun"])("the panel reads the installed %s helper's list and detail replies", async (runtime) => {
  const { root, dir } = fixture();
  seed(root, first, price);
  const path = pathOf(first);
  installHelper(join(dir, "mods/automation-runner"));
  const host = {
    appHome: () => dir,
    exec: async (_program: string, args: Array<string>) => {
      const result = spawnSync(runtime, args, { env: { ...process.env, HERDR_ARTIFACTS_DIR: root }, encoding: "utf8" });
      return { code: result.status ?? 1, stderr: result.stderr, stdout: result.stdout };
    },
  };
  expect(await listBriefs(host, first.taskId, 0)).toEqual(list(root, first.taskId, 0));
  expect(await readBrief(host, path)).toEqual(detail(root, path));
  const result = await host.exec(runtime, [
    join(dir, "mods/automation-runner/artifacts.mjs"),
    "query",
    JSON.stringify({ action: "prepare", run: { id: first.id } }),
  ]);
  expect(result.code).toBe(78);
  expect(result.stderr).toContain("Invalid artifact operation");
});

test("a fresh helper streams output, passes the prior file by reference and saves only a successful marked answer", () => {
  const { root, dir } = fixture();
  const prior = seed(root, first, price);
  installHelper(dir);
  const env = { ...process.env, HERDR_ARTIFACTS_DIR: root, HERDR_PREVIOUS_BRIEF: "untrusted" };
  const prepared = execFileSync(
    process.execPath,
    [join(dir, "artifacts.mjs"), "query", JSON.stringify({ action: "prepare", run })],
    { env, encoding: "utf8" },
  );
  const { prefix, instructions } = launchBrief(join(dir, "artifacts.mjs"), run, JSON.parse(prepared));
  expect(instructions).toContain("BEGIN_BRIEF " + run.id);
  expect(instructions).not.toContain(prior);
  const agent = join(dir, "agent.mjs");
  writeFileSync(
    agent,
    [
      'import { readFileSync } from "node:fs";',
      'if(readFileSync(process.env.HERDR_PREVIOUS_BRIEF,"utf8")!==' + JSON.stringify(prior) + ") process.exit(12);",
      "console.log(process.argv[2]);process.exitCode=Number(process.argv[3]);",
    ].join("\n"),
  );
  const act = (output: string, code = 0) =>
    spawnSync(prefix[0], [...prefix.slice(1), process.execPath, agent, output, String(code)], {
      cwd: dir,
      env,
      encoding: "utf8",
    });
  expect(act(response(run), 7).status).toBe(7);
  expect(act("sensitive log").status).toBe(78);
  expect(existsSync(join(root, pathOf(run)))).toBeFalse();
  const finished = act(response(run));
  expect(finished.stderr).toBe("");
  expect(finished.status).toBe(0);
  expect(finished.stdout).toContain("Private command log");
  const saved = readFileSync(join(root, pathOf(run)), "utf8");
  expect(saved).toBe(fromAnswer(response(run), run, first.id));
  expect(execFileSync("git", ["-C", root, "ls-files"], { encoding: "utf8" })).toBe("");
  expect(execFileSync("git", ["-C", root, "remote"], { encoding: "utf8" })).toBe("");
});
