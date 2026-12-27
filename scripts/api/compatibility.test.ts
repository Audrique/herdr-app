import { expect, test } from "bun:test";
import { checkApiCompatibility, loadRepoApi } from "./compatibility";

// Compare the two real bundles once. Small declarations below isolate each
// compiler rule from unrelated changes in the generated and installed APIs.
test("installed public declarations satisfy the released mod API", () => {
  const { releasedKit, releasedHerdr, currentKit, currentHerdr } = loadRepoApi();
  const report = checkApiCompatibility(releasedKit, releasedHerdr, currentKit, currentHerdr);
  expect(report.failures, "See .agents/mod-conventions.md#mod-api-lock").toEqual([]);
}, 600_000);

const kit = `
declare module "gpui-shell" {
  export type LengthString = "1px" | "2px";
  export type Props = Record<string, unknown>;
}
declare module "gpui-kit" {
  export type DefiniteLength = number | import("gpui-shell").LengthString;
  export type Element = NativeElement;
  export type Role = "list" | "button";
  export function role(value: Role): void;
  export interface Entity { id: number }
  export interface Context {
    open_url(url: string): void;
    notify(target?: Entity): void;
  }
  export interface AsyncContext extends Context {}
  export abstract class View {
    constructor(props?: import("gpui-shell").Props);
    init?(props: unknown, cx: AsyncContext): void;
    abstract render(cx: Context): Element | Entity | string;
  }
  export interface NativeElement {
    on_click<Self extends Element>(this: Self, handler: (cx: Context) => void): Self;
    id<Self extends Element>(this: Self, name: string): Self;
    gap<Self extends Element>(this: Self, value: DefiniteLength): Self;
    child<Self extends Element>(this: Self, child: Element | Entity | string | number | boolean): Self;
    on_token_click(listener: (cx: Context) => void): this;
  }
  export function div(): NativeElement;
}
declare module "gpui-base" {
  import { NativeElement } from "gpui-kit";
  export interface TextViewElement extends NativeElement { selectable(): this }
  export interface InputContent { text: string }
  export interface InputState { value(): string; set_value(next: string | InputContent): void; }
  export interface InputRange { start: number; end: number }
}
declare module "gpui" { export * from "gpui-kit"; }
declare module "fs/promises" {
  export function readFile(path: string): Promise<Uint8Array>;
  export function readFile(path: string, encoding: "utf8" | { encoding: "utf8" }): Promise<string>;
}
declare module "path" { export function join(...parts: string[]): string; }
declare module "process" {
  export function nextTick(callback: (...args: unknown[]) => void, ...args: unknown[]): void;
  export function exit(code?: number): void;
}
declare module "buffer" { export class Buffer { toString(encoding?: string): string; } }
declare const console: { log(...values: unknown[]): void; };
declare function fetch(url: string, options?: { headers?: Record<string, string>; timeout?: number }): Promise<string>;
`;

const app = `
export interface OverlaySpec { title?: string; width?: number }
export function openOverlay(spec: OverlaySpec): void;
export type Status = "working" | "idle";
export interface PaneInfo { pane: string; cwd: string; status: Status; scroll?: number | null; }
export function panes(): PaneInfo[];
export interface ExecResult { code: number; stdout: string; }
export function exec(command: string, args?: string[], options?: { on?: string | null; timeout?: number }): Promise<ExecResult>;
export type LinkClick = { link: { type: "file"; path: string; line?: number; } | { type: "url"; url: string } };
export function click(): LinkClick;
export type Mode = "open" | "save";
export interface Options { mode: Mode }
export function choose(options: Options): void;
export type Placement = "top" | "bottom";
export function openSheet(at: Placement): void;
export class Widget { get label(): string; show(): void; }
export namespace Helpers { export interface X { a: string } }
export interface Box<T = string> { get(): T; }
`;

const sample = { kit, app };
function change(scope: keyof typeof sample, from: string, to: string) {
  const source = sample[scope];
  const changed = source.replace(from, to);
  expect(changed, from).not.toBe(source);
  return scope === "kit" ? checkApiCompatibility(kit, "", changed, "") : checkApiCompatibility("", app, "", changed);
}

type Mutation = [name: string, from: string, to: string, diagnostic?: string, target?: string];

function rejects(scope: keyof typeof sample, mutations: Array<Mutation>) {
  for (const [label, from, to, diagnostic, target] of mutations) {
    test(`rejects ${label}`, () => {
      const report = change(scope, from, to);
      expect(report.ok).toBe(false);
      if (target !== "declaration validity") {
        expect(report.failures.map((entry) => entry.target)).not.toContain("declaration validity");
      }
      if (diagnostic) {
        expect(report.failures).toContainEqual(
          expect.objectContaining({
            message: expect.stringContaining(diagnostic),
            target: expect.stringContaining(target ?? ""),
          }),
        );
      }
    });
  }
}

const notify = "notify(target?: Entity): void;";
const join = "join(...parts: string[])";
const render = "render(cx: Context): Element | Entity | string;";
rejects("kit", [
  ["a renamed generic method", "on_click<", "on_press<", "on_click"],
  ["a removed handle method", notify, "", "notify"],
  ["narrow URL input", "url: string): void", 'url: "https://only"): void'],
  ["a required notify target", "target?: Entity", "target: Entity"],
  ["a dropped notify target", notify, "notify(): void;"],
  ["narrow value input", "string | InputContent", "InputContent"],
  ["narrow length input", "value: DefiniteLength", 'value: "1px"'],
  ["narrow ID input", "name: string", 'name: "x"'],
  ["narrow child input", "string | number | boolean", "string"],
  ["a narrowed imported alias", 'number | import("gpui-shell").LengthString', "number"],
  [
    "a removed overload",
    'export function readFile(path: string, encoding: "utf8" | { encoding: "utf8" }): Promise<string>;',
    "",
  ],
  [
    "an omitted child on a returned handle",
    "div(): NativeElement",
    'div(): Omit<NativeElement, "child">',
    "child",
    "div",
  ],
  ["a private Buffer method", "toString(", "private toString(", "private"],
  ["a missing import", 'import { NativeElement } from "gpui-kit";', "", "Cannot find name", "declaration validity"],
  ["a nullable init context", "cx: AsyncContext", "cx: AsyncContext | null"],
  ["a synchronous init context", "cx: AsyncContext", "cx: Context"],
  ["an optional render context", "render(cx: Context)", "render(cx: Context | undefined)"],
  ["required View props", "constructor(props?:", "constructor(props:"],
  ["dropped process.exit code", "exit(code?: number)", "exit()"],
  ["a fluent method losing its receiver", "void): this;", "void): NativeElement;"],
  ["dropped global input options", "headers?: Record<string, string>;", ""],
  ["bounded rest arguments", join, "join(a: string, b: string)"],
  ["required first argument", join, "join(a: string, ...parts: string[])"],
  ["narrowed rest arguments", join, 'join(...parts: "a"[])'],
  ["removed global rest arguments", "log(...values: unknown[])", "log()"],
  [
    "removed callback and rest arguments",
    "nextTick(callback: (...args: unknown[]) => void, ...args: unknown[])",
    "nextTick(callback: () => void)",
  ],
  ["a value re-export becoming type-only", 'export * from "gpui-kit"', 'export type * from "gpui-kit"'],
  ["a readonly output property", "start: number", "readonly start: number"],
]);

rejects("app", [
  ["a new required input", "title?:", "requiredTitle: string; title?:", "requiredTitle", "openOverlay"],
  [
    "a new input via declaration merging",
    "export function openOverlay",
    "export interface OverlaySpec { mergedRequired: string } export function openOverlay",
    "mergedRequired",
    "openOverlay",
  ],
  ["a dropped inline option", "on?: string | null;", "", "`on`", "exec"],
  ["a dropped named option", "title?: string;", "", "`title`", "openOverlay"],
  ["a nullable output", "pane: string", "pane: string | null", "string | null", "panes"],
  ["a widened output union", '"idle"', '"idle" | "paused"', "paused"],
  ["an omitted options argument", ", options?: { on?: string | null; timeout?: number }", ""],
  ["a removed optional output", "scroll?: number | null;", ""],
  ["a removed optional union property", "line?: number;", ""],
  ["a removed nested export", "interface X", "interface Y"],
  ["a private method", "show():", "private show():", "private"],
  ["a removed getter", "get label(): string;", "", "label"],
  ["a changed handle default", "T = string", "T = number"],
  ["a dropped handle default", "T = string", "T"],
]);

for (const [label, scope, from, to] of [
  ["a Context method", "kit", notify, notify + " extra(): void;"],
  ["an InputState method", "kit", "value(): string;", "value(): string; clear(): void;"],
  [
    "a wider hook return and an optional hook",
    "kit",
    render,
    render.slice(0, -1) + " | null; resize?(cx: Context): void;",
  ],
  ["a getter", "app", "show():", "get extra(): number; show():"],
  ["a handle method", "app", "get(): T;", "get(): T; peek(): T;"],
  ["a wider native role", "kit", '"button"', '"button" | "custom"'],
  ["a wider input union", "app", '"bottom"', '"bottom" | "center"'],
  ["a wider nested input union", "app", '"save"', '"save" | "create"'],
  ["an optional Promise output", "app", "code: number;", "code: number; signal?: string;"],
  ["an optional array output", "app", "cwd: string;", "cwd: string; name?: string;"],
  ["an optional union property", "app", "line?: number;", "line?: number; end_line?: number;"],
  ["documentation", "app", "export function panes", "/** Returns panes. */ export function panes"],
] as const) {
  test(`allows ${label}`, () => {
    expect(change(scope, from, to).failures).toEqual([]);
  });
}

test("fails on overload reordering (functions, class methods, and generic overloads)", () => {
  const oldFn = `export function classify(x: string): string;\nexport function classify(x: "a" | "b"): number;`;
  const newFn = `export function classify(x: "a" | "b"): number;\nexport function classify(x: string): string;`;
  expect(checkApiCompatibility("", oldFn, "", newFn).ok).toBe(false);

  const oldCls = `export class X {\n  f(x: string): string;\n  f(x: "a" | "b"): number;\n}`;
  const newCls = `export class X {\n  f(x: "a" | "b"): number;\n  f(x: string): string;\n}`;
  expect(checkApiCompatibility("", oldCls, "", newCls).ok).toBe(false);

  const oldGen = `export function f<T extends string>(x: T): string;\nexport function f<T extends "a" | "b">(x: T): number;`;
  const newGen = `export function f<T extends "a" | "b">(x: T): number;\nexport function f<T extends string>(x: T): string;`;
  expect(checkApiCompatibility("", oldGen, "", newGen).ok).toBe(false);
});

test("fails on tightened generic constraints or changed generic defaults", () => {
  const oldConstraint = `export interface Box<T> { value: T; }`;
  const tightenedConstraint = `export interface Box<T extends string> { value: T; }`;
  expect(checkApiCompatibility("", oldConstraint, "", tightenedConstraint).ok).toBe(false);

  const oldDefault = `export interface Box<T = string> { value: T; }`;
  const changedDefault = `export interface Box<T = number> { value: T; }`;
  expect(checkApiCompatibility("", oldDefault, "", changedDefault).ok).toBe(false);
});

test("matching private fields and named generic constraints keep their identity", () => {
  const declaration = `export class Hidden { private value: string; show(): void; }
    export interface Base { x: string; }
    export interface Box<T extends Base> { value: T; }`;
  expect(checkApiCompatibility("", declaration, "", declaration).failures).toEqual([]);
});
