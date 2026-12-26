import { posix, resolve } from "node:path";
import { readFileSync } from "node:fs";

const parser = new Bun.Transpiler({ loader: "ts" });
const sources = new Bun.Glob("{addons,frame,mods,shared}/**/*.{js,mjs,ts,mts}");
const defaults = resolve(import.meta.dir, "../../defaults");
const hostModules = new Set(["herdr", "gpui-kit", "gpui-base", "gpui-shell", "gpui-fps"]);
export function frontendSources() {
  return Array.from(sources.scanSync({ cwd: defaults }), (path) => path.replaceAll("\\", "/"))
    .filter((path) => !/\.d\.m?ts$/.test(path))
    .sort();
}

export function emitted(path: string) {
  if (!/\.m?ts$/.test(path)) {
    throw new Error(`${path}: use TypeScript for bundled code`);
  }
  return path.replace(/ts$/, "js");
}

export function sharedHelpers(files: Iterable<string>) {
  const helpers = new Map<string, string>();
  for (const source of files) {
    if (source.startsWith("shared/")) {
      const name = posix.basename(source);
      if (helpers.has(name)) {
        throw new Error(`Duplicate shared module ${name}: ${helpers.get(name)} and ${source}`);
      }
      helpers.set(name, source);
    }
  }
  return helpers;
}

// Resolve in the installed directory, where QuickJS cannot reach another mod.
// A helper's own imports must travel with it, including on an incremental build.
export function planBundle(modules: ReadonlyMap<string, string>, entries = new Map<string, string>()) {
  const installed = new Map<string, string>();
  const helpers = sharedHelpers(modules.keys());
  const dependencies = new Map<string, Array<string>>();
  for (const [source, code] of modules) {
    if (!source.startsWith("shared/") && source.endsWith("/main.js")) {
      installed.set(source, source);
    }
    dependencies.set(
      source,
      parser.scanImports(code).map(({ path }) => path),
    );
  }
  for (const [dest, source] of entries) {
    if (installed.has(dest) || !modules.has(source) || (source !== dest && modules.has(dest))) {
      throw new Error(`Invalid entry ${dest} from ${source}`);
    }
    installed.set(dest, source);
  }

  // Map iteration visits new entries once, even for cyclic imports.
  for (const [dest, source] of installed) {
    const home = dest.split("/").slice(0, 2).join("/");
    const node = source.endsWith(".mjs");
    for (const specifier of dependencies.get(source) ?? []) {
      if (node ? specifier.startsWith("node:") : hostModules.has(specifier)) {
        continue;
      }
      const path = posix.join(posix.dirname(dest), specifier);
      if (
        !/^\.{1,2}\//.test(specifier) ||
        specifier.includes("\\") ||
        !path.startsWith(home + "/") ||
        !path.endsWith(node ? ".mjs" : ".js")
      ) {
        throw new Error(`${dest}: invalid runtime import ${specifier}`);
      }
      const name = path.slice(home.length + 1);
      const local = posix.join(posix.dirname(source), specifier);
      const helper = helpers.get(name);
      const target = modules.has(local) ? local : helper;
      if (!target || (!target.startsWith(home + "/") && target !== helper)) {
        throw new Error(`${dest}: missing local or shared module ${specifier}`);
      }
      const previous = installed.get(path) ?? (modules.has(path) ? path : undefined);
      if (previous && previous !== target) {
        throw new Error(`${path}: ${previous} shadows ${target}`);
      }
      installed.set(path, target);
    }
  }
  return installed;
}

export function installedModules(modules: ReadonlyMap<string, string>) {
  // Node entry points are launched as processes, outside the QuickJS import graph.
  const entries = new Map<string, string>();
  for (const helper of ["addons/nix-browser/preview.mjs", "mods/automation-runner/artifacts.mjs"]) {
    entries.set(helper, helper);
  }
  for (const action of ["create", "edit", "remove", "session"]) {
    entries.set(`addons/nix-space-${action}/main.js`, "shared/project-dialog.js");
  }
  const installed = planBundle(modules, entries);
  const used = new Set(installed.values());
  for (const file of modules.keys()) {
    if (!used.has(file)) {
      throw new Error(`Unused bundled module ${file}`);
    }
  }
  return installed;
}

// Focused tests can discover runtime imports before compiling any view.
// bundle.test.ts compares this index with the emitted JavaScript graph.
export function bundle(outDir?: string) {
  const modules = new Map<string, string>();
  for (const path of frontendSources()) {
    const file = emitted(path);
    const input = outDir === undefined ? resolve(defaults, path) : resolve(outDir, file);
    modules.set(file, readFileSync(input, "utf8"));
  }
  return installedModules(modules);
}
