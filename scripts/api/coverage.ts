import ts from "typescript";
import {
  COMPILER_OPTIONS,
  RUNTIME_BUILTINS_DTS,
  createVirtualHost,
  formatDiagnostic,
  resolveAliased,
  sourceFile,
  wrapHerdrModule,
} from "./program";
import { readFileSync } from "node:fs";

// ---------------------------------------------------------------------------
// Kitchen-sink TypeScript-resolved coverage guard
// ---------------------------------------------------------------------------

/**
 * Rule for automatic API inventory:
 * - Every exported runtime value (`function`, `const`, `class`, `var`, plus
 *   `export default` values) in every declared module of `api/gpui-kit.d.ts`
 *   (except the `"gpui"` alias) and `api/herdr.d.ts`, plus every global runtime
 *   declaration (`window`, `console`, `fetch`, `localStorage`, `sessionStorage`,
 *   `process`).
 * - Every static method or constructor on exported classes and object-typed
 *   `const` exports (including `.new` on `ComponentType`/`PartType`).
 * - Every method (and readonly value property like `Storage.length`) on EVERY
 *   exported interface, class, or object type alias that has methods, EXCEPT:
 *   1. CSS/Tailwind style methods on `NativeElement` (everything after the
 *      `// Style methods that take an argument.` marker comment in `gpui-kit.d.ts`).
 *      All non-style methods on `NativeElement` ARE required.
 *   2. The four subclass-overridden lifecycle hooks on abstract `gpui-kit::View`
 *      (`init`, `update`, `close`, `render`); any other method added to `View`
 *      IS required.
 *
 * Note: This guard checks statically resolved calls/reads via the TypeScript
 * compiler (receiver-accurate), which ensures new APIs cannot land unreferenced
 * or type-broken. Runtime execution of the fixture (render, events, async herdr
 * chain, close) is verified separately by `tests/kitchen_sink.rs`.
 */
export interface CoverageReport {
  total: number;
  covered: number;
  allowlisted: number;
  uncovered: Array<string>;
  staleAllowlist: Array<string>;
  typeErrors: Array<string>;
}

const VIEW_LIFECYCLE_HOOKS = new Set(["init", "update", "close", "render"]);

export function checkKitchenSinkCoverage(
  kitDts: string,
  herdrDts: string,
  fixturePath: string,
  allowlist: ReadonlyMap<string, string>,
): CoverageReport {
  return checkKitchenSinkCoverageSource(kitDts, herdrDts, readFileSync(fixturePath, "utf8"), allowlist);
}

/**
 * Static, receiver-accurate API coverage guard via the TypeScript compiler.
 * Verifies the kitchen-sink fixture type-checks (`checkJs: true`) and references
 * every non-style API symbol on its actual declaring receiver. Runtime execution
 * (zero shell warnings, real event payloads, async completion, all 49 `herdr`
 * functions) is enforced separately in `tests/kitchen_sink.rs`.
 */
export function checkKitchenSinkCoverageSource(
  kitDts: string,
  herdrDts: string,
  fixtureSource: string,
  allowlist: ReadonlyMap<string, string>,
): CoverageReport {
  const normalizedKit = kitDts.replaceAll("\r\n", "\n");
  const styleMarkerOffset = normalizedKit.indexOf("// Style methods that take an argument.");
  if (styleMarkerOffset < 0) {
    throw new Error("Could not find style-methods marker comment in api/gpui-kit.d.ts");
  }

  const files = new Map<string, string>([
    ["/runtime-builtins.d.ts", RUNTIME_BUILTINS_DTS],
    ["/gpui-kit.d.ts", normalizedKit],
    ["/herdr.d.ts", wrapHerdrModule(herdrDts)],
    ["/fixture.js", fixtureSource],
  ]);

  // Match `typings.rs`'s `EDITOR_CONFIG` (`checkJs: true`, `strict: true`,
  // `strictNullChecks: false`) so `main.js` is checked the same way a mod is.
  const program = ts.createProgram(
    ["/runtime-builtins.d.ts", "/gpui-kit.d.ts", "/herdr.d.ts", "/fixture.js"],
    {
      ...COMPILER_OPTIONS,
      allowJs: true,
      checkJs: true,
      strictNullChecks: false,
    },
    createVirtualHost(files),
  );
  const checker = program.getTypeChecker();
  const kitSf = sourceFile(program, "/gpui-kit.d.ts");
  const fixtureSf = sourceFile(program, "/fixture.js");

  const typeErrors = ts.getPreEmitDiagnostics(program, fixtureSf).map((d) => {
    const pos = d.start !== undefined ? fixtureSf.getLineAndCharacterOfPosition(d.start) : null;
    const loc = pos ? `main.js:${pos.line + 1}:${pos.character + 1}` : "main.js";
    return `${loc}: ${formatDiagnostic(d)}`;
  });

  const required = new Set<string>();
  const symbolToKeys = new Map<ts.Symbol, Set<string>>();
  const register = (key: string, sym?: ts.Symbol) => {
    required.add(key);
    if (!sym) {
      return;
    }
    let set = symbolToKeys.get(sym);
    if (!set) {
      set = new Set();
      symbolToKeys.set(sym, set);
    }
    set.add(key);
  };

  // Globals declared at top level of gpui-kit.d.ts
  for (const stmt of kitSf.statements) {
    if (ts.isModuleDeclaration(stmt)) {
      continue;
    }
    if (ts.isFunctionDeclaration(stmt) && stmt.name) {
      register(`global::${stmt.name.text}`, checker.getSymbolAtLocation(stmt.name));
    } else if (ts.isVariableStatement(stmt)) {
      for (const decl of stmt.declarationList.declarations) {
        if (ts.isIdentifier(decl.name)) {
          register(`global::${decl.name.text}`, checker.getSymbolAtLocation(decl.name));
        }
      }
    } else if (ts.isInterfaceDeclaration(stmt)) {
      const ifaceName = stmt.name.text;
      const ifaceSym = checker.getSymbolAtLocation(stmt.name);
      if (!ifaceSym) {
        continue;
      }
      const ifaceType = checker.getDeclaredTypeOfSymbol(ifaceSym);
      const hasMethods = ifaceType
        .getProperties()
        .some((p) => checker.getTypeOfSymbol(p).getCallSignatures().length > 0);
      if (hasMethods) {
        for (const prop of ifaceType.getProperties()) {
          const declaredOnThis = prop.getDeclarations()?.some((d) => d.parent === stmt);
          if (declaredOnThis) {
            register(`global::${ifaceName}.${prop.getName()}`, prop);
          }
        }
      }
    }
  }

  // Declared modules (gpui-kit, gpui-base, gpui-fps, herdr, buffer, path, ...)
  for (const modSym of checker.getAmbientModules()) {
    const rawName = modSym.getName();
    const modName = rawName.replaceAll(/^["']|["']$/g, "");
    if (modName === "gpui") {
      continue;
    } // Compatibility alias for gpui-kit.

    for (const exp of checker.getExportsOfModule(modSym)) {
      const expName = exp.getName();
      const resolved = resolveAliased(checker, exp);

      // Default exports (including `export default function ping(): void` and `export default net`)
      if (expName === "default") {
        register(`${modName}::default`, exp);
        if (resolved !== exp) {
          register(`${modName}::default`, resolved);
        }
        continue;
      }

      // Exported runtime values
      if (resolved.flags & ts.SymbolFlags.Value) {
        register(`${modName}::${expName}`, resolved);
        if (resolved !== exp) {
          register(`${modName}::${expName}`, exp);
        }

        const valType = checker.getTypeOfSymbol(resolved);
        if (resolved.flags & ts.SymbolFlags.Class) {
          for (const prop of valType.getProperties()) {
            const pName = prop.getName();
            if (pName === "prototype") {
              continue;
            }
            const declaredOnThis = prop
              .getDeclarations()
              ?.some(
                (d) =>
                  d.getSourceFile().fileName.startsWith("/") &&
                  ts.isClassDeclaration(d.parent) &&
                  d.parent.name?.text === expName,
              );
            if (declaredOnThis) {
              register(`${modName}::${expName}.${pName}`, prop);
            }
          }
        } else if (
          valType.getCallSignatures().length === 0 &&
          valType.getProperties().length > 0 &&
          !(valType.flags & ts.TypeFlags.StringLike) &&
          !(valType.flags & ts.TypeFlags.NumberLike) &&
          !(valType.flags & ts.TypeFlags.BooleanLike)
        ) {
          for (const prop of valType.getProperties()) {
            const pName = prop.getName();
            if (prop.getDeclarations()?.some((d) => d.getSourceFile().fileName.startsWith("/"))) {
              register(`${modName}::${expName}.${pName}`);
            }
          }
        }
      }

      // Interfaces, classes, and object type aliases with methods (automatic collection!)
      const isFactoryHelper =
        (modName === "gpui-base" && (expName === "ComponentType" || expName === "PartType")) ||
        (modName === "websocket" && expName === "WebSocketType");
      if (isFactoryHelper) {
        continue;
      }

      if (resolved.flags & (ts.SymbolFlags.Interface | ts.SymbolFlags.Class)) {
        const declType = checker.getDeclaredTypeOfSymbol(resolved);
        const ownProps = declType.getProperties().filter((p) =>
          p.getDeclarations()?.some((d) => {
            const sf = d.getSourceFile();
            if (!sf.fileName.startsWith("/")) {
              return false;
            }
            if (modName === "gpui-kit" && expName === "NativeElement" && sf === kitSf) {
              return d.getStart(kitSf) < styleMarkerOffset;
            }
            return true;
          }),
        );
        const hasMethods = ownProps.some((p) => checker.getTypeOfSymbol(p).getCallSignatures().length > 0);
        if (hasMethods) {
          for (const prop of ownProps) {
            const pName = prop.getName();
            // On abstract `View`, exempt only the four subclass-overridden lifecycle hooks;
            // any new method added to `View` is tracked and required.
            if (modName === "gpui-kit" && expName === "View" && VIEW_LIFECYCLE_HOOKS.has(pName)) {
              continue;
            }
            const declaredOnThis = prop.getDeclarations()?.some((d) => {
              const parent = d.parent;
              return (
                (ts.isInterfaceDeclaration(parent) || ts.isClassDeclaration(parent)) && parent.name?.text === expName
              );
            });
            if (!declaredOnThis) {
              continue;
            }
            register(`${modName}::${expName}.${pName}`, prop);
          }
        }
      } else if (resolved.flags & ts.SymbolFlags.TypeAlias) {
        // Anonymous object type aliases with methods (e.g. `export type NewState = { ping(): void }`),
        // skipping pure re-aliases to already-tracked interfaces like `export type Element = NativeElement`.
        const aliasType = checker.getDeclaredTypeOfSymbol(resolved);
        if (aliasType.flags & ts.TypeFlags.Object && aliasType.getSymbol()?.getName() === "__type") {
          const ownProps = aliasType
            .getProperties()
            .filter((p) => p.getDeclarations()?.some((d) => d.getSourceFile().fileName.startsWith("/")));
          const hasMethods = ownProps.some((p) => checker.getTypeOfSymbol(p).getCallSignatures().length > 0);
          if (hasMethods) {
            for (const prop of ownProps) {
              register(`${modName}::${expName}.${prop.getName()}`, prop);
            }
          }
        }
      }
    }
  }

  // Walk `fixture.js` AST and record resolved calls/reads by receiver symbol.
  const covered = new Set<string>();
  // Map local default-import identifier -> module name so `path.join(...)` or
  // `ping()` on a default import marks `<mod>::default` as covered.
  const defaultImportModules = new Map<ts.Symbol, string>();
  for (const stmt of fixtureSf.statements) {
    if (ts.isImportDeclaration(stmt) && ts.isStringLiteral(stmt.moduleSpecifier) && stmt.importClause?.name) {
      const localSym = checker.getSymbolAtLocation(stmt.importClause.name);
      if (localSym) {
        defaultImportModules.set(localSym, stmt.moduleSpecifier.text);
      }
    }
  }

  const markSymbol = (sym: ts.Symbol | undefined) => {
    if (!sym) {
      return;
    }
    const defaultMod = defaultImportModules.get(sym);
    if (defaultMod && required.has(`${defaultMod}::default`)) {
      covered.add(`${defaultMod}::default`);
    }
    const resolved = resolveAliased(checker, sym);
    for (const s of [sym, resolved]) {
      const keys = symbolToKeys.get(s);
      if (keys) {
        for (const k of keys) {
          covered.add(k);
        }
      }
    }
  };

  const markStaticOwnerMember = (expr: ts.PropertyAccessExpression) => {
    let target: ts.Expression = expr.expression;
    while (ts.isParenthesizedExpression(target)) {
      target = target.expression;
    }
    const ownerSym = checker.getSymbolAtLocation(target);
    if (!ownerSym) {
      return;
    }
    const resolvedOwner = resolveAliased(checker, ownerSym);
    const ownerKeys = symbolToKeys.get(resolvedOwner) ?? symbolToKeys.get(ownerSym);
    if (!ownerKeys) {
      return;
    }
    const memberName = expr.name.text;
    for (const ownerKey of ownerKeys) {
      const candidate = `${ownerKey}.${memberName}`;
      if (required.has(candidate)) {
        covered.add(candidate);
      }
    }
  };

  const visitFixture = (node: ts.Node) => {
    if (ts.isImportDeclaration(node)) {
      return;
    }

    if (ts.isCallExpression(node)) {
      const callee = node.expression;
      if (ts.isPropertyAccessExpression(callee)) {
        markSymbol(checker.getSymbolAtLocation(callee.name));
        markStaticOwnerMember(callee);
        let target: ts.Expression = callee.expression;
        while (ts.isParenthesizedExpression(target)) {
          target = target.expression;
        }
        if (ts.isIdentifier(target)) {
          markSymbol(checker.getSymbolAtLocation(target));
        }
      } else if (ts.isIdentifier(callee)) {
        markSymbol(checker.getSymbolAtLocation(callee));
      }
    } else if (ts.isNewExpression(node)) {
      if (ts.isIdentifier(node.expression)) {
        markSymbol(checker.getSymbolAtLocation(node.expression));
      }
    } else if (ts.isExpressionWithTypeArguments(node)) {
      if (ts.isIdentifier(node.expression)) {
        markSymbol(checker.getSymbolAtLocation(node.expression));
      }
    } else if (ts.isPropertyAccessExpression(node)) {
      const propSym = checker.getSymbolAtLocation(node.name);
      if (propSym) {
        const propType = checker.getTypeOfSymbol(propSym);
        if (propType.getCallSignatures().length === 0) {
          markSymbol(propSym);
          markStaticOwnerMember(node);
          if (ts.isIdentifier(node.expression)) {
            markSymbol(checker.getSymbolAtLocation(node.expression));
          }
        }
      }
    } else if (ts.isIdentifier(node)) {
      const parent = node.parent;
      const isPropertyName =
        (ts.isPropertyAccessExpression(parent) && parent.name === node) ||
        (ts.isPropertyAssignment(parent) && parent.name === node) ||
        (ts.isMethodDeclaration(parent) && parent.name === node) ||
        (ts.isParameter(parent) && parent.name === node) ||
        (ts.isVariableDeclaration(parent) && parent.name === node) ||
        (ts.isClassDeclaration(parent) && parent.name === node);
      if (!isPropertyName) {
        const sym = checker.getSymbolAtLocation(node);
        if (sym) {
          const resolved = resolveAliased(checker, sym);
          const symType = checker.getTypeOfSymbol(resolved);
          if (symType.getCallSignatures().length === 0 && symType.getConstructSignatures().length === 0) {
            markSymbol(sym);
          }
        }
      }
    }

    ts.forEachChild(node, visitFixture);
  };
  visitFixture(fixtureSf);

  const staleAllowlist = [...allowlist.keys()].filter((k) => !required.has(k)).sort();
  const uncovered = [...required].filter((k) => !covered.has(k) && !allowlist.has(k)).sort();

  return {
    total: required.size,
    covered: covered.size,
    allowlisted: allowlist.size - staleAllowlist.length,
    uncovered,
    staleAllowlist,
    typeErrors,
  };
}
