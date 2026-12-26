import { checkApiCompatibility } from "./compatibility";
import { expect, test } from "bun:test";
import { collectTypePolarities } from "./polarity";
import { createStandaloneProgram } from "./program";

test("only user types inside standard containers belong to the API", () => {
  const declarations = `declare module "fixture" {
    export interface Item { label: string }
    export function batch(items: ReadonlyArray<Item>): Promise<Item>;
  }`;
  const api = createStandaloneProgram(declarations, "");
  const uses = collectTypePolarities(api, new Map());
  expect(uses.get('"fixture".Item')).toEqual({ input: true, output: true });
  expect(uses.has("ReadonlyArray")).toBe(false);
  expect(uses.has("Promise")).toBe(false);
});

test("equally named exports in separate modules can change in different directions", () => {
  const declarations = `declare module "writes" {
    export type Mode = "a";
    export function set(mode: Mode): void;
  }
  declare module "reads" {
    export type Mode = "a" | "b";
    export function current(): Mode;
  }`;
  const changed = declarations.replace('Mode = "a";', 'Mode = "a" | "c";').replace('Mode = "a" | "b";', 'Mode = "b";');
  expect(checkApiCompatibility(declarations, "", changed, "").failures).toEqual([]);
  expect(checkApiCompatibility(changed, "", declarations, "").ok).toBe(false);
});

test("a constrained callback still exposes its input as an output of the host", () => {
  const declarations = `declare module "fixture" {
    export interface Message { text:string }
    export function watch<F extends (value: Message) => void>(subscriber:F):void;
  }`;
  const uses = collectTypePolarities(createStandaloneProgram(declarations, ""), new Map());
  expect(uses.get('"fixture".Message')).toEqual({ input: false, output: true });
});
