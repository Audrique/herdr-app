import assert from "node:assert/strict";
import { isObject, isArray, parseJson } from "../../../defaults/shared/json";

// Cargo reports the package name even when a manifest renames a dependency.
// Include test, build and target-specific edges, including those inactive here.
export function workspaceCrates() {
  const metadata = Bun.spawnSync(["cargo", "metadata", "--no-deps", "--format-version", "1", "--locked"]);
  if (metadata.exitCode !== 0) {
    throw new Error(metadata.stderr.toString());
  }
  const workspace = parseJson(metadata.stdout.toString());
  assert(
    isObject(workspace) && isArray(workspace.packages) && isArray(workspace.workspace_members),
    "invalid Cargo metadata",
  );
  const members = new Set(workspace.workspace_members);
  const crates = new Map<string, Set<string>>();
  for (const pkg of workspace.packages) {
    assert(
      isObject(pkg) && typeof pkg.id === "string" && typeof pkg.name === "string" && isArray(pkg.dependencies),
      "invalid Cargo package",
    );
    if (!members.has(pkg.id)) {
      continue;
    }
    const dependencies = new Set<string>();
    for (const dep of pkg.dependencies) {
      assert(isObject(dep) && typeof dep.name === "string", "invalid Cargo dependency");
      dependencies.add(dep.name);
    }
    crates.set(pkg.name, dependencies);
  }
  assert(crates.size === members.size && crates.size > 0, "missing workspace packages");
  return crates;
}
