import { isObject, isArray, parseJson } from "../../defaults/shared/json";
import assert from "node:assert/strict";
import inventory from "../../licenses/inventory.json";
import { createHash } from "node:crypto";
import { resolve } from "node:path";

process.chdir(resolve(import.meta.dir, "../.."));
const inputs = [
  ...new Set([...inventory.inputs, ...inventory.components.flatMap((component) => component.files)]),
].sort();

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
const workspaceNames = new Set<string>();
for (const pkg of workspace.packages) {
  assert(isObject(pkg) && typeof pkg.id === "string" && typeof pkg.name === "string", "invalid Cargo package");
  if (members.has(pkg.id)) {
    workspaceNames.add(pkg.name);
  }
}

function lockInputs(content: string): string {
  const lock: unknown = Bun.TOML.parse(content);
  assert(isObject(lock) && isArray(lock.package), "invalid lockfile");
  const entries: Array<string> = [];
  for (const entry of lock.package) {
    assert(isObject(entry), "invalid lockfile package");
    const { name, version, source, checksum } = entry;
    assert(
      typeof name === "string" &&
        typeof version === "string" &&
        (source === undefined || typeof source === "string") &&
        (checksum === undefined || typeof checksum === "string"),
      "invalid lockfile metadata",
    );
    if (source !== undefined || !workspaceNames.has(name)) {
      entries.push([name, version, source ?? "", checksum ?? ""].join("\t"));
    }
  }
  return entries.sort().join("\n");
}

function manifestInputs(content: string): string {
  let inPackage = false;
  return content
    .split("\n")
    .map((line) => {
      if (line.startsWith("[")) {
        inPackage = line === "[package]";
      }
      return inPackage && line.startsWith("version = ") ? 'version = "<workspace version>"' : line;
    })
    .join("\n");
}

const tool = process.env.CARGO_ABOUT ?? "cargo-about";
const version = Bun.spawnSync([tool, "--version"]);
if (version.exitCode !== 0 || version.stdout.toString().trim() !== "cargo-about 0.9.3") {
  throw new Error("Install cargo-about 0.9.3 (see licenses/README.md)");
}
const generated = Bun.spawnSync([tool, "generate", "--locked", "--fail", "scripts/release/notices.hbs"], {
  stdout: "pipe",
  stderr: "inherit",
});
if (generated.exitCode !== 0) {
  throw new Error("cargo-about failed");
}

let text =
  "Herdr third-party notices\n=========================\n" +
  "Regenerate with just notices. See licenses/README.md.\n\n";
for (const path of inputs) {
  // Normalize checkout line endings so the same check works on Windows.
  const content = (await Bun.file(path).text()).replaceAll("\r\n", "\n");
  const input = path === "Cargo.lock" ? lockInputs(content) : path === "Cargo.toml" ? manifestInputs(content) : content;
  const hash = createHash("sha256").update(input).digest("hex");
  text += `Input-SHA256: ${hash} ${path}\n`;
}
text += "\n" + generated.stdout.toString().replaceAll("\r\n", "\n");
for (const component of inventory.components) {
  text += `\n----------------------------------------------------------------------\n${component.name}\n${component.source}\n\n`;
  for (const path of component.files) {
    text += `--- ${path} ---\n${(await Bun.file(path).text()).replaceAll("\r\n", "\n").trim()}\n\n`;
  }
}
await Bun.write("THIRD-PARTY-NOTICES", text);
console.log("Wrote THIRD-PARTY-NOTICES");
