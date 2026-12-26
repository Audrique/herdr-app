import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import ts from "typescript";

// The view harnesses replace imports with stub hosts before calling new Function.
// Compile on demand so a focused Bun test never depends on old build output.
// The full project is type-checked by both just typecheck and the Cargo build.
const root = resolve(import.meta.dir, "..");

function project(configPath: string) {
  const config = ts.readConfigFile(resolve(root, configPath), ts.sys.readFile);
  if (config.error) {
    throw new Error(ts.flattenDiagnosticMessageText(config.error.messageText, "\n"));
  }
  return ts.parseJsonConfigFileContent(config.config, ts.sys, root);
}
const views = project("tsconfig.json");
const helpers = project("tsconfig.browser.json");
// Many fixtures mount the same view with different hosts. Reuse emitted
// source, never the evaluated module or a host's mutable state.
const compiled = new Map<string, { source: string; code: string }>();

export function frontend(path: string) {
  const fileName = resolve(root, "defaults", path);
  const { options: compilerOptions, fileNames } = fileName.endsWith(".mts") ? helpers : views;
  if (!fileNames.includes(fileName.replaceAll("\\", "/"))) {
    throw new Error(`${path} is missing from its frontend project`);
  }
  const source = readFileSync(fileName, "utf8");
  const previous = compiled.get(fileName);
  if (previous?.source === source) {
    return previous.code;
  }
  const code = ts.transpileModule(source, { fileName, compilerOptions }).outputText;
  compiled.set(fileName, { source, code });
  return code;
}
