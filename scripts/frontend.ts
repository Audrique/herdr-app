import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import ts from "typescript";

// The view harnesses replace imports with stub hosts before calling new Function.
// Compile on demand so a focused Bun test never depends on old build output.
// The full project is type-checked by both just typecheck and the Cargo build.
const root = resolve(import.meta.dir, "..");

function project(configPath: string) {
  const config = ts.readConfigFile(resolve(root, configPath), ts.sys.readFile);
  if (config.error) throw new Error(ts.flattenDiagnosticMessageText(config.error.messageText, "\n"));
  return ts.parseJsonConfigFileContent(config.config, ts.sys, root);
}
const views = project("tsconfig.json");
const helpers = project("tsconfig.browser.json");

export function frontend(path: string) {
  const fileName = resolve(root, "defaults", path);
  const { options: compilerOptions, fileNames } = fileName.endsWith(".mts") ? helpers : views;
  if (!fileNames.includes(fileName.replaceAll("\\", "/")))
    throw new Error(`${path} is missing from its frontend project`);
  return ts.transpileModule(readFileSync(fileName, "utf8"), { fileName, compilerOptions }).outputText;
}
