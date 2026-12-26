import ts from "typescript";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";

// Match `typings.rs`'s `EDITOR_CONFIG` lib (`ES2022`, not DOM, because DOM
// collides with `gpui-kit.d.ts`'s `console`/`localStorage`/`sessionStorage`),
// while keeping `strictNullChecks: true` and `strictFunctionTypes: true`.
export const COMPILER_OPTIONS: ts.CompilerOptions = {
  target: ts.ScriptTarget.ES2022,
  module: ts.ModuleKind.ESNext,
  moduleResolution: ts.ModuleResolutionKind.Bundler,
  lib: ["lib.es2022.d.ts"],
  strict: true,
  noEmit: true,
  skipLibCheck: true,
};

// Minimal ambient declarations for web globals referenced by `url` / `crypto`
// without pulling in all of `lib.dom.d.ts` (which collides with `gpui-kit.d.ts`).
export const RUNTIME_BUILTINS_DTS = `
declare interface Crypto { getRandomValues<T extends ArrayBufferView>(array: T): T; randomUUID(): string; }
declare class URL { constructor(url: string, base?: string); href: string; search: string; }
declare class URLSearchParams { constructor(init?: string); get(name: string): string | null; }
`;

export const API_FILES: ReadonlyArray<string> = ["/gpui-kit.d.ts", "/herdr.d.ts"];
export function isApiDeclaration(declaration: ts.Declaration): boolean {
  return API_FILES.includes(declaration.getSourceFile().fileName);
}

const TS_LIB_DIR = dirname(require.resolve("typescript/lib/lib.es2022.d.ts"));

const libCache = new Map<string, ts.SourceFile>();

function getLibSourceFile(fileName: string): ts.SourceFile | undefined {
  const cached = libCache.get(fileName);
  if (cached) {
    return cached;
  }
  const fullPath = fileName.startsWith("/") ? fileName : join(TS_LIB_DIR, fileName);
  try {
    const content = readFileSync(fullPath, "utf8");
    const sf = ts.createSourceFile(fileName, content, ts.ScriptTarget.ES2022, true);
    libCache.set(fileName, sf);
    return sf;
  } catch {
    return undefined;
  }
}

const virtualSfCache = new Map<string, { text: string; sf: ts.SourceFile }>();

function getOrParseVirtualSourceFile(name: string, text: string): ts.SourceFile {
  const cached = virtualSfCache.get(name);
  if (cached && cached.text === text) {
    return cached.sf;
  }
  const sf = ts.createSourceFile(name, text, ts.ScriptTarget.ES2022, true);
  virtualSfCache.set(name, { text, sf });
  return sf;
}

export function createVirtualHost(files: Map<string, string>): ts.CompilerHost {
  const sourceFiles = new Map<string, ts.SourceFile>();
  for (const [name, text] of files) {
    sourceFiles.set(name, getOrParseVirtualSourceFile(name, text));
  }

  return {
    getSourceFile(fileName) {
      return sourceFiles.get(fileName) ?? getLibSourceFile(fileName);
    },
    writeFile() {},
    getDefaultLibFileName: () => "lib.es2022.d.ts",
    getDefaultLibLocation: () => TS_LIB_DIR,
    useCaseSensitiveFileNames: () => true,
    getCanonicalFileName: (f) => f,
    getCurrentDirectory: () => "/",
    getNewLine: () => "\n",
    fileExists(fileName) {
      if (sourceFiles.has(fileName)) {
        return true;
      }
      return getLibSourceFile(fileName) !== undefined;
    },
    readFile(fileName) {
      return files.get(fileName);
    },
    getDirectories: () => [],
  };
}

export function wrapHerdrModule(herdrDts: string): string {
  const body = herdrDts
    .replaceAll("\r\n", "\n")
    .split("\n")
    .map((line) => (line.length > 0 ? `  ${line}` : ""))
    .join("\n");
  return `declare module "herdr" {\n${body}\n}\n`;
}

export function formatDiagnostic(d: ts.Diagnostic): string {
  return ts.flattenDiagnosticMessageText(d.messageText, "\n  ");
}

export function createStandaloneProgram(kitDts: string, herdrDts: string, oldProgram?: ts.Program): ts.Program {
  const files = new Map<string, string>([
    ["/runtime-builtins.d.ts", RUNTIME_BUILTINS_DTS],
    ["/gpui-kit.d.ts", kitDts.replaceAll("\r\n", "\n")],
    ["/herdr.d.ts", wrapHerdrModule(herdrDts)],
  ]);
  return ts.createProgram(
    [...files.keys()],
    { ...COMPILER_OPTIONS, skipLibCheck: false },
    createVirtualHost(files),
    oldProgram,
  );
}

let cachedOldKey: { kit: string; herdr: string; prog: ts.Program; diags: Set<string> } | null = null;

export function getOrCreateOldCache(kit: string, herdr: string) {
  if (cachedOldKey && cachedOldKey.kit === kit && cachedOldKey.herdr === herdr) {
    return cachedOldKey;
  }
  const prog = createStandaloneProgram(kit, herdr);
  const diags = collectBundleDiagnostics(prog);
  cachedOldKey = { kit, herdr, prog, diags };
  return cachedOldKey;
}

export function collectBundleDiagnostics(prog: ts.Program): Set<string> {
  const out = new Set<string>();
  for (const fileName of API_FILES) {
    const sf = prog.getSourceFile(fileName);
    if (!sf) {
      continue;
    }
    for (const d of ts.getPreEmitDiagnostics(prog, sf)) {
      out.add(`${fileName.slice(1)}: TS${d.code}: ${formatDiagnostic(d)}`);
    }
  }
  return out;
}

export function moduleSymbol(checker: ts.TypeChecker, specifier: string): ts.Symbol | undefined {
  return checker.getAmbientModules().find((m) => {
    const name = m.getName();
    return name === `"${specifier}"` || name === `'${specifier}'` || name === specifier;
  });
}

export function resolveAliased(checker: ts.TypeChecker, sym: ts.Symbol): ts.Symbol {
  return sym.flags & ts.SymbolFlags.Alias ? checker.getAliasedSymbol(sym) : sym;
}

export function hasModifier(node: ts.Node, kind: ts.SyntaxKind): boolean {
  if (!ts.canHaveModifiers(node)) {
    return false;
  }
  return ts.getModifiers(node)?.some((m) => m.kind === kind) ?? false;
}

export function memberVisibility(node: ts.Node): "private" | "protected" | "public" {
  if (hasModifier(node, ts.SyntaxKind.PrivateKeyword)) {
    return "private";
  }
  if (hasModifier(node, ts.SyntaxKind.ProtectedKeyword)) {
    return "protected";
  }
  return "public";
}

export function identSafe(raw: string): string {
  return raw.replaceAll(/[^A-Za-z0-9_]/g, "_");
}

export function sourceFile(program: ts.Program, path: string) {
  const file = program.getSourceFile(path);
  if (!file) {
    throw new Error(`Missing TypeScript input ${path}`);
  }
  return file;
}

function reference(type: ts.Type): type is ts.TypeReference {
  return (
    "objectFlags" in type && typeof type.objectFlags === "number" && (type.objectFlags & ts.ObjectFlags.Reference) !== 0
  );
}
export function typeArguments(type: ts.Type) {
  return reference(type) ? (type.typeArguments ?? []) : [];
}
