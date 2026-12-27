import { workspaceCrates } from "./workspace";

export function violations(crates: ReadonlyMap<string, ReadonlySet<string>>) {
  const issues: Array<string> = [];
  for (const [owner, dependencies] of crates) {
    for (const name of dependencies) {
      if (/^r?quickjs(-|$)/.test(name) && owner !== "herdr-shell") {
        issues.push(owner + " -> " + name + ". Keep VM bindings in herdr-shell and supply a HostModule.");
        continue;
      }
      if (owner === "herdr-app") {
        continue;
      }
      const shell = owner === "herdr-shell";
      const peer = crates.has(name) && !(shell && name === "herdr-storage");
      const platform = shell ? /^gpui-pre-(platform|linux|macos|windows|apple|wgpu)$/ : /^gpui(-|$)/;
      if (peer || platform.test(name)) {
        issues.push(owner + " -> " + name + ". Connect these in herdr-app.");
      }
    }
  }
  return issues;
}

if (import.meta.main) {
  const issues = violations(workspaceCrates());
  if (issues.length) {
    console.error(issues.join("\n"));
    process.exitCode = 1;
  }
}
