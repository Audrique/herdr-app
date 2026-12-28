import { expect, test } from "bun:test";
import { copyFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import assert from "node:assert/strict";
import { isObject, isArray, parseJson } from "../../defaults/shared/json";

const root = resolve(import.meta.dir, "../..");
const examples = [
  "defaults/mods/example/main.ts",
  "defaults/mods/automation-runner/example.mts",
  "scripts/tool.ts",
  "tests/frontend/input/example.test.ts",
];

function lint(cwd: string, source: string) {
  for (const path of examples) {
    mkdirSync(dirname(join(cwd, path)), { recursive: true });
    writeFileSync(join(cwd, path), source);
  }
  const result = Bun.spawnSync([process.execPath, "run", "lint", "--format", "json"], { cwd });
  const report = parseJson(result.stdout.toString());
  assert(isObject(report) && isArray(report.diagnostics), result.stderr.toString());
  const violations = report.diagnostics.map((item) => {
    assert(isObject(item) && typeof item.filename === "string" && typeof item.code === "string");
    return [item.filename.replaceAll("\\", "/"), item.code];
  });
  return { exit: result.exitCode, violations };
}

test("the pinned lint command checks views, Node helpers, tools and tests with type information", () => {
  // The fixture inherits this checkout's installed tools without touching production sources.
  const cwd = mkdtempSync(join(root, ".herdr-lint-"));
  try {
    for (const file of [
      "package.json",
      "oxlint.config.ts",
      "tsconfig.json",
      "tsconfig.views.json",
      "tsconfig.node.json",
      "tsconfig.tools.json",
    ]) {
      copyFileSync(join(root, file), join(cwd, file));
    }
    const clean = lint(
      cwd,
      `
      export async function label(value: unknown): Promise<string> {
        if(typeof value !== "string"){throw new Error("expected a label");}
        return await Promise.resolve(value);
      }
    `,
    );
    expect(clean).toEqual({ exit: 0, violations: [] });
    const broken = lint(
      cwd,
      `
      export const label=(value:unknown)=>value as string;
      Promise.resolve("unobserved");
      export const count:number="invalid";
      export const unusedInput=(name:string)=>42;
    `,
    );
    expect(broken.exit).not.toBe(0);
    for (const path of examples) {
      for (const rule of ["no-floating-promises", "no-unsafe-type-assertion", "TS2322", "TS6133"]) {
        expect(broken.violations).toContainEqual([path, `typescript(${rule})`]);
      }
    }
  } finally {
    rmSync(cwd, { recursive: true, force: true });
  }
}, 60_000);
