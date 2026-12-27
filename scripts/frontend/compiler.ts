import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import ts from "typescript";

const root = resolve(import.meta.dir, "../..");

function project(configPath: string) {
  const config = ts.getParsedCommandLineOfConfigFile(
    resolve(root, configPath),
    {},
    {
      ...ts.sys,
      onUnRecoverableConfigFileDiagnostic(error) {
        throw new Error(ts.flattenDiagnosticMessageText(error.messageText, "\n"));
      },
    },
  );
  if (!config || config.errors.length) {
    throw new Error(`Invalid frontend project ${configPath}`);
  }
  return config;
}

export const frontendProjects = ["tsconfig.views.json", "tsconfig.browser.json"];
const [viewProject, helpers] = frontendProjects.map(project);
export { viewProject, helpers };

// Many fixtures mount the same view with different hosts. Reuse emitted
// source, never the evaluated module or a host's mutable state.
const compiled = new Map<string, { source: string; code: string }>();

export function transpileModule(path: string, contents?: string) {
  const fileName = resolve(root, "defaults", path);
  const { options: compilerOptions, fileNames } = fileName.endsWith(".mts") ? helpers : viewProject;
  if (!fileNames.includes(fileName.replaceAll("\\", "/"))) {
    throw new Error(`${path} is missing from its frontend project`);
  }
  const source = contents ?? readFileSync(fileName, "utf8");
  const previous = compiled.get(fileName);
  if (previous?.source === source) {
    return previous.code;
  }
  const code = ts.transpileModule(source, { fileName, compilerOptions }).outputText;
  compiled.set(fileName, { source, code });
  return code;
}
