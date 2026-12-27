import { readFileSync } from "node:fs";
import { relative, resolve } from "node:path";
import ts from "typescript";
import { helpers, transpileModule, viewProject } from "./compiler";

const root = resolve(import.meta.dir, "../../defaults");
const local = (file: string) => relative(root, file).replaceAll("\\", "/");
const imports = (source: string) =>
  new Set(ts.preProcessFile(source, true, true).importedFiles.map(({ fileName }) => fileName));

interface Edge {
  to: string;
  runtime: boolean;
}

// Type-only edges count for cycles. For host access, use what QuickJS will
// load: even an empty import in the emitted JavaScript runs the module.
export function dependencies(path: string, source: string): Array<Edge> {
  const { options } = path.endsWith(".mts") ? helpers : viewProject;
  const runtime = imports(transpileModule(path, source));
  return [...imports(source)].map((name) => {
    const file = ts.resolveModuleName(name, resolve(root, path), options, ts.sys).resolvedModule?.resolvedFileName;
    return { to: file && name.startsWith(".") ? local(file) : name, runtime: runtime.has(name) };
  });
}

const owner = (path: string) => /^(?:addons|mods|frame)\/[^/]+/.exec(path)?.[0];

const pullData = /^mods\/prs\/(session|github|review)\//;
const pullPages = "mods/prs/pages/";

function boundary(from: string, to: string) {
  if (owner(to) && owner(from) !== owner(to)) {
    return "Move the shared contract to defaults/types or the helper to defaults/shared.";
  }
  if (from.startsWith("shared/automations/") && to === "shared/automations/panel/view.ts") {
    return "Pass actions from the panel to the page that needs them.";
  }
  if (to.endsWith("/main.ts")) {
    return "Pass the fields or callbacks needed by the consumer from main.ts.";
  }
  if (pullData.test(from) && to.startsWith(pullPages)) {
    return "Return pull data and progress to the page. Keep page state out of the session.";
  }
  if ((pullData.test(from) || from.startsWith(pullPages)) && to.startsWith("mods/prs/render/")) {
    return "Keep page state and measurements independent of rendering.";
  }
  if (/^mods\/prs\/(github|review)\//.test(from) && to.startsWith("mods/prs/session/")) {
    return "Pass checkout data from the session to the operation.";
  }
  if (/^addons\/nix-whistle\/(focus|bindings|modes)\//.test(from) && to.startsWith("addons/nix-whistle/publication/")) {
    return "Derive published labels from focus, modes and bindings.";
  }
}

function isolated(path: string) {
  return (
    path === "addons/nix-whistle/router.ts" ||
    path === "addons/nix-whistle-ui/ui.ts" ||
    path === "mods/machine-add/ssh/connections.ts" ||
    /^shared\/input\/(selection|shortcut|visual-lines)\.ts$/.test(path) ||
    pullData.test(path) ||
    path.startsWith(pullPages) ||
    /^shared\/automations\/(rules|calendar|rule-form|archive|metrics|run-info)\.ts$/.test(path) ||
    /^shared\/automations\/panel\/(pages|rule-list|form|details)\.ts$/.test(path)
  );
}

export function violations(graph: ReadonlyMap<string, Array<Edge>>) {
  const issues: Array<string> = [];
  const checked = new Set<string>();
  const chain: Array<string> = [];
  function visit(path: string, pure: boolean) {
    const cycle = chain.indexOf(path);
    if (cycle !== -1) {
      issues.push("Dependency cycle: " + [...chain.slice(cycle), path].join(" -> "));
      return;
    }
    const key = (pure ? "runtime:" : "source:") + path;
    if (checked.has(key)) {
      return;
    }
    checked.add(key);
    chain.push(path);
    for (const { to, runtime } of graph.get(path) ?? []) {
      if (pure && !runtime) {
        continue;
      }
      if (pure && /^(herdr|gpui-)/.test(to)) {
        issues.push([...chain, to].join(" -> ") + ". Inject host operations at the entry point.");
      } else if (!pure) {
        const problem = boundary(path, to);
        if (problem) {
          issues.push(path + " -> " + to + ". " + problem);
        }
      }
      visit(to, pure);
    }
    chain.pop();
  }
  for (const path of graph.keys()) {
    visit(path, false);
    if (isolated(path)) {
      visit(path, true);
    }
  }
  return issues;
}

if (import.meta.main) {
  const graph = new Map<string, Array<Edge>>();
  for (const file of [...viewProject.fileNames, ...helpers.fileNames]) {
    const path = local(file);
    if (!path.startsWith("../")) {
      graph.set(path, dependencies(path, readFileSync(file, "utf8")));
    }
  }
  const issues = violations(graph);
  if (issues.length) {
    console.error(issues.join("\n"));
    process.exitCode = 1;
  }
}
