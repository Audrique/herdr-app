import { expect, test } from "bun:test";
import { relative, resolve } from "node:path";
import ts from "typescript";
import { viewProject } from "./compiler";

const root = resolve(import.meta.dir, "../..");
const api = resolve(root, "api/gpui-kit.d.ts");

// A Context expires when its host call returns. AsyncContext has the same
// methods, so assignability alone cannot catch an event captured by a task.
function eventCaptures(program: ts.Program, file: ts.SourceFile) {
  const checker = program.getTypeChecker();
  const captures: Array<string> = [];
  function inspect(node: ts.Node, task?: ts.Node) {
    if (
      ts.isFunctionLike(node) &&
      ts.canHaveModifiers(node) &&
      ts.getModifiers(node)?.some((m) => m.kind === ts.SyntaxKind.AsyncKeyword)
    ) {
      task = node;
    }
    if (task && ts.isIdentifier(node)) {
      const declaration = checker.getSymbolAtLocation(node)?.valueDeclaration;
      if (
        declaration &&
        declaration.getSourceFile() === file &&
        declaration.pos < task.pos &&
        (ts.isParameter(declaration) || ts.isVariableDeclaration(declaration))
      ) {
        const type = checker.getTypeAtLocation(node).getSymbol();
        if (type?.name === "Context" && type.declarations?.some((d) => resolve(d.getSourceFile().fileName) === api)) {
          const { line } = file.getLineAndCharacterOfPosition(node.getStart());
          captures.push(`${relative(root, file.fileName)}:${line + 1} — use the task context instead of ${node.text}`);
        }
      }
    }
    ts.forEachChild(node, (child) => inspect(child, task));
  }
  inspect(file);
  return captures;
}

test("view tasks never close over a GPUI event context", () => {
  const { fileNames, options } = viewProject;
  const program = ts.createProgram(fileNames, options);
  const views = program.getSourceFiles().filter((file) => !file.isDeclarationFile);
  expect(views.flatMap((file) => eventCaptures(program, file))).toEqual([]);
}, 30_000);

test("only the captured event is rejected, even when imported under another name", () => {
  const name = resolve(root, "defaults/event.ts");
  const source = `import type { Context as Handler, AsyncContext } from "gpui-kit";
    export function click(event: Handler, owner: AsyncContext) {
      event.spawn(async (task) => {
        await Promise.resolve();
        event.notify();
        task.notify();
        owner.notify();
      });
    }`;
  const { options } = viewProject;
  const host = ts.createCompilerHost(options);
  const read = host.readFile;
  host.readFile = (file) => (resolve(file) === name ? source : read(file));
  const program = ts.createProgram([api, name], options, host);
  const file = program.getSourceFile(name);
  if (!file) {
    throw new Error("Missing test view");
  }
  expect(program.getSemanticDiagnostics(file)).toEqual([]);
  expect(eventCaptures(program, file)).toEqual([`${relative(root, name)}:5 — use the task context instead of event`]);
});
