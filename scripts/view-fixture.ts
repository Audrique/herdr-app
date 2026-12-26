import { isObject, isArray } from "../defaults/shared/json.ts";
import { bindOptions, readCommand, strings } from "../defaults/shared/options.ts";
import { frontend } from "./frontend";
import type { Context } from "gpui-kit";

// Run the actual transpiled View with an isolated host.
// A mock context need only implement the calls exercised in this test.
// Keep the View's real method signatures, return values and state fields.
type ContextArgs<A extends Array<unknown>, Host> = {
  [K in keyof A]: A[K] extends Context ? Host : A[K];
};
export type Windowless<View, Host> = {
  [K in keyof View]: View[K] extends (...args: infer A) => infer R ? (...args: ContextArgs<A, Host>) => R : View[K];
};

function constructor<View extends object>(value: unknown, methods: Array<keyof View>): value is new () => View {
  if (typeof value !== "function") {
    return false;
  }
  const prototype: unknown = value.prototype;
  return (
    typeof prototype === "object" &&
    prototype !== null &&
    methods.every((key) => typeof Object.getOwnPropertyDescriptor(prototype, key)?.value === "function")
  );
}

export function withOptions<T extends { props(): object | null; closeOverlay?: (id: string) => void }>(host: T) {
  const options = bindOptions({ props: () => host.props(), closeOverlay: (id) => host.closeOverlay?.(id) });
  return { ...host, ...options, readCommand, strings, isObject, isArray };
}

export function viewSource(path: string, className: string) {
  const code = frontend(path)
    .replaceAll(/^import [^;]+;/gm, "")
    .replaceAll(/^export (default )?/gm, "");
  return code + "\nreturn " + className + ";";
}

export function mountView<View extends object, Host>(
  source: string,
  globals: object,
  ...methods: [keyof View, ...Array<keyof View>]
) {
  const factory = new Function(...Object.keys(globals), source);
  const args: Array<unknown> = Object.values(globals);
  const ViewClass: unknown = factory.call(undefined, ...args);
  if (!constructor<Windowless<View, Host>>(ViewClass, methods)) {
    throw new Error(`Fixture did not export a View with ${methods.join(", ")}`);
  }
  return new ViewClass();
}
