import { expect, test } from "bun:test";
import { posix, resolve } from "node:path";
import { frontend } from "./frontend";

// Check the emitted code, so type-only imports can cross mod boundaries.
// The native shipped_initial_descriptions test loads the actual bundled aliases.
const parser = new Bun.Transpiler({ loader: "js" });
const files = new Bun.Glob("{mods,frame,addons,shared}/**/*.{js,mjs,ts,mts}");
const sources = Array.from(files.scanSync({ cwd: resolve(import.meta.dir, "../defaults") }), (path) =>
  path.replaceAll("\\", "/"),
).filter((path) => !path.startsWith("mods/win98/art/") && !/\.d\.m?ts$/.test(path));

test.each(sources)("bundled module %s is type-checked and imports installed paths", (path) => {
  expect(path).toMatch(/\.m?ts$/);
  const local = path.startsWith("shared/") ? path.slice("shared/".length) : path.split("/").slice(2).join("/");
  for (const { path: specifier } of parser.scanImports(frontend(path))) {
    if (!specifier.startsWith(".")) continue;
    expect(specifier).toMatch(/\.m?js$/);
    expect(posix.join(posix.dirname(local), specifier)).not.toStartWith("../");
  }
});
