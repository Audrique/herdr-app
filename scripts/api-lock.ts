import ts from "typescript";
import { checkClassVisibilityRegressions, checkInputPropertyPreservation } from "./api/contracts";
import { collectHandleInterfaces, namespaceDeclarations } from "./api/declarations";
import { collectTypePolarities } from "./api/polarity";
import {
  COMPILER_OPTIONS,
  RUNTIME_BUILTINS_DTS,
  collectBundleDiagnostics,
  createStandaloneProgram,
  createVirtualHost,
  formatDiagnostic,
  getOrCreateOldCache,
  identSafe,
  moduleSymbol,
  resolveAliased,
  sourceFile,
} from "./api/program";
import { readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import type { CompatFailure } from "./api/contracts";
import type { NamespacedApi, TextEdit } from "./api/declarations";
import type { PolarityInfo } from "./api/polarity";

export interface CompatReport {
  ok: boolean;
  failures: Array<CompatFailure>;
}

let cachedOldPrep: {
  kit: string;
  herdr: string;
  handlesSig: string;
  polarities: Map<string, PolarityInfo>;
  oldNs: NamespacedApi;
} | null = null;

interface TypeParamMeta {
  name: string;
  constraintText: string | null;
  hasDefault: boolean;
}

function qualifyConstraintNode(
  node: ts.TypeNode,
  sf: ts.SourceFile,
  scopePrefix: string,
  scopeExports: ReadonlySet<string>,
  ownTypeParamNames: ReadonlySet<string>,
): string {
  const start = node.getStart(sf);
  const end = node.getEnd();
  const localEdits: Array<TextEdit> = [];
  const walk = (n: ts.Node) => {
    if (ts.isTypeReferenceNode(n) && ts.isIdentifier(n.typeName)) {
      const id = n.typeName.text;
      if (scopeExports.has(id) && !ownTypeParamNames.has(id)) {
        localEdits.push({
          start: n.typeName.getStart(sf),
          end: n.typeName.getEnd(),
          text: `${scopePrefix}.${id}`,
        });
      }
    }
    ts.forEachChild(n, walk);
  };
  walk(node);
  if (localEdits.length === 0) {
    return node.getText(sf);
  }
  localEdits.sort((a, b) => b.start - a.start);
  let text = sf.text.slice(start, end);
  for (const e of localEdits) {
    text = text.slice(0, e.start - start) + e.text + text.slice(e.end - start);
  }
  return text;
}

function getTypeParamsMeta(
  sym: ts.Symbol,
  _prog: ts.Program,
  scopePrefix?: string,
  scopeExports?: ReadonlySet<string>,
): Array<TypeParamMeta> {
  for (const decl of sym.getDeclarations() ?? []) {
    if (
      (ts.isInterfaceDeclaration(decl) || ts.isTypeAliasDeclaration(decl) || ts.isClassDeclaration(decl)) &&
      decl.typeParameters &&
      decl.typeParameters.length > 0
    ) {
      const sf = decl.getSourceFile();
      const ownNames = new Set(decl.typeParameters.map((tp) => tp.name.text));
      return decl.typeParameters.map((tp) => ({
        name: tp.name.text,
        constraintText: tp.constraint
          ? scopePrefix && scopeExports
            ? qualifyConstraintNode(tp.constraint, sf, scopePrefix, scopeExports, ownNames)
            : tp.constraint.getText(sf)
          : null,
        hasDefault: tp.default !== undefined,
      }));
    }
  }
  return [];
}

/**
 * Checks that `newKit` + `newHerdr` is valid TypeScript and backwards
 * compatible with `oldKit` + `oldHerdr` for every module, nested namespace,
 * global, export, handle/interface/class/View member, overload order (including
 * class and generic overloads), visibility modifier, generic constraints and
 * defaults (including handles), parameter count, optional input/output
 * properties, polymorphic `: this` chaining, and directional input/output types.
 *
 * Known gaps (by design of the TypeScript assignability check):
 * - `any` hides narrowing in both directions (`Props = Record<string, any>` ->
 *   `Record<string, unknown>`, `DockArea.load(state: any)` -> `string`,
 *   `herdr.props(): any` -> `unknown`).
 * - Adding a concrete (non-optional) method to `View` fails `_view_sub_` and
 *   cascades through `ViewClass` (optional hooks like `resize?()` pass); adding
 *   a concrete base method can collide with existing mod subclasses, so blessing
 *   is intentional, though the error message cascades.
 * - Multi-overload callables with multiple same-arity overloads skip per-param
 *   object-property pairing in `checkInputPropertyPreservation` (remaining
 *   covered by `emitOverloadProbes`).
 * - Complex self-referential or conditional-type generic overloads fall back to
 *   the main structural assignability probe.
 * - Standalone exported types never referenced by any value export or global
 *   default to output checking (or input checking when the type is callable,
 *   e.g. `HandleLink`).
 */
export function checkApiCompatibility(
  oldKit: string,
  oldHerdr: string,
  newKit: string,
  newHerdr: string,
): CompatReport {
  const failures: Array<CompatFailure> = [];

  // Step 1: Compile standalone OLD and NEW bundles (caching OLD across repeated
  // checks against the same baseline). Fail on any NEW TypeScript diagnostic
  // not already in OLD (catches deleted imports, bad syntax, etc.).
  const oldCached = getOrCreateOldCache(oldKit, oldHerdr);
  const oldProg = oldCached.prog;
  const oldDiags = oldCached.diags;
  const newProg = createStandaloneProgram(newKit, newHerdr, oldProg);
  const newDiags = collectBundleDiagnostics(newProg);
  for (const diag of newDiags) {
    if (!oldDiags.has(diag)) {
      failures.push({ target: "declaration validity", message: diag });
    }
  }
  if (failures.length > 0) {
    return { ok: false, failures };
  }

  // Step 2: Check class visibility regressions (public -> private/protected),
  // dropped parameters, and input/output/global optional-property preservation.
  const { handles, emptyHandles } = collectHandleInterfaces(oldProg, newProg);
  checkClassVisibilityRegressions(oldProg, newProg, failures);
  checkInputPropertyPreservation(oldProg, newProg, handles, failures);

  // Step 3 & 4: Collect deep type polarities and namespace OLD/NEW bundles
  // (caching OLD polarities & namespaced source when OLD and handle sets match).
  const handlesSig =
    [...handles.entries()]
      .sort(([a], [b]) => a.localeCompare(b))
      .map(([m, s]) => `${m}:${[...s].sort().join(",")}`)
      .join("|") +
    "::" +
    [...emptyHandles.entries()]
      .sort(([a], [b]) => a.localeCompare(b))
      .map(([m, s]) => `${m}:${[...s].sort().join(",")}`)
      .join("|");

  let polarities: Map<string, PolarityInfo>;
  let oldNs: NamespacedApi;
  if (
    cachedOldPrep &&
    cachedOldPrep.kit === oldKit &&
    cachedOldPrep.herdr === oldHerdr &&
    cachedOldPrep.handlesSig === handlesSig
  ) {
    polarities = cachedOldPrep.polarities;
    oldNs = cachedOldPrep.oldNs;
  } else {
    polarities = collectTypePolarities(oldProg, handles);
    oldNs = namespaceDeclarations(oldKit, oldHerdr, "__old__/", handles, emptyHandles);
    cachedOldPrep = { kit: oldKit, herdr: oldHerdr, handlesSig, polarities, oldNs };
  }
  const newNs = namespaceDeclarations(newKit, newHerdr, "__new__/", handles, emptyHandles);

  const inspectFiles = new Map<string, string>([
    ["/runtime-builtins.d.ts", RUNTIME_BUILTINS_DTS],
    ["/old.d.ts", oldNs.source],
    ["/new.d.ts", newNs.source],
  ]);
  const inspectProgram = ts.createProgram(
    ["/runtime-builtins.d.ts", "/old.d.ts", "/new.d.ts"],
    COMPILER_OPTIONS,
    createVirtualHost(inspectFiles),
  );
  const checker = inspectProgram.getTypeChecker();

  const modulesToCheck = [...oldNs.modules];
  if (oldNs.hasGlobals) {
    modulesToCheck.push("__globals__");
  }

  const probeLines: Array<string> = [];
  const lineTargets = new Map<number, string>();
  const addLine = (line: string, target?: string) => {
    probeLines.push(line);
    if (target) {
      lineTargets.set(probeLines.length, target);
    }
  };
  addLine(`type __CtorParams<T> = T extends abstract new (...args: infer P) => any ? P : never;`);

  let aliasCounter = 0;

  const checkScope = (
    modName: string,
    oldExports: ReadonlyArray<ts.Symbol>,
    newExportsMap: Map<string, ts.Symbol>,
    oldExprPrefix: string,
    newExprPrefix: string,
    displayPrefix: string,
    scopeId: string,
    isModuleRoot: boolean,
  ) => {
    const scopeExportNames = new Set(
      oldExports.flatMap((e) => {
        const name = e.getName();
        return name.startsWith("__OldHandle_") ? [] : [name];
      }),
    );
    for (const oldExp of oldExports) {
      const expName = oldExp.getName();
      if (expName.startsWith("__OldHandle_")) {
        // Synthetic handle interface body generated for `OLD`; probed directly below.
        const handleName = expName.slice("__OldHandle_".length);
        const target = `${displayPrefix} > ${handleName}`;
        const safe = `${scopeId}_h_${identSafe(handleName)}`;
        const oldSym = resolveAliased(checker, oldExp);
        const newHandleExp = newExportsMap.get(handleName);
        if (!newHandleExp) {
          continue;
        }
        const newHandleSym = resolveAliased(checker, newHandleExp);
        const oldTp = getTypeParamsMeta(oldSym, inspectProgram, oldExprPrefix, scopeExportNames);
        const newTp = getTypeParamsMeta(newHandleSym, inspectProgram, newExprPrefix, scopeExportNames);
        if (oldTp.length === 0 && newTp.length === 0) {
          addLine(
            `const _h_${safe}: ${oldExprPrefix}.${expName} = null as unknown as ${newExprPrefix}.${handleName}; void _h_${safe};`,
            target,
          );
        } else {
          checkGenericTypeParams(
            target,
            oldTp,
            newTp,
            oldExprPrefix,
            newExprPrefix,
            expName,
            handleName,
            safe,
            "output",
            failures,
            addLine,
          );
        }
        continue;
      }

      const target = `${displayPrefix} > ${expName}`;
      const newExp = newExportsMap.get(expName);
      if (!newExp) {
        failures.push({ target, message: `export \`${expName}\` was removed or renamed` });
        continue;
      }

      const oldResolved = resolveAliased(checker, oldExp);
      const newResolved = resolveAliased(checker, newExp);
      const oldIsValue = Boolean(oldResolved.flags & ts.SymbolFlags.Value);
      const newIsValue = Boolean(newResolved.flags & ts.SymbolFlags.Value);
      const oldIsType = Boolean(oldResolved.flags & ts.SymbolFlags.Type);
      const newIsType = Boolean(newResolved.flags & ts.SymbolFlags.Type);
      const oldIsNamespace = Boolean(oldResolved.flags & (ts.SymbolFlags.ValueModule | ts.SymbolFlags.NamespaceModule));
      const newIsNamespace = Boolean(newResolved.flags & (ts.SymbolFlags.ValueModule | ts.SymbolFlags.NamespaceModule));

      if (oldIsValue && !newIsValue) {
        failures.push({ target, message: `value export \`${expName}\` is no longer a runtime value` });
        continue;
      }
      if (oldIsType && !newIsType) {
        failures.push({ target, message: `type export \`${expName}\` is no longer a type` });
        continue;
      }

      const safeExp = `${scopeId}_${identSafe(expName)}`;
      const isViewClass = oldResolved.getName() === "View" && Boolean(oldResolved.flags & ts.SymbolFlags.Class);

      // 1. Value exports (functions, consts, classes, vars, default)
      if (oldIsValue) {
        const oldValType = checker.getTypeOfSymbol(oldResolved);
        const newValType = checker.getTypeOfSymbol(newResolved);
        const oldIsTypeOnlyExport = (oldExp.getDeclarations() ?? []).some(
          (d) =>
            (ts.isExportSpecifier(d) && (d.isTypeOnly || d.parent.parent.isTypeOnly)) ||
            (ts.isExportDeclaration(d) && d.isTypeOnly),
        );

        if (expName === "default" && isModuleRoot) {
          addLine(`import OldDef_${scopeId} from ${JSON.stringify(`__old__/${modName}`)};`);
          addLine(`import NewDef_${scopeId} from ${JSON.stringify(`__new__/${modName}`)};`);
          addLine(
            `const _def_${scopeId}: typeof OldDef_${scopeId} = ${oldIsTypeOnlyExport ? `null as unknown as typeof NewDef_${scopeId}` : `NewDef_${scopeId}`}; void _def_${scopeId};`,
            target,
          );
        } else if (!isViewClass) {
          // Use value-position reference (`New.X`) when OLD exported a runtime
          // value so changing `export *` -> `export type *` fails with TS2339.
          addLine(
            `const _val_${safeExp}: typeof ${oldExprPrefix}.${expName} = ${oldIsTypeOnlyExport ? `null as unknown as typeof ${newExprPrefix}.${expName}` : `${newExprPrefix}.${expName}`}; void _val_${safeExp};`,
            target,
          );
        } else if (!oldIsTypeOnlyExport) {
          addLine(`void ${newExprPrefix}.${expName};`, target);
        }

        // Classes: check instance contract + constructors + instance/static overloads.
        if (oldResolved.flags & ts.SymbolFlags.Class) {
          const oldTp = getTypeParamsMeta(oldResolved, inspectProgram, oldExprPrefix, scopeExportNames);
          const newTp = getTypeParamsMeta(newResolved, inspectProgram, newExprPrefix, scopeExportNames);
          checkGenericTypeParams(
            target,
            oldTp,
            newTp,
            oldExprPrefix,
            newExprPrefix,
            expName,
            expName,
            safeExp,
            "output",
            failures,
            addLine,
          );

          if (isViewClass) {
            // Mods subclass `View`: hooks are rewritten to strict function-typed
            // properties so `_view_sub_` checks hook parameters as outputs Herdr
            // hands to mods (`New.Param <: Old.Param`) and hook returns as inputs
            // mods hand back (`Old.Return <: New.Return`). `_view_api_` checks
            // non-hook members only so widening `render` return stays valid.
            addLine(
              `const _view_sub_${safeExp}: ${newExprPrefix}.View = null as unknown as ${oldExprPrefix}.View; void _view_sub_${safeExp};`,
              target,
            );
            addLine(
              `const _view_api_${safeExp}: Omit<${oldExprPrefix}.View, "init" | "update" | "close" | "render"> = null as unknown as Omit<${newExprPrefix}.View, "init" | "update" | "close" | "render">; void _view_api_${safeExp};`,
              target,
            );
            addLine(
              `const _view_ctor_${safeExp}: (...args: __CtorParams<typeof ${oldExprPrefix}.View>) => void = null as unknown as (...args: __CtorParams<typeof ${newExprPrefix}.View>) => void; void _view_ctor_${safeExp};`,
              `${target} (constructor)`,
            );
          } else if (oldTp.length === 0) {
            addLine(
              `const _inst_${safeExp}: ${oldExprPrefix}.${expName} = null as unknown as ${newExprPrefix}.${expName}; void _inst_${safeExp};`,
              target,
            );
          }

          // Constructor overloads
          emitOverloadProbes(
            checker,
            oldValType.getConstructSignatures(),
            newValType.getConstructSignatures(),
            `new (null as unknown as typeof ${oldExprPrefix}.${expName})`,
            `new (null as unknown as typeof ${newExprPrefix}.${expName})`,
            `${safeExp}_ctor`,
            `${target} (constructor)`,
            addLine,
            true,
          );

          // Static method overloads on class
          for (const prop of oldValType.getProperties()) {
            const pName = prop.getName();
            if (pName === "prototype") {
              continue;
            }
            const nProp = newValType.getProperty(pName);
            if (!nProp) {
              continue;
            }
            emitOverloadProbes(
              checker,
              checker.getTypeOfSymbol(prop).getCallSignatures(),
              checker.getTypeOfSymbol(nProp).getCallSignatures(),
              `(null as unknown as typeof ${oldExprPrefix}.${expName}).${pName}`,
              `(null as unknown as typeof ${newExprPrefix}.${expName}).${pName}`,
              `${safeExp}_static_${identSafe(pName)}`,
              `${target}.${pName}`,
              addLine,
            );
          }

          // Instance method overloads on class
          const oldInstType = checker.getDeclaredTypeOfSymbol(oldResolved);
          const newInstType = checker.getDeclaredTypeOfSymbol(newResolved);
          const instArgs = oldTp.length > 0 ? `<${oldTp.map((tp) => tp.constraintText ?? "unknown").join(", ")}>` : "";
          for (const prop of oldInstType.getProperties()) {
            const mName = prop.getName();
            const nProp = newInstType.getProperty(mName);
            if (!nProp) {
              continue;
            }
            emitOverloadProbes(
              checker,
              checker.getTypeOfSymbol(prop).getCallSignatures(),
              checker.getTypeOfSymbol(nProp).getCallSignatures(),
              `(null as unknown as ${oldExprPrefix}.${expName}${instArgs}).${mName}`,
              `(null as unknown as ${newExprPrefix}.${expName}${instArgs}).${mName}`,
              `${safeExp}_inst_${identSafe(mName)}`,
              `${target}.${mName}`,
              addLine,
            );
          }
        } else if (expName !== "default") {
          // Function overloads
          emitOverloadProbes(
            checker,
            oldValType.getCallSignatures(),
            newValType.getCallSignatures(),
            `${oldExprPrefix}.${expName}`,
            `${newExprPrefix}.${expName}`,
            safeExp,
            target,
            addLine,
          );
        }
      }

      // 2. Recursively check nested namespaces (including type-only namespaces!)
      if (oldIsNamespace) {
        if (!newIsNamespace) {
          failures.push({ target, message: `namespace \`${expName}\` was removed` });
        } else {
          const oldSub = checker.getExportsOfModule(oldResolved);
          const newSub = new Map(checker.getExportsOfModule(newResolved).map((s) => [s.getName(), s]));
          checkScope(
            modName,
            oldSub,
            newSub,
            `${oldExprPrefix}.${expName}`,
            `${newExprPrefix}.${expName}`,
            target,
            `${safeExp}_ns`,
            false,
          );
        }
      }

      // 3. Exported non-class types & interfaces (generics, overloads, directional polarity)
      if (oldIsType && !(oldResolved.flags & ts.SymbolFlags.Class) && expName !== "default") {
        const isHandle = Boolean(handles.get(modName)?.has(expName));
        const oldDeclType = checker.getDeclaredTypeOfSymbol(oldResolved);
        const newDeclType = checker.getDeclaredTypeOfSymbol(newResolved);

        // Method overload-order probes on interfaces (including handle interfaces)
        const oldMethodOwner = isHandle ? `${oldExprPrefix}.__OldHandle_${expName}` : `${oldExprPrefix}.${expName}`;
        const oldTp = getTypeParamsMeta(oldResolved, inspectProgram, oldExprPrefix, scopeExportNames);
        const newTp = getTypeParamsMeta(newResolved, inspectProgram, newExprPrefix, scopeExportNames);
        const instArgs = oldTp.length > 0 ? `<${oldTp.map((tp) => tp.constraintText ?? "unknown").join(", ")}>` : "";

        const oldCheckSym = isHandle ? oldExports.find((e) => e.getName() === `__OldHandle_${expName}`) : oldExp;
        const oldInterfaceType = oldCheckSym
          ? checker.getDeclaredTypeOfSymbol(resolveAliased(checker, oldCheckSym))
          : oldDeclType;
        for (const prop of oldInterfaceType.getProperties()) {
          const mName = prop.getName();
          const nProp = newDeclType.getProperty(mName);
          if (!nProp) {
            continue;
          }
          emitOverloadProbes(
            checker,
            checker.getTypeOfSymbol(prop).getCallSignatures(),
            checker.getTypeOfSymbol(nProp).getCallSignatures(),
            `(null as unknown as ${oldMethodOwner}${instArgs}).${mName}`,
            `(null as unknown as ${newExprPrefix}.${expName}${instArgs}).${mName}`,
            `${safeExp}_m_${identSafe(mName)}`,
            `${target}.${mName}`,
            addLine,
          );
        }

        if (isHandle) {
          // Handle body already probed via `__OldHandle_<name>` above.
          continue;
        }

        const pol = polarities.get(expName);
        const isCallableType = oldDeclType.getCallSignatures().length > 0;
        let direction: "input" | "output" | "both";
        if (pol) {
          if (pol.input && pol.output) {
            direction = "both";
          } else if (pol.input) {
            direction = "input";
          } else {
            direction = "output";
          }
        } else {
          // Standalone exported type not referenced by any value export:
          // callable contracts (e.g. `HandleLink`) are implemented by mods (input),
          // standalone data types default to output.
          direction = isCallableType ? "input" : "output";
        }

        if (oldTp.length > 0 || newTp.length > 0) {
          checkGenericTypeParams(
            target,
            oldTp,
            newTp,
            oldExprPrefix,
            newExprPrefix,
            expName,
            expName,
            safeExp,
            direction,
            failures,
            addLine,
          );
        } else {
          if (direction === "input" || direction === "both") {
            addLine(
              `const _in_${safeExp}: ${newExprPrefix}.${expName} = null as unknown as ${oldExprPrefix}.${expName}; void _in_${safeExp};`,
              target,
            );
          }
          if (direction === "output" || direction === "both") {
            addLine(
              `const _out_${safeExp}: ${oldExprPrefix}.${expName} = null as unknown as ${newExprPrefix}.${expName}; void _out_${safeExp};`,
              target,
            );
          }
        }
      }
    }
  };

  for (const modName of modulesToCheck) {
    const displayMod = modName === "__globals__" ? "globals" : `module "${modName}"`;
    const oldSym = moduleSymbol(checker, `__old__/${modName}`);
    const newSym = moduleSymbol(checker, `__new__/${modName}`);

    if (!oldSym) {
      continue;
    }
    if (!newSym) {
      failures.push({ target: displayMod, message: `${displayMod} was removed` });
      continue;
    }

    const oldExports = checker.getExportsOfModule(oldSym);
    const newExportsMap = new Map(checker.getExportsOfModule(newSym).map((s) => [s.getName(), s]));

    const id = `${identSafe(modName)}_${aliasCounter++}`;
    const oldAlias = `Old_${id}`;
    const newAlias = `New_${id}`;
    addLine(`import * as ${oldAlias} from ${JSON.stringify(`__old__/${modName}`)};`);
    addLine(`import * as ${newAlias} from ${JSON.stringify(`__new__/${modName}`)};`);

    checkScope(modName, oldExports, newExportsMap, oldAlias, newAlias, displayMod, id, true);
  }

  // Step 5: Compile `probe.ts` alongside `old.d.ts` and `new.d.ts` (reusing
  // `inspectProgram` so TypeScript skips re-parsing unchanged `.d.ts` files).
  const probeSource = probeLines.join("\n") + "\n";
  const checkFiles = new Map<string, string>([
    ["/runtime-builtins.d.ts", RUNTIME_BUILTINS_DTS],
    ["/old.d.ts", oldNs.source],
    ["/new.d.ts", newNs.source],
    ["/probe.ts", probeSource],
  ]);
  const checkProgram = ts.createProgram(
    ["/runtime-builtins.d.ts", "/old.d.ts", "/new.d.ts", "/probe.ts"],
    COMPILER_OPTIONS,
    createVirtualHost(checkFiles),
    inspectProgram,
  );
  const probeSf = sourceFile(checkProgram, "/probe.ts");
  for (const diag of ts.getPreEmitDiagnostics(checkProgram, probeSf)) {
    const line = diag.start !== undefined ? probeSf.getLineAndCharacterOfPosition(diag.start).line + 1 : 0;
    const target = lineTargets.get(line) ?? `probe.ts:${line}`;
    failures.push({
      target,
      message: formatDiagnostic(diag),
    });
  }

  return { ok: failures.length === 0, failures };
}

function checkGenericTypeParams(
  target: string,
  oldTp: Array<TypeParamMeta>,
  newTp: Array<TypeParamMeta>,
  oldExprPrefix: string,
  newExprPrefix: string,
  oldTypeName: string,
  newTypeName: string,
  safeExp: string,
  direction: "input" | "output" | "both",
  failures: Array<CompatFailure>,
  addLine: (line: string, target?: string) => void,
) {
  if (oldTp.length === 0 && newTp.length === 0) {
    return;
  }

  const oldMinReq = oldTp.filter((p) => !p.hasDefault).length;
  const newMinReq = newTp.filter((p) => !p.hasDefault).length;
  if (newMinReq > oldMinReq) {
    failures.push({
      target,
      message: `generic \`${newTypeName}\` now requires ${newMinReq} type argument(s) (was ${oldMinReq})`,
    });
    return;
  }
  if (newTp.length < oldTp.length) {
    failures.push({
      target,
      message: `generic \`${newTypeName}\` now accepts at most ${newTp.length} type argument(s) (was ${oldTp.length})`,
    });
    return;
  }

  // Generic body + constraint check using OLD's own type parameters (no `any`!).
  // If NEW tightened a constraint (`<T>` -> `<T extends string>`), instantiating
  // `New.X<T>` inside `<T>(...)` fails immediately with TS2344.
  const tpDecls = oldTp
    .map((tp) => (tp.constraintText ? `${tp.name} extends ${tp.constraintText}` : tp.name))
    .join(", ");
  const tpArgs = oldTp.map((tp) => tp.name).join(", ");
  const oldRef = oldTp.length > 0 ? `${oldExprPrefix}.${oldTypeName}<${tpArgs}>` : `${oldExprPrefix}.${oldTypeName}`;
  const newRef = oldTp.length > 0 ? `${newExprPrefix}.${newTypeName}<${tpArgs}>` : `${newExprPrefix}.${newTypeName}`;

  if (direction === "input" || direction === "both") {
    addLine(
      `const _gen_in_${safeExp}: <${tpDecls}>(x: ${oldRef}) => ${newRef} = (x) => x; void _gen_in_${safeExp};`,
      target,
    );
  }
  if (direction === "output" || direction === "both") {
    addLine(
      `const _gen_out_${safeExp}: <${tpDecls}>(x: ${newRef}) => ${oldRef} = (x) => x; void _gen_out_${safeExp};`,
      target,
    );
  }

  // Default type-argument checks: for every omitted-argument arity valid in OLD,
  // verify OLD and NEW remain compatible when callers omit defaulted type args.
  for (let k = oldMinReq; k < oldTp.length; k++) {
    const partialDecls = oldTp
      .slice(0, k)
      .map((tp) => (tp.constraintText ? `${tp.name} extends ${tp.constraintText}` : tp.name))
      .join(", ");
    const partialArgs =
      k > 0
        ? `<${oldTp
            .slice(0, k)
            .map((tp) => tp.name)
            .join(", ")}>`
        : "";
    const genPrefix = k > 0 ? `<${partialDecls}>` : "";
    if (direction === "input" || direction === "both") {
      addLine(
        `const _gendef_in_${safeExp}_${k}: ${genPrefix}(x: ${oldExprPrefix}.${oldTypeName}${partialArgs}) => ${newExprPrefix}.${newTypeName}${partialArgs} = (x) => x; void _gendef_in_${safeExp}_${k};`,
        `${target} (default type args)`,
      );
    }
    if (direction === "output" || direction === "both") {
      addLine(
        `const _gendef_out_${safeExp}_${k}: ${genPrefix}(x: ${newExprPrefix}.${newTypeName}${partialArgs}) => ${oldExprPrefix}.${oldTypeName}${partialArgs} = (x) => x; void _gendef_out_${safeExp}_${k};`,
        `${target} (default type args)`,
      );
    }
  }
}

/**
 * Emits per-overload probes for functions, class methods (instance/static), and
 * constructors so reordering or removing an overload fails.
 *
 * Known limit: generic overloads substitute type parameters with their
 * constraint (or `unknown` if unconstrained); complex self-referential or
 * conditional-type overloads fall back to the main assignability probe.
 */
function emitOverloadProbes(
  checker: ts.TypeChecker,
  oldSigs: ReadonlyArray<ts.Signature>,
  newSigs: ReadonlyArray<ts.Signature>,
  oldExpr: string,
  newExpr: string,
  safeBase: string,
  target: string,
  addLine: (line: string, target?: string) => void,
  isConstructor = false,
) {
  if (oldSigs.length < 2 && newSigs.length < 2) {
    return;
  }

  const candidateSigs: ReadonlyArray<ts.Signature> = [...oldSigs, ...newSigs];
  const seenArgLists = new Set<string>();

  const instantiateParamType = (sig: ts.Signature, pType: ts.Type): string => {
    let typeStr = checker.typeToString(
      pType,
      undefined,
      ts.TypeFormatFlags.NoTruncation | ts.TypeFormatFlags.UseFullyQualifiedType,
    );
    // Substitute generic overload type parameters with their constraints (or `unknown`)
    // so generic overload reordering (e.g. `<T extends string>` vs `<T extends "a" | "b">`)
    // is probed with concrete argument types.
    if (sig.typeParameters && sig.typeParameters.length > 0) {
      for (const tp of sig.typeParameters) {
        const tpName = tp.getSymbol()?.getName();
        if (!tpName) {
          continue;
        }
        const constraint = tp.getConstraint();
        const replacement = constraint
          ? checker.typeToString(
              constraint,
              undefined,
              ts.TypeFormatFlags.NoTruncation | ts.TypeFormatFlags.UseFullyQualifiedType,
            )
          : "unknown";
        typeStr = typeStr.replaceAll(new RegExp(`\\b${tpName}\\b`, "g"), `(${replacement})`);
      }
    }
    return typeStr.replaceAll("__new__/", "__old__/");
  };

  candidateSigs.forEach((sig, idx) => {
    const params = sig.getParameters().filter((p) => p.getName() !== "this");
    const argExprs: Array<string> = [];
    for (const p of params) {
      const pDecl = p.valueDeclaration;
      if (pDecl && ts.isParameter(pDecl) && pDecl.dotDotDotToken) {
        return;
      }
      const pType = checker.getTypeOfSymbol(p);
      const concrete = instantiateParamType(sig, pType);
      argExprs.push(`(null as unknown as ${concrete})`);
    }
    const callArgs = argExprs.join(", ");
    if (seenArgLists.has(callArgs)) {
      return;
    }
    seenArgLists.add(callArgs);

    // For signatures coming from NEW, only probe if OLD also accepts that arity
    // and argument shape (skip genuinely new overloads that OLD never accepted).
    if (idx >= oldSigs.length) {
      const oldMatches = oldSigs.some((os) => {
        const op = os.getParameters().filter((p) => p.getName() !== "this");
        const minReq = op.filter(
          (p) =>
            !(
              p.valueDeclaration &&
              ts.isParameter(p.valueDeclaration) &&
              (p.valueDeclaration.questionToken || p.valueDeclaration.dotDotDotToken)
            ),
        ).length;
        if (params.length < minReq || params.length > op.length) {
          return false;
        }
        return params.every((p, i) => {
          const pType = checker.getTypeOfSymbol(p);
          const oType = checker.getTypeOfSymbol(op[i]);
          const pConc = pType.isTypeParameter() ? (pType.getConstraint() ?? pType) : pType;
          const oConc = oType.isTypeParameter() ? (oType.getConstraint() ?? oType) : oType;
          return checker.isTypeAssignableTo(pConc, oConc);
        });
      });
      if (!oldMatches) {
        return;
      }
    }

    if (isConstructor) {
      addLine(`const _ov_old_${safeBase}_${idx} = ${oldExpr}(${callArgs});`);
      addLine(
        `const _ov_new_${safeBase}_${idx}: typeof _ov_old_${safeBase}_${idx} = ${newExpr}(${callArgs}); void _ov_new_${safeBase}_${idx};`,
        `${target} (overload #${idx + 1})`,
      );
    } else {
      const oldCallee = oldExpr.startsWith("(") ? oldExpr : `(null as unknown as typeof ${oldExpr})`;
      const newCallee = newExpr.startsWith("(") ? newExpr : `(null as unknown as typeof ${newExpr})`;
      addLine(`const _ov_old_${safeBase}_${idx} = ${oldCallee}(${callArgs});`);
      addLine(
        `const _ov_new_${safeBase}_${idx}: typeof _ov_old_${safeBase}_${idx} = ${newCallee}(${callArgs}); void _ov_new_${safeBase}_${idx};`,
        `${target} (overload #${idx + 1})`,
      );
    }
  });
}

export function loadRepoApi(root = resolve(".")): {
  releasedKit: string;
  releasedHerdr: string;
  currentKit: string;
  currentHerdr: string;
} {
  return {
    releasedKit: readFileSync(join(root, "api/released/gpui-kit.d.ts"), "utf8"),
    releasedHerdr: readFileSync(join(root, "api/released/herdr.d.ts"), "utf8"),
    currentKit: readFileSync(join(root, "api/gpui-kit.d.ts"), "utf8"),
    currentHerdr: readFileSync(join(root, "api/herdr.d.ts"), "utf8"),
  };
}
