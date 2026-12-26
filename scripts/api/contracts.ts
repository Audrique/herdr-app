import ts from "typescript";
import { hasModifier, memberVisibility, moduleSymbol, resolveAliased, typeArguments } from "./program";

export interface CompatFailure {
  target: string;
  message: string;
}

const collectClassMembers = (prog: ts.Program): Map<string, Map<string, "public" | "protected" | "private">> => {
  const map = new Map<string, Map<string, "public" | "protected" | "private">>();
  for (const fileName of ["/gpui-kit.d.ts", "/herdr.d.ts"]) {
    const sf = prog.getSourceFile(fileName);
    if (!sf) {
      continue;
    }
    const walk = (node: ts.Node, scope: string) => {
      if (ts.isModuleDeclaration(node) && ts.isStringLiteral(node.name)) {
        const next = `module "${node.name.text}"`;
        if (node.body) {
          walk(node.body, next);
        }
        return;
      }
      if (ts.isModuleDeclaration(node) && ts.isIdentifier(node.name)) {
        const next = `${scope} > ${node.name.text}`;
        if (node.body) {
          walk(node.body, next);
        }
        return;
      }
      if (ts.isClassDeclaration(node) && node.name) {
        const clsKey = `${scope} > ${node.name.text}`;
        let members = map.get(clsKey);
        if (!members) {
          members = new Map();
          map.set(clsKey, members);
        }
        for (const m of node.members) {
          if (!m.name) {
            continue;
          }
          const isStatic = hasModifier(m, ts.SyntaxKind.StaticKeyword);
          const mKey = `${isStatic ? "static " : ""}${m.name.getText(sf)}`;
          members.set(mKey, memberVisibility(m));
        }
        return;
      }
      ts.forEachChild(node, (child) => walk(child, scope));
    };
    walk(sf, "globals");
  }
  return map;
};

/**
 * Checks that no public class member (instance or static) in OLD became
 * `private` or `protected` in NEW. Checked on the unrewritten ASTs before
 * private members are stripped for structural assignability comparison.
 */
export function checkClassVisibilityRegressions(
  oldProg: ts.Program,
  newProg: ts.Program,
  failures: Array<CompatFailure>,
) {
  const oldClasses = collectClassMembers(oldProg);
  const newClasses = collectClassMembers(newProg);
  for (const [clsKey, oldMembers] of oldClasses) {
    const newMembers = newClasses.get(clsKey);
    if (!newMembers) {
      continue;
    }
    for (const [mKey, oldVis] of oldMembers) {
      if (oldVis !== "public") {
        continue;
      }
      const newVis = newMembers.get(mKey);
      if (newVis === "private" || newVis === "protected") {
        failures.push({
          target: `${clsKey}.${mKey}`,
          message: `public member \`${mKey}\` became \`${newVis}\``,
        });
      }
    }
  }
}

const unwrapNullish = (t: ts.Type): ts.Type => {
  if (t.isUnion()) {
    const nonNullish = t.types.filter((sub) => !(sub.flags & (ts.TypeFlags.Undefined | ts.TypeFlags.Null)));
    if (nonNullish.length === 1) {
      return nonNullish[0];
    }
  }
  return t;
};

const hasRestParam = (sig: ts.Signature): boolean =>
  sig.getParameters().some((p) => p.getDeclarations()?.some((d) => ts.isParameter(d) && Boolean(d.dotDotDotToken)));

const minRequiredArgs = (sig: ts.Signature): number => {
  const params = sig.getParameters().filter((p) => p.getName() !== "this");
  let count = 0;
  for (const p of params) {
    const decl = p.getDeclarations()?.find(ts.isParameter);
    if (decl && (decl.questionToken || decl.initializer || decl.dotDotDotToken)) {
      break;
    }
    count++;
  }
  return count;
};

const isPromiseType = (t: ts.Type): boolean => t.getSymbol()?.getName() === "Promise";

const isPrivateOrProtectedProp = (prop: ts.Symbol, isViewClass: boolean): boolean => {
  for (const d of prop.getDeclarations() ?? []) {
    const vis = memberVisibility(d);
    if (vis === "private") {
      return true;
    }
    if (!isViewClass && vis === "protected") {
      return true;
    }
  }
  return false;
};

const isReadonlyProperty = (prop: ts.Symbol): boolean => {
  const decls = prop.getDeclarations() ?? [];
  if (decls.length === 0) {
    return false;
  }
  return decls.every(
    (d) => (ts.isPropertySignature(d) || ts.isPropertyDeclaration(d)) && hasModifier(d, ts.SyntaxKind.ReadonlyKeyword),
  );
};

const isPlainPropertyDecl = (prop: ts.Symbol): boolean => {
  const decls = prop.getDeclarations() ?? [];
  return decls.length > 0 && decls.every((d) => ts.isPropertySignature(d) || ts.isPropertyDeclaration(d));
};

const getDiscriminantEntries = (checker: ts.TypeChecker, t: ts.Type): Array<[string, string]> => {
  const out: Array<[string, string]> = [];
  for (const p of t.getProperties()) {
    const pName = p.getName();
    if (pName.startsWith("__@")) {
      continue;
    }
    const pt = checker.getTypeOfSymbol(p);
    if (pt.isStringLiteral() || pt.isNumberLiteral()) {
      out.push([pName, JSON.stringify(pt.value)]);
    } else if (pt.flags & ts.TypeFlags.BooleanLiteral) {
      out.push([pName, checker.typeToString(pt)]);
    }
  }
  return out;
};

// Also walk top-level ambient globals (`fetch`, `ShellFetchOptions`,
// `ShellFetchResponse`, `window`, `localStorage`, etc.).
const collectGlobalSymbols = (prog: ts.Program, checker: ts.TypeChecker): Map<string, ts.Symbol> => {
  const globals = new Map<string, ts.Symbol>();
  for (const fileName of ["/gpui-kit.d.ts", "/herdr.d.ts"]) {
    const sf = prog.getSourceFile(fileName);
    if (!sf) {
      continue;
    }
    for (const stmt of sf.statements) {
      if (ts.isModuleDeclaration(stmt)) {
        continue;
      }
      if (ts.isVariableStatement(stmt)) {
        for (const decl of stmt.declarationList.declarations) {
          if (ts.isIdentifier(decl.name)) {
            const sym = checker.getSymbolAtLocation(decl.name);
            if (sym) {
              globals.set(decl.name.text, sym);
            }
          }
        }
      } else if (
        (ts.isFunctionDeclaration(stmt) ||
          ts.isClassDeclaration(stmt) ||
          ts.isInterfaceDeclaration(stmt) ||
          ts.isTypeAliasDeclaration(stmt)) &&
        stmt.name
      ) {
        const sym = checker.getSymbolAtLocation(stmt.name);
        if (sym) {
          globals.set(stmt.name.text, sym);
        }
      }
    }
  }
  return globals;
};

/**
 * Checks that removing an optional (or required) property from any input
 * object/interface parameter is reported as breaking, even though TypeScript
 * structural assignability allows dropping optional properties (while object-
 * literal callers fail excess-property checks).
 *
 * Known limit: when a callable has multiple overloads of matching arity,
 * per-parameter property matching is skipped to avoid pairing distinct
 * overloads; those overloads remain covered by `emitOverloadProbes`.
 */
export function checkInputPropertyPreservation(
  oldProg: ts.Program,
  newProg: ts.Program,
  handles: Map<string, Set<string>>,
  failures: Array<CompatFailure>,
) {
  const oldChecker = oldProg.getTypeChecker();
  const newChecker = newProg.getTypeChecker();

  const isHandleType = (checker: ts.TypeChecker, t: ts.Type): boolean => {
    const sym = t.getSymbol();
    if (!sym) {
      return false;
    }
    const name = sym.getName();
    for (const set of handles.values()) {
      if (set.has(name)) {
        return true;
      }
    }
    return false;
  };

  const isPlainDataObject = (checker: ts.TypeChecker, t: ts.Type): boolean => {
    if (!(t.flags & ts.TypeFlags.Object)) {
      return false;
    }
    if (t.getCallSignatures().length > 0 || t.getConstructSignatures().length > 0) {
      return false;
    }
    if (checker.isArrayType(t) || checker.isTupleType(t)) {
      return false;
    }
    if (isHandleType(checker, t)) {
      return false;
    }
    const sym = t.getSymbol();
    if (sym) {
      const name = sym.getName();
      if (
        name === "Promise" ||
        name === "Uint8Array" ||
        name === "ArrayBuffer" ||
        name === "Iterable" ||
        name === "ReadonlyArray" ||
        name === "Buffer" ||
        name === "View"
      ) {
        return false;
      }
      // Skip external lib types
      const decls = sym.getDeclarations();
      if (decls && decls.length > 0 && decls.every((d) => !d.getSourceFile().fileName.startsWith("/"))) {
        return false;
      }
    }
    return t.getProperties().length > 0;
  };

  const reported = new Set<string>();

  const checkObjectPair = (
    target: string,
    oldT: ts.Type,
    newT: ts.Type,
    role: "input" | "output",
    seen: Set<string>,
  ) => {
    const o = unwrapNullish(oldT);
    const n = unwrapNullish(newT);
    const pairKey = `${role}:${oldChecker.typeToString(o)}=>${newChecker.typeToString(n)}`;
    if (seen.has(pairKey)) {
      return;
    }
    seen.add(pairKey);

    if ((oldChecker.isArrayType(o) && newChecker.isArrayType(n)) || (isPromiseType(o) && isPromiseType(n))) {
      const oElem = typeArguments(o)[0];
      const nElem = typeArguments(n)[0];
      if (oElem && nElem) {
        checkObjectPair(target, oElem, nElem, role, seen);
      }
      return;
    }

    // Traverse discriminated-union object branches (e.g. `LinkClick.link`
    // `{ kind: "file"; line?: number; column?: number }`) so removed
    // optional members inside existing union branches are caught.
    if (o.isUnion()) {
      const oldObjBranches = o.types.map(unwrapNullish).filter((b) => isPlainDataObject(oldChecker, b));
      const newObjBranches = (n.isUnion() ? n.types : [n])
        .map(unwrapNullish)
        .filter((b) => isPlainDataObject(newChecker, b));
      if (oldObjBranches.length > 0 && newObjBranches.length > 0) {
        for (const oBranch of oldObjBranches) {
          const oDisc = getDiscriminantEntries(oldChecker, oBranch);
          let matched: ts.Type | undefined;
          if (oDisc.length > 0) {
            matched = newObjBranches.find((nb) => {
              const nDisc = new Map(getDiscriminantEntries(newChecker, nb));
              return oDisc.every(([k, v]) => nDisc.get(k) === v);
            });
          } else if (oldObjBranches.length === 1 && newObjBranches.length === 1) {
            matched = newObjBranches[0];
          }
          if (matched) {
            const tag = oDisc.length > 0 ? ` (${oDisc.map(([k, v]) => `${k}=${v}`).join(", ")})` : "";
            checkObjectPair(`${target}${tag}`, oBranch, matched, role, seen);
          }
        }
      }
      return;
    }

    if (!isPlainDataObject(oldChecker, o)) {
      return;
    }
    if (n.flags & (ts.TypeFlags.Any | ts.TypeFlags.Unknown)) {
      return;
    }
    // If NEW became a union containing an object branch, check whether any branch keeps the prop.
    const newBranches = n.isUnion() ? n.types.map(unwrapNullish) : [n];

    for (const oldProp of o.getProperties()) {
      const propName = oldProp.getName();
      if (propName.startsWith("__@")) {
        continue;
      }
      const matchingNewProp = newBranches
        .map((b) => b.getProperty(propName))
        .find((p): p is ts.Symbol => p !== undefined);
      if (!matchingNewProp) {
        const key = `${target}:${propName}`;
        if (!reported.has(key)) {
          reported.add(key);
          failures.push({
            target,
            message:
              role === "input"
                ? `input property \`${propName}\` was removed (breaks callers passing \`{ ${propName}: ... }\`)`
                : `output property \`${propName}\` was removed (breaks readers accessing \`.${propName}\`)`,
          });
        }
      } else {
        checkObjectPair(
          `${target}.${propName}`,
          oldChecker.getTypeOfSymbol(oldProp),
          newChecker.getTypeOfSymbol(matchingNewProp),
          role,
          seen,
        );
      }
    }
  };

  const checkSignatures = (
    target: string,
    oldSigs: ReadonlyArray<ts.Signature>,
    newSigs: ReadonlyArray<ts.Signature>,
  ) => {
    for (const os of oldSigs) {
      const oParams = os.getParameters().filter((p) => p.getName() !== "this");
      const oHasRest = hasRestParam(os);
      const oMinReq = minRequiredArgs(os);

      if (oHasRest) {
        const restMatches = newSigs.filter((ns) => hasRestParam(ns));
        if (restMatches.length === 0 && newSigs.length > 0) {
          const restName = oParams.at(-1)?.getName() ?? "args";
          const key = `${target}:dropped-rest:${restName}`;
          if (!reported.has(key)) {
            reported.add(key);
            failures.push({
              target,
              message: `rest parameter \`...${restName}\` was removed (old signature accepted unbounded arguments)`,
            });
          }
          continue;
        }
        if (restMatches.length > 0) {
          const minNewReq = Math.min(...restMatches.map(minRequiredArgs));
          if (minNewReq > oMinReq) {
            const key = `${target}:min-args:${oMinReq}:${minNewReq}`;
            if (!reported.has(key)) {
              reported.add(key);
              failures.push({
                target,
                message: `minimum required arguments increased from ${oMinReq} to ${minNewReq}`,
              });
            }
          }
        }
        if (restMatches.length !== 1) {
          continue;
        }
        const ns = restMatches[0];
        const nParams = ns.getParameters().filter((p) => p.getName() !== "this");
        for (let i = 0; i < oParams.length - 1 && i < nParams.length - 1; i++) {
          checkObjectPair(
            `${target} (param \`${oParams[i].getName()}\`)`,
            oldChecker.getTypeOfSymbol(oParams[i]),
            newChecker.getTypeOfSymbol(nParams[i]),
            "input",
            new Set(),
          );
        }
        checkObjectPair(`${target} (return)`, os.getReturnType(), ns.getReturnType(), "output", new Set());
        continue;
      }

      // Match NEW signature accepting at least as many arguments (or a rest parameter).
      const matchingNew = newSigs.filter((ns) => {
        if (hasRestParam(ns)) {
          return true;
        }
        const nParams = ns.getParameters().filter((p) => p.getName() !== "this");
        return nParams.length >= oParams.length;
      });
      if (matchingNew.length === 0 && newSigs.length > 0) {
        const dropped = oParams.at(-1)?.getName() ?? "arg";
        const key = `${target}:dropped-param:${oParams.length}`;
        if (!reported.has(key)) {
          reported.add(key);
          failures.push({
            target,
            message: `parameter \`${dropped}\` was removed (old signature accepted ${oParams.length} argument(s), new accepts fewer)`,
          });
        }
        continue;
      }
      if (matchingNew.length !== 1) {
        continue;
      }
      const ns = matchingNew[0];
      const nParams = ns.getParameters().filter((p) => p.getName() !== "this");
      for (let i = 0; i < oParams.length && i < nParams.length; i++) {
        checkObjectPair(
          `${target} (param \`${oParams[i].getName()}\`)`,
          oldChecker.getTypeOfSymbol(oParams[i]),
          newChecker.getTypeOfSymbol(nParams[i]),
          "input",
          new Set(),
        );
      }
      checkObjectPair(`${target} (return)`, os.getReturnType(), ns.getReturnType(), "output", new Set());
    }
  };

  const walkModule = (oldExports: ReadonlyArray<ts.Symbol>, newExportsMap: Map<string, ts.Symbol>, prefix: string) => {
    for (const oldExp of oldExports) {
      const name = oldExp.getName();
      const newExp = newExportsMap.get(name);
      if (!newExp) {
        continue;
      }
      const oldSym = resolveAliased(oldChecker, oldExp);
      const newSym = resolveAliased(newChecker, newExp);
      const target = `${prefix} > ${name}`;
      const isViewClass = oldSym.getName() === "View" && Boolean(oldSym.flags & ts.SymbolFlags.Class);

      if (oldSym.flags & ts.SymbolFlags.Value) {
        const oType = oldChecker.getTypeOfSymbol(oldSym);
        const nType = newChecker.getTypeOfSymbol(newSym);
        checkSignatures(target, oType.getCallSignatures(), nType.getCallSignatures());
        checkSignatures(target, oType.getConstructSignatures(), nType.getConstructSignatures());
        // Static methods on user-declared const objects (e.g., `InputState.new(options)`),
        // skipping primitive prototypes (`string`, `number`) and external lib properties.
        if (!(oType.flags & (ts.TypeFlags.StringLike | ts.TypeFlags.NumberLike | ts.TypeFlags.BooleanLike))) {
          for (const prop of oType.getProperties()) {
            if (prop.getName().startsWith("__@")) {
              continue;
            }
            if (!prop.getDeclarations()?.some((d) => d.getSourceFile().fileName.startsWith("/"))) {
              continue;
            }
            const nProp = nType.getProperty(prop.getName());
            if (!nProp) {
              continue;
            }
            checkSignatures(
              `${target}.${prop.getName()}`,
              oldChecker.getTypeOfSymbol(prop).getCallSignatures(),
              newChecker.getTypeOfSymbol(nProp).getCallSignatures(),
            );
          }
        }
      }

      if (oldSym.flags & (ts.SymbolFlags.Interface | ts.SymbolFlags.Class)) {
        const oDecl = oldChecker.getDeclaredTypeOfSymbol(oldSym);
        const nDecl = newChecker.getDeclaredTypeOfSymbol(newSym);
        for (const prop of oDecl.getProperties()) {
          if (isPrivateOrProtectedProp(prop, isViewClass)) {
            continue;
          }
          const propName = prop.getName();
          if (propName.startsWith("__@")) {
            continue;
          }
          const nProp = nDecl.getProperty(propName);
          if (!nProp) {
            const key = `${target}:${propName}`;
            if (!reported.has(key)) {
              reported.add(key);
              failures.push({
                target,
                message: `property \`${propName}\` was removed (breaks callers/readers using \`.${propName}\`)`,
              });
            }
            continue;
          }
          const oPropType = oldChecker.getTypeOfSymbol(prop);
          const nPropType = newChecker.getTypeOfSymbol(nProp);
          const oSigs = oPropType.getCallSignatures();
          const nSigs = nPropType.getCallSignatures();
          if (oSigs.length > 0 && nSigs.length > 0) {
            checkSignatures(`${target}.${propName}`, oSigs, nSigs);
          } else {
            if (
              isPlainPropertyDecl(prop) &&
              isPlainPropertyDecl(nProp) &&
              !isReadonlyProperty(prop) &&
              isReadonlyProperty(nProp)
            ) {
              const key = `${target}:readonly:${propName}`;
              if (!reported.has(key)) {
                reported.add(key);
                failures.push({
                  target,
                  message: `property \`${propName}\` became readonly (breaks mods mutating \`.${propName}\`)`,
                });
              }
            }
            checkObjectPair(`${target}.${propName}`, oPropType, nPropType, "output", new Set());
          }
        }
      } else if (oldSym.flags & ts.SymbolFlags.TypeAlias) {
        const oAlias = oldChecker.getDeclaredTypeOfSymbol(oldSym);
        const nAlias = newChecker.getDeclaredTypeOfSymbol(newSym);
        checkObjectPair(target, oAlias, nAlias, "output", new Set());
      }

      if (oldSym.flags & (ts.SymbolFlags.ValueModule | ts.SymbolFlags.NamespaceModule)) {
        const oSub = oldChecker.getExportsOfModule(oldSym);
        const nSub = new Map(newChecker.getExportsOfModule(newSym).map((s) => [s.getName(), s]));
        walkModule(oSub, nSub, target);
      }
    }
  };

  for (const oldMod of oldChecker.getAmbientModules()) {
    const modName = oldMod.getName().replaceAll(/^["']|["']$/g, "");
    const newMod = moduleSymbol(newChecker, modName);
    if (!newMod) {
      continue;
    }
    walkModule(
      oldChecker.getExportsOfModule(oldMod),
      new Map(newChecker.getExportsOfModule(newMod).map((s) => [s.getName(), s])),
      `module "${modName}"`,
    );
  }
  const oldGlobals = collectGlobalSymbols(oldProg, oldChecker);
  const newGlobals = collectGlobalSymbols(newProg, newChecker);
  walkModule([...oldGlobals.values()], newGlobals, "globals");
}
