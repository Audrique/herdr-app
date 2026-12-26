import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { isObject, isArray } from "../../defaults/shared/json";

const root = resolve(import.meta.dir, "../..");

function documentedRecipes(text: string) {
  const names = new Set<string>();
  function code(block: string) {
    for (const line of block.split("\n")) {
      const match = line.trim().match(/^(?:nix develop .*?-c )?just (\w[\w-]*)\b/);
      if (match) {
        names.add(match[1]);
      }
    }
    return block;
  }
  Bun.markdown.render(text, { code, codespan: code });
  return names;
}

function just(...args: Array<string>) {
  const run = Bun.spawnSync(["just", "--color", "never", ...args], { cwd: root });
  if (run.exitCode !== 0) {
    throw new Error(`just ${args.join(" ")}: ${run.stderr.toString()}`);
  }
  return (run.stdout.toString() + run.stderr.toString()).trim();
}

test("only direct commands in code spans and blocks name recipes", () => {
  const text = [
    "Just run `just test-ui --prs`. It checks more than just the list.",
    "`type -a node just biome` and `just --list`",
    "```sh",
    "nix develop .#ui -c just unknown-recipe",
    "just setup   # once per checkout",
    "```",
  ].join("\n");
  expect([...documentedRecipes(text)]).toEqual(["test-ui", "unknown-recipe", "setup"]);
});

test.if(process.platform === "linux")("setup and contributor guides name real Linux recipes", () => {
  const available = new Set(just("--summary").split(/\s+/));
  const files = [
    "README.md",
    "DEVELOPMENT.md",
    "AGENTS.md",
    ...new Bun.Glob(".agents/**/*.md").scanSync({ cwd: root, dot: true }),
  ];
  for (const file of files) {
    for (const recipe of documentedRecipes(readFileSync(resolve(root, file), "utf8"))) {
      expect(available.has(recipe), `${file}: just ${recipe} is missing`).toBe(true);
    }
  }
});

// Inspect the resolved plans. Running them here would recurse into this test.
function plan(name: string) {
  return just("--dry-run", name).split("\n");
}

function checkSteps(source: string) {
  const workflow: unknown = Bun.YAML.parse(source);
  if (!isObject(workflow) || !isObject(workflow.jobs)) {
    throw new Error("Missing workflow jobs");
  }
  const platform = workflow.jobs["platform-tests"];
  if (!isObject(platform) || !isArray(platform.steps)) {
    throw new Error("Missing native CI steps");
  }
  return platform.steps.filter(
    (step) =>
      isObject(step) &&
      typeof step.run === "string" &&
      step.run.trim() === "just check" &&
      step.if === "runner.os == 'Linux'",
  );
}

test.if(process.platform === "linux")(
  "native CI runs the same Linux check, with lint and test commands once each",
  () => {
    const ci = readFileSync(resolve(root, ".github/workflows/ci.yml"), "utf8");
    expect(checkSteps(ci)).toHaveLength(1);
    expect(checkSteps(ci.replace("run: just check", "run: just test"))).toHaveLength(0);
    const check = plan("check");
    const commands = new Set([...plan("lint"), ...plan("test")]);
    for (const command of commands) {
      expect(
        check.filter((line) => line === command),
        `just check should run once: ${command}`,
      ).toHaveLength(1);
    }
  },
);
