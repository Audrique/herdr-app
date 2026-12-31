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

function directImport(from: string, { to, runtime }: Edge) {
  if (owner(to) && owner(from) !== owner(to)) {
    return "Move the shared contract to defaults/types or the helper to defaults/shared.";
  }
  if (to.endsWith("/main.ts")) {
    return "Pass the fields or callbacks needed by the consumer from main.ts.";
  }
  if (runtime && (from === "frontend.ts" || from.startsWith("types/"))) {
    return "Keep wire contracts type-only. Put runtime helpers in defaults/shared.";
  }
}

const whistleDecisions = /^addons\/nix-whistle\/((focus|bindings|modes)\/|model\.ts$)/;
const pullData = /^mods\/prs\/(session|github|review)\//;
const pullState = /^mods\/prs\/(session|github|review|pages)\//;

function independentOfHost(path: string) {
  return (
    whistleDecisions.test(path) ||
    path.startsWith("addons/nix-whistle/publication/") ||
    path === "addons/nix-whistle/router.ts" ||
    path === "addons/nix-whistle-ui/ui.ts" ||
    path === "mods/machine-add/ssh/connections.ts" ||
    path === "mods/sheet-tabs/geometry.ts" ||
    path === "shared/desktop/machines.ts" ||
    path === "shared/projects/dialog/form.ts" ||
    path === "frame/settings/pages/herd/inventory.ts" ||
    /^shared\/input\/(focus|selection|shortcut|visual-lines)\.ts$/.test(path) ||
    pullState.test(path) ||
    /^shared\/automations\/(rules|calendar|rule-form|archive|metrics|run-info)\.ts$/.test(path) ||
    /^shared\/automations\/panel\/(pages|rule-list|form|details)\.ts$/.test(path)
  );
}

interface Boundary {
  from: (path: string) => boolean;
  avoid: RegExp;
  fix: string;
  runtimeOnly?: boolean;
}

const boundaries: Array<Boundary> = [
  {
    from: independentOfHost,
    avoid: /^(herdr|gpui-)/,
    fix: "Inject host operations at the entry point.",
    runtimeOnly: true,
  },
  {
    from: (path) => path.startsWith("shared/projects/") && path !== "shared/projects/dialog/editor.ts",
    avoid: /^shared\/projects\/dialog\/editor\.ts$/,
    fix: "Pass a captured project submission or a callback from the editor.",
  },
  {
    from: (path) => path.startsWith("shared/automations/"),
    avoid: /^shared\/automations\/panel\/view\.ts$/,
    fix: "Pass actions from the panel to the page that needs them.",
  },
  {
    from: (path) => pullData.test(path),
    avoid: /^mods\/prs\/pages\//,
    fix: "Return pull data and progress to the page. Keep page state out of the session.",
  },
  {
    from: (path) => pullState.test(path),
    avoid: /^mods\/prs\/render\//,
    fix: "Keep page state and measurements independent of rendering.",
  },
  {
    from: (path) => /^mods\/prs\/(github|review)\//.test(path),
    avoid: /^mods\/prs\/session\//,
    fix: "Pass checkout data from the session to the operation.",
  },
  {
    from: (path) => whistleDecisions.test(path) || pullState.test(path),
    avoid: /^shared\/whistle\/presentation\//,
    fix: "Keep shortcut text and the bar downstream of page and key decisions.",
  },
  {
    from: (path) => whistleDecisions.test(path),
    avoid: /^addons\/nix-whistle\/publication\//,
    fix: "Derive published labels from focus, modes and bindings.",
  },
];

export function violations(graph: ReadonlyMap<string, Array<Edge>>) {
  const issues: Array<string> = [];
  // Each boundary follows helpers and re-exports from its own starting set.
  for (const boundary of [undefined, ...boundaries]) {
    const checked = new Set<string>();
    const chain: Array<string> = [];
    function visit(path: string) {
      if (checked.has(path)) {
        const cycle = chain.indexOf(path);
        if (!boundary && cycle !== -1) {
          issues.push("Dependency cycle: " + [...chain.slice(cycle), path].join(" -> "));
        }
        return;
      }
      checked.add(path);
      chain.push(path);
      for (const edge of graph.get(path) ?? []) {
        if (boundary?.runtimeOnly && !edge.runtime) {
          continue;
        }
        if (!boundary) {
          const problem = directImport(path, edge);
          if (problem) {
            issues.push(path + " -> " + edge.to + ". " + problem);
          }
        } else if (boundary.avoid.test(edge.to)) {
          issues.push([...chain, edge.to].join(" -> ") + ". " + boundary.fix);
          continue;
        }
        visit(edge.to);
      }
      chain.pop();
    }
    for (const path of graph.keys()) {
      if (!boundary || boundary.from(path)) {
        visit(path);
      }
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
