import ts from "typescript";
import { isApiDeclaration, moduleSymbol, resolveAliased, typeArguments } from "./program";

export interface PolarityInfo {
  input: boolean;
  output: boolean;
}

function byDirection<T>() {
  return { 1: new Set<T>(), [-1]: new Set<T>() };
}

const flip = (p: 1 | -1): 1 | -1 => (p === 1 ? -1 : 1);

/**
 * Recursively walks every exported value's type in OLD (through parameters,
 * returns, properties, array/Promise/generic type args, and union/intersection
 * branches) to classify every referenced named type as input-only (`Role`,
 * `Anchor`, `Mode`, `OverlaySpec`), output-only (`PaneInfo`, `Status`), or
 * bidirectional (`InputRange`, `CalendarDate`, `Placement` — which is both a
 * `DockArea` input and returned in `DockDrop.placement`).
 *
 * Known limit: polarity is derived from types reachable from value exports and
 * globals in `OLD`; an exported type never referenced by any value export or
 * global defaults to output checking (or input checking when callable, e.g.
 * `HandleLink`).
 */
export function collectTypePolarities(
  oldProg: ts.Program,
  handles: Map<string, Set<string>>,
): Map<string, PolarityInfo> {
  const checker = oldProg.getTypeChecker();
  const result = new Map<string, PolarityInfo>();

  const handleSymbols = new Set<ts.Symbol>();
  for (const [moduleName, names] of handles) {
    const mod = moduleSymbol(checker, moduleName);
    if (!mod) {
      continue;
    }
    for (const symbol of checker.getExportsOfModule(mod)) {
      if (names.has(symbol.getName())) {
        handleSymbols.add(resolveAliased(checker, symbol));
      }
    }
  }

  const record = (sym: ts.Symbol | undefined, polarity: 1 | -1) => {
    if (!sym) {
      return;
    }
    const decls = sym.getDeclarations();
    if (!decls || !decls.some(isApiDeclaration)) {
      return;
    }
    const name = checker.getFullyQualifiedName(sym);
    let entry = result.get(name);
    if (!entry) {
      entry = { input: false, output: false };
      result.set(name, entry);
    }
    if (polarity === -1) {
      entry.input = true;
    } else {
      entry.output = true;
    }
  };

  const visited = byDirection<ts.Type>();
  const visitedSymbols = byDirection<ts.Symbol>();
  const visitedTypeNodeAliases = byDirection<ts.Symbol>();
  const walkType = (t: ts.Type, polarity: 1 | -1, depth = 0) => {
    if (depth > 20) {
      return;
    }
    if (visited[polarity].has(t)) {
      return;
    }
    visited[polarity].add(t);

    // Every fluent method can declare a distinct Self. Asking for each Self's
    // signatures instantiates all the members of its shared constraint again.
    if (t.flags & ts.TypeFlags.TypeParameter) {
      const bound = t.getConstraint();
      if (bound) {
        walkType(bound, polarity, depth + 1);
      }
      return;
    }
    const aliasSym = t.aliasSymbol;
    const sym = t.getSymbol();
    if (aliasSym) {
      record(aliasSym, polarity);
    }
    if (sym) {
      record(sym, polarity);
    }

    // For handle interfaces, even if referenced in parameter position, their own
    // methods are invoked by mods on handles Herdr provides (output polarity = +1).
    const effectivePolarity: 1 | -1 = sym && handleSymbols.has(sym) ? 1 : polarity;

    if (t.isUnionOrIntersection()) {
      for (const sub of t.types) {
        walkType(sub, effectivePolarity);
      }
      return;
    }

    if (t.aliasTypeArguments) {
      for (const arg of t.aliasTypeArguments) {
        walkType(arg, effectivePolarity);
      }
    }
    for (const arg of typeArguments(t)) {
      walkType(arg, effectivePolarity);
    }

    // Record type aliases referenced syntactically in a declaration's TypeNode
    // (TypeScript eagerly inlines single-literal aliases like `type Mode = "a"`,
    // erasing `aliasSymbol` on the resolved `ts.Type`).
    const walkTypeNode = (node: ts.TypeNode | undefined, pol: 1 | -1) => {
      if (!node) {
        return;
      }
      if (ts.isTypeReferenceNode(node)) {
        const refSym = checker.getSymbolAtLocation(node.typeName);
        if (refSym) {
          const resolvedRef = resolveAliased(checker, refSym);
          record(resolvedRef, pol);
          if (resolvedRef.flags & ts.SymbolFlags.TypeAlias && !visitedTypeNodeAliases[pol].has(resolvedRef)) {
            visitedTypeNodeAliases[pol].add(resolvedRef);
            for (const d of resolvedRef.getDeclarations() ?? []) {
              if (ts.isTypeAliasDeclaration(d)) {
                walkTypeNode(d.type, pol);
              }
            }
          }
        }
        if (node.typeArguments) {
          for (const arg of node.typeArguments) {
            walkTypeNode(arg, pol);
          }
        }
      } else if (ts.isFunctionTypeNode(node)) {
        for (const p of node.parameters) {
          walkTypeNode(p.type, flip(pol));
        }
        walkTypeNode(node.type, pol);
      } else {
        ts.forEachChild(node, (child) => {
          if (ts.isTypeNode(child)) {
            walkTypeNode(child, pol);
          }
        });
      }
    };

    const walkSig = (sig: ts.Signature) => {
      for (const p of sig.getParameters()) {
        if (p.getName() === "this") {
          continue;
        }
        for (const d of p.getDeclarations() ?? []) {
          if (ts.isParameter(d)) {
            walkTypeNode(d.type, flip(effectivePolarity));
          }
        }
        walkType(checker.getTypeOfSymbol(p), flip(effectivePolarity), depth + 1);
      }
      if (sig.declaration && "type" in sig.declaration && sig.declaration.type && ts.isTypeNode(sig.declaration.type)) {
        walkTypeNode(sig.declaration.type, effectivePolarity);
      }
      walkType(sig.getReturnType(), effectivePolarity, depth + 1);
    };

    for (const sig of t.getCallSignatures()) {
      walkSig(sig);
    }
    for (const sig of t.getConstructSignatures()) {
      walkSig(sig);
    }

    // Walk object/interface properties once per symbol+polarity (skipping built-in lib types).
    if (t.flags & ts.TypeFlags.Object && sym && sym.getDeclarations()?.some(isApiDeclaration)) {
      if (sym.getName() !== "__type") {
        if (visitedSymbols[effectivePolarity].has(sym)) {
          return;
        }
        visitedSymbols[effectivePolarity].add(sym);
      }
      const targetType = sym.flags & ts.SymbolFlags.Interface ? checker.getDeclaredTypeOfSymbol(sym) : t;
      for (const prop of targetType.getProperties()) {
        for (const d of prop.getDeclarations() ?? []) {
          if (ts.isPropertySignature(d) || ts.isPropertyDeclaration(d)) {
            walkTypeNode(d.type, effectivePolarity);
          }
        }
        walkType(checker.getTypeOfSymbol(prop), effectivePolarity, depth + 1);
      }
    }
  };

  for (const modSym of checker.getAmbientModules()) {
    for (const exp of checker.getExportsOfModule(modSym)) {
      const sym = resolveAliased(checker, exp);
      if (sym.flags & ts.SymbolFlags.Value) {
        walkType(checker.getTypeOfSymbol(sym), 1);
      }
    }
  }
  // Also walk top-level ambient globals (`window`, `fetch`, `console`, `localStorage`, ...).
  const kitSf = oldProg.getSourceFile("/gpui-kit.d.ts");
  if (kitSf) {
    for (const stmt of kitSf.statements) {
      if (ts.isModuleDeclaration(stmt)) {
        continue;
      }
      if (ts.isFunctionDeclaration(stmt) && stmt.name) {
        const s = checker.getSymbolAtLocation(stmt.name);
        if (s) {
          walkType(checker.getTypeOfSymbol(s), 1);
        }
      } else if (ts.isVariableStatement(stmt)) {
        for (const decl of stmt.declarationList.declarations) {
          if (ts.isIdentifier(decl.name)) {
            const s = checker.getSymbolAtLocation(decl.name);
            if (s) {
              walkType(checker.getTypeOfSymbol(s), 1);
            }
          }
        }
      }
    }
  }

  return result;
}
