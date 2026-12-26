import ts from "typescript";
import { hasModifier, identSafe, memberVisibility, moduleSymbol, resolveAliased, wrapHerdrModule } from "./program";

/**
 * Identifies "handle" interfaces in OLD: interfaces that represent host-created
 * runtime objects (interfaces with methods, or empty opaque handle interfaces
 * like `Path` / `BackgroundStop`), excluding pure factory helper types
 * (`ComponentType`, `PartType`, `WebSocketType`) and `OtpEvent`.
 *
 * A mod never constructs a handle from an object literal; Herdr creates the
 * NEW handle and hands it to the mod, which calls methods on it and passes it
 * back to Herdr APIs (`Input.new(state)`, `dock_area(area)`, etc.). Therefore
 * handle compatibility is always output-directional (`New.H <: Old.H`), so
 * adding a method to `Context`, `InputState`, or `NativeElement` is a pure
 * addition rather than a contravariant break.
 */
interface HandleSets {
  handles: Map<string, Set<string>>;
  emptyHandles: Map<string, Set<string>>;
}

export function collectHandleInterfaces(oldProg: ts.Program, newProg: ts.Program): HandleSets {
  const oldChecker = oldProg.getTypeChecker();
  const newChecker = newProg.getTypeChecker();
  const handles = new Map<string, Set<string>>();
  const emptyHandles = new Map<string, Set<string>>();

  const nonHandleNames = new Set(["ComponentType", "PartType", "WebSocketType", "OtpEvent"]);

  for (const oldMod of oldChecker.getAmbientModules()) {
    const modName = oldMod.getName().replaceAll(/^["']|["']$/g, "");
    const newMod = moduleSymbol(newChecker, modName);
    if (!newMod) {
      continue;
    }
    const newExports = new Map(newChecker.getExportsOfModule(newMod).map((s) => [s.getName(), s]));

    for (const exp of oldChecker.getExportsOfModule(oldMod)) {
      const name = exp.getName();
      if (nonHandleNames.has(name)) {
        continue;
      }
      const oldSym = resolveAliased(oldChecker, exp);
      if (!(oldSym.flags & ts.SymbolFlags.Interface) || oldSym.flags & ts.SymbolFlags.Class) {
        continue;
      }
      // Must also exist as a type in NEW so aliasing `Old.H = New.H` resolves cleanly.
      const newExp = newExports.get(name);
      if (!newExp) {
        continue;
      }
      const newSym = resolveAliased(newChecker, newExp);
      if (!(newSym.flags & ts.SymbolFlags.Type)) {
        continue;
      }

      const declType = oldChecker.getDeclaredTypeOfSymbol(oldSym);
      const props = declType.getProperties();
      const hasMethod = props.some((p) => oldChecker.getTypeOfSymbol(p).getCallSignatures().length > 0);
      const isEmptyOpaque =
        props.length === 0 &&
        declType.getNumberIndexType() === undefined &&
        declType.getStringIndexType() === undefined;
      if (hasMethod || isEmptyOpaque) {
        let set = handles.get(modName);
        if (!set) {
          set = new Set();
          handles.set(modName, set);
        }
        set.add(name);

        // Empty-body handle interfaces (e.g. `AsyncContext extends Context {}`,
        // `Path {}`, `BackgroundStop {}`) carry runtime-distinct identities
        // despite having no own structural members. Tag them with a nominal
        // brand during probe compilation so `AsyncContext -> Context` fails.
        const ifaceDecls = (oldSym.getDeclarations() ?? []).filter(ts.isInterfaceDeclaration);
        if (ifaceDecls.length > 0 && ifaceDecls.every((d) => d.members.length === 0)) {
          let emptySet = emptyHandles.get(modName);
          if (!emptySet) {
            emptySet = new Set();
            emptyHandles.set(modName, emptySet);
          }
          emptySet.add(name);
        }
      }
    }
  }

  return { handles, emptyHandles };
}

export interface TextEdit {
  start: number;
  end: number;
  text: string;
}

export interface NamespacedApi {
  source: string;
  modules: Array<string>;
  hasGlobals: boolean;
}

const enclosingTypeString = (decl: ts.InterfaceDeclaration | ts.ClassDeclaration): string | null => {
  const name = decl.name?.text;
  if (!name) {
    return null;
  }
  if (decl.typeParameters && decl.typeParameters.length > 0) {
    return `${name}<${decl.typeParameters.map((tp) => tp.name.text).join(", ")}>`;
  }
  return name;
};

/**
 * Rewrites a `.d.ts` bundle into a prefixed namespace (`__old__/` or `__new__/`)
 * for TypeScript assignability probing:
 * - Rewrites all method signatures on interfaces, object type literals, and
 *   non-`View` classes into call-signature properties (`m: { (a): R; (b): S }`)
 *   so TypeScript enforces `strictFunctionTypes` contravariance instead of
 *   method bivariance. Replaces polymorphic `: this` return types with the
 *   enclosing type name so nested call-signature properties bind `this` to the
 *   enclosing interface/class.
 * - Strips `private` (and non-`View` `protected`) class members after visibility
 *   regressions have been checked directly against the unrewritten AST, so
 *   unchanged classes with private fields do not fail with nominal-identity errors.
 * - In `OLD`, splits every handle interface `H` into:
 *     `export type H = import("__new__/M").H;`
 *     `export interface __OldHandle_H { ... }`
 *   so handle parameters receive the runtime's `New.H` (preventing false
 *   failures when `Context`/`InputState`/`NativeElement` gains a method AND
 *   preventing O(N^2) recursive instantiation on 3,300+ fluent methods), while
 *   keeping `New.NativeElement` 100% real (so `Omit<NativeElement, "child">`
 *   still fails) and checking every member of `__OldHandle_H` strictly once.
 */
export function namespaceDeclarations(
  kitDts: string,
  herdrDts: string,
  prefix: "__old__/" | "__new__/",
  handles: Map<string, Set<string>>,
  emptyHandles: Map<string, Set<string>>,
): NamespacedApi {
  const combined = `${kitDts.replaceAll("\r\n", "\n")}\n${wrapHerdrModule(herdrDts)}`;
  const sf = ts.createSourceFile("input.d.ts", combined, ts.ScriptTarget.ES2022, true);

  const declaredModules = new Set<string>();
  for (const stmt of sf.statements) {
    if (ts.isModuleDeclaration(stmt) && ts.isStringLiteral(stmt.name)) {
      declaredModules.add(stmt.name.text);
    }
  }

  const rewriteSpecifiersInSlice = (node: ts.Node, sliceStart: number, sliceEnd: number): string => {
    const localEdits: Array<TextEdit> = [];
    const walk = (n: ts.Node) => {
      if (ts.isModuleDeclaration(n) && ts.isStringLiteral(n.name) && declaredModules.has(n.name.text)) {
        localEdits.push({
          start: n.name.getStart(sf),
          end: n.name.getEnd(),
          text: JSON.stringify(`${prefix}${n.name.text}`),
        });
      } else if (
        (ts.isImportDeclaration(n) || ts.isExportDeclaration(n)) &&
        n.moduleSpecifier &&
        ts.isStringLiteral(n.moduleSpecifier) &&
        declaredModules.has(n.moduleSpecifier.text)
      ) {
        localEdits.push({
          start: n.moduleSpecifier.getStart(sf),
          end: n.moduleSpecifier.getEnd(),
          text: JSON.stringify(`${prefix}${n.moduleSpecifier.text}`),
        });
      } else if (
        ts.isImportTypeNode(n) &&
        ts.isLiteralTypeNode(n.argument) &&
        ts.isStringLiteral(n.argument.literal) &&
        declaredModules.has(n.argument.literal.text)
      ) {
        localEdits.push({
          start: n.argument.literal.getStart(sf),
          end: n.argument.literal.getEnd(),
          text: JSON.stringify(`${prefix}${n.argument.literal.text}`),
        });
      }
      ts.forEachChild(n, walk);
    };
    walk(node);
    localEdits.sort((a, b) => b.start - a.start);
    let text = combined.slice(sliceStart, sliceEnd);
    for (const e of localEdits) {
      if (e.start >= sliceStart && e.end <= sliceEnd) {
        text = text.slice(0, e.start - sliceStart) + e.text + text.slice(e.end - sliceStart);
      }
    }
    return text;
  };

  const rewriteSignatureBody = (
    member: ts.MethodSignature | ts.MethodDeclaration,
    enclosingTypeExpr: string | null,
  ): string => {
    const start = member.name.getEnd();
    const end = member.getEnd();
    const hasExplicitThisParam = member.parameters.some((p) => ts.isIdentifier(p.name) && p.name.text === "this");
    let hasThisType = false;
    const thisNodes: Array<ts.ThisTypeNode> = [];
    const localEdits: Array<TextEdit> = [];
    const walk = (n: ts.Node) => {
      if (
        ts.isImportTypeNode(n) &&
        ts.isLiteralTypeNode(n.argument) &&
        ts.isStringLiteral(n.argument.literal) &&
        declaredModules.has(n.argument.literal.text)
      ) {
        localEdits.push({
          start: n.argument.literal.getStart(sf),
          end: n.argument.literal.getEnd(),
          text: JSON.stringify(`${prefix}${n.argument.literal.text}`),
        });
      } else if (ts.isThisTypeNode(n)) {
        hasThisType = true;
        thisNodes.push(n);
      }
      ts.forEachChild(n, walk);
    };
    walk(member);

    // Preserve polymorphic `: this` chaining on sub-interfaces (e.g.
    // `TextViewElement` inheriting `NativeElement.on_token_click(): this`)
    // by rewriting to `<__Self extends Enclosing>(this: __Self, ...): __Self`
    // instead of flattening `this` to `Enclosing`.
    const polymorphicThis = hasThisType && enclosingTypeExpr !== null && !hasExplicitThisParam;
    for (const tn of thisNodes) {
      if (polymorphicThis) {
        localEdits.push({ start: tn.getStart(sf), end: tn.getEnd(), text: "__Self" });
      } else if (enclosingTypeExpr) {
        localEdits.push({ start: tn.getStart(sf), end: tn.getEnd(), text: enclosingTypeExpr });
      }
    }
    if (polymorphicThis) {
      const searchFrom = member.typeParameters && member.typeParameters.length > 0 ? member.typeParameters.end : start;
      const parenPos = combined.indexOf("(", searchFrom);
      if (parenPos >= start && parenPos < end) {
        if (member.typeParameters && member.typeParameters.length > 0) {
          const firstTpStart = member.typeParameters[0].getStart(sf);
          localEdits.push({
            start: firstTpStart,
            end: firstTpStart,
            text: `__Self extends ${enclosingTypeExpr}, `,
          });
        } else {
          localEdits.push({
            start: parenPos,
            end: parenPos,
            text: `<__Self extends ${enclosingTypeExpr}>`,
          });
        }
        localEdits.push({
          start: parenPos + 1,
          end: parenPos + 1,
          text: member.parameters.length > 0 ? "this: __Self, " : "this: __Self",
        });
      }
    }

    localEdits.sort((a, b) => b.start - a.start || b.end - a.end);
    let raw = combined.slice(start, end);
    for (const e of localEdits) {
      if (e.start >= start && e.end <= end) {
        raw = raw.slice(0, e.start - start) + e.text + raw.slice(e.end - start);
      }
    }
    return raw.trim().replace(/;$/, "").replace(/^\?/, "");
  };

  const edits: Array<TextEdit> = [];
  const emittedHandleAlias = new Set<string>();
  const emittedNominalBrand = new Set<string>();

  const rewriteContainerMembers = (
    members: ts.NodeArray<ts.TypeElement | ts.ClassElement>,
    enclosingTypeExpr: string | null,
    isClass: boolean,
    isViewClass: boolean,
  ) => {
    // Rewrite methods in interfaces, object type literals, and all classes
    // (including `View` hooks) into strict function-typed properties so
    // `strictFunctionTypes` applies everywhere instead of method bivariance.
    const grouped = new Map<
      string,
      {
        nameText: string;
        isStatic: boolean;
        isAbstract: boolean;
        isProtected: boolean;
        members: Array<ts.MethodSignature | ts.MethodDeclaration>;
      }
    >();

    for (const m of members) {
      if (isClass) {
        const vis = memberVisibility(m);
        if (vis === "private" || (!isViewClass && vis === "protected")) {
          edits.push({ start: m.getStart(sf), end: m.getEnd(), text: "" });
          continue;
        }
      }
      if ((ts.isMethodSignature(m) || ts.isMethodDeclaration(m)) && m.name) {
        const nameText = m.name.getText(sf);
        const isStatic = hasModifier(m, ts.SyntaxKind.StaticKeyword);
        const isAbstract = hasModifier(m, ts.SyntaxKind.AbstractKeyword);
        const isProtected = isViewClass && memberVisibility(m) === "protected";
        const key = `${isStatic ? "static:" : ""}${nameText}`;
        let entry = grouped.get(key);
        if (!entry) {
          entry = { nameText, isStatic, isAbstract, isProtected, members: [] };
          grouped.set(key, entry);
        }
        entry.members.push(m);
      }
    }

    for (const entry of grouped.values()) {
      const first = entry.members[0];
      const opt = entry.members.some((m) => Boolean(m.questionToken)) ? "?" : "";
      const modPrefix =
        (entry.isProtected ? "protected " : "") +
        (entry.isStatic ? "static " : "") +
        (entry.isAbstract ? "abstract " : "");
      const sigs = entry.members.map((m) => rewriteSignatureBody(m, enclosingTypeExpr));
      edits.push({
        start: first.getStart(sf),
        end: first.getEnd(),
        text: `${modPrefix}${entry.nameText}${opt}: { ${sigs.join("; ")} };`,
      });
      for (let i = 1; i < entry.members.length; i++) {
        edits.push({
          start: entry.members[i].getStart(sf),
          end: entry.members[i].getEnd(),
          text: "",
        });
      }
    }
  };

  let currentModule: string | null = null;
  const visit = (node: ts.Node) => {
    if (ts.isModuleDeclaration(node) && ts.isStringLiteral(node.name)) {
      const prev = currentModule;
      currentModule = node.name.text;
      if (declaredModules.has(currentModule)) {
        edits.push({
          start: node.name.getStart(sf),
          end: node.name.getEnd(),
          text: JSON.stringify(`${prefix}${currentModule}`),
        });
      }
      if (node.body) {
        visit(node.body);
      }
      currentModule = prev;
      return;
    }

    if (
      (ts.isImportDeclaration(node) || ts.isExportDeclaration(node)) &&
      node.moduleSpecifier &&
      ts.isStringLiteral(node.moduleSpecifier) &&
      declaredModules.has(node.moduleSpecifier.text)
    ) {
      edits.push({
        start: node.moduleSpecifier.getStart(sf),
        end: node.moduleSpecifier.getEnd(),
        text: JSON.stringify(`${prefix}${node.moduleSpecifier.text}`),
      });
      return;
    }

    if (
      ts.isImportTypeNode(node) &&
      ts.isLiteralTypeNode(node.argument) &&
      ts.isStringLiteral(node.argument.literal) &&
      declaredModules.has(node.argument.literal.text)
    ) {
      edits.push({
        start: node.argument.literal.getStart(sf),
        end: node.argument.literal.getEnd(),
        text: JSON.stringify(`${prefix}${node.argument.literal.text}`),
      });
    }

    if (ts.isInterfaceDeclaration(node)) {
      const name = node.name.text;
      const isHandle =
        prefix === "__old__/" && currentModule !== null && Boolean(handles.get(currentModule)?.has(name));
      if (isHandle) {
        const key = `${currentModule}::${name}`;
        const alreadyAliased = emittedHandleAlias.has(key);
        emittedHandleAlias.add(key);
        const typeParamDecl =
          node.typeParameters && node.typeParameters.length > 0
            ? `<${node.typeParameters.map((tp) => rewriteSpecifiersInSlice(tp, tp.getStart(sf), tp.getEnd())).join(", ")}>`
            : "";
        const typeParamArgs =
          node.typeParameters && node.typeParameters.length > 0
            ? `<${node.typeParameters.map((tp) => tp.name.text).join(", ")}>`
            : "";
        // Alias `Old.H` -> `New.H` (once), and rename the interface body to `__OldHandle_H`.
        const aliasDecl = alreadyAliased
          ? ""
          : `export type ${name}${typeParamDecl} = import(${JSON.stringify(`__new__/${currentModule}`)}).${name}${typeParamArgs};\n  `;
        const exportPrefix = hasModifier(node, ts.SyntaxKind.ExportKeyword) ? "export " : "";
        edits.push({
          start: node.getStart(sf),
          end: node.name.getEnd(),
          text: `${aliasDecl}${exportPrefix}interface __OldHandle_${name}`,
        });
      }
      if (currentModule !== null && emptyHandles.get(currentModule)?.has(name)) {
        const brandKey = `${prefix}${currentModule}::${name}`;
        if (!emittedNominalBrand.has(brandKey)) {
          emittedNominalBrand.add(brandKey);
          const braceIdx = combined.indexOf("{", node.name.getEnd());
          if (braceIdx >= 0 && braceIdx < node.getEnd()) {
            edits.push({
              start: braceIdx + 1,
              end: braceIdx + 1,
              text: ` readonly __nominal_${identSafe(name)}: ${JSON.stringify(`${currentModule}::${name}`)}; `,
            });
          }
        }
      }
      rewriteContainerMembers(node.members, enclosingTypeString(node), false, false);
      // Still visit inside non-method members (e.g. nested object type literals and import() types).
      for (const m of node.members) {
        if (!ts.isMethodSignature(m)) {
          visit(m);
        }
      }
      return;
    }

    if (ts.isClassDeclaration(node)) {
      const isViewClass = currentModule === "gpui-kit" && node.name?.text === "View";
      rewriteContainerMembers(node.members, enclosingTypeString(node), true, isViewClass);
      for (const m of node.members) {
        if (memberVisibility(m) === "private") {
          continue;
        }
        if (!isViewClass && memberVisibility(m) === "protected") {
          continue;
        }
        if (ts.isMethodDeclaration(m)) {
          continue;
        }
        visit(m);
      }
      return;
    }

    if (ts.isTypeLiteralNode(node)) {
      rewriteContainerMembers(node.members, null, false, false);
      for (const m of node.members) {
        if (!ts.isMethodSignature(m)) {
          visit(m);
        }
      }
      return;
    }

    ts.forEachChild(node, visit);
  };
  visit(sf);

  // Deduplicate & apply edits back-to-front within each top-level statement.
  edits.sort((a, b) => b.start - a.start || b.end - a.end);
  const applyEdits = (start: number, end: number): string => {
    let slice = combined.slice(start, end);
    let lastStart = Infinity;
    for (const edit of edits) {
      if (edit.start >= start && edit.end <= end) {
        if (edit.end > lastStart) {
          continue;
        } // Skip nested edit subsumed by outer edit
        const relStart = edit.start - start;
        const relEnd = edit.end - start;
        slice = slice.slice(0, relStart) + edit.text + slice.slice(relEnd);
        lastStart = edit.start;
      }
    }
    return slice;
  };

  const moduleBlocks: Array<string> = [];
  const globalStatements: Array<string> = [];

  for (const stmt of sf.statements) {
    const text = applyEdits(stmt.getStart(sf), stmt.getEnd());
    if (ts.isModuleDeclaration(stmt) && ts.isStringLiteral(stmt.name)) {
      moduleBlocks.push(text);
    } else {
      const promoted = text
        .replace(/^declare\s+(const|let|var|function|class|abstract\s+class|enum|namespace)\b/, "export $1")
        .replace(/^(interface|type)\b/, "export $1");
      globalStatements.push(`  ${promoted.replaceAll("\n", "\n  ")}`);
    }
  }

  let source = moduleBlocks.join("\n\n") + "\n";
  const hasGlobals = globalStatements.length > 0;
  if (hasGlobals) {
    source += `\ndeclare module ${JSON.stringify(`${prefix}__globals__`)} {\n${globalStatements.join("\n")}\n}\n`;
  }

  return {
    source,
    modules: [...declaredModules].sort(),
    hasGlobals,
  };
}
