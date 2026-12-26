import { posix } from "node:path";
import ts from "typescript";
import { frontendSources, emitted, installedModules } from "./bundle";
import { isObject, isArray, preferenceMap } from "../defaults/shared/json.ts";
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

function constructor<View extends object>(
  value: unknown,
  methods: Array<keyof View>,
): value is new (
  ...args: Array<unknown>
) => View {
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
  return { ...host, ...options, readCommand, strings, isObject, isArray, preferenceMap };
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

// Compile once, evaluate per mount. Resolve each import where the bundle puts
// it, including a helper's own imports. No process-wide module mocks.
type Override = (specifier: string) => object | undefined;
const factories = new Map<
  string,
  (load: (specifier: string) => object, exports: object, storage: unknown, globals: unknown) => void
>();

function prepare() {
  const sources = new Map(frontendSources().map((path) => [emitted(path), frontend(path)]));
  const installed = installedModules(sources);
  return (path: string) => {
    const source = installed.get(path);
    const code = source && sources.get(source);
    if (!source || code === undefined || !path.endsWith(".js")) {
      throw new Error(`No installed QuickJS module at ${path}`);
    }
    const previous = factories.get(source);
    if (previous) {
      return previous;
    }
    const { outputText } = ts.transpileModule(code, {
      compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2023 },
      fileName: source,
    });
    const evaluate = new Function("require", "exports", "localStorage", "globalThis", outputText);
    const factory = (load: (specifier: string) => object, output: object, storage: unknown, globals: unknown) => {
      evaluate.call(undefined, load, output, storage, globals);
    };
    factories.set(source, factory);
    return factory;
  };
}

let moduleAt: ReturnType<typeof prepare> | undefined;
function fixtureModules(host: object, override?: Override) {
  const loaded = new Map<string, object>();
  const storage = "localStorage" in host ? host.localStorage : undefined;
  const globals = "globalThis" in host ? host.globalThis : {};
  const resolveModule = (path: string): object => {
    const cached = loaded.get(path);
    if (cached) {
      return cached;
    }
    const output: object = {};
    loaded.set(path, output);
    const factory = (moduleAt ??= prepare())(path);
    factory(
      (specifier) => {
        if (!specifier.startsWith(".")) {
          return host;
        }
        const dependency = resolveModule(posix.join(posix.dirname(path), specifier));
        const extra = override?.(specifier);
        return extra ? { ...dependency, ...extra } : dependency;
      },
      output,
      storage,
      globals,
    );
    return output;
  };
  return resolveModule;
}

interface Fixture<View> {
  name?: string;
  args?: Array<unknown>;
  override?: Override;
  methods: [keyof View, ...Array<keyof View>];
}

export function mountInstalled<View extends object, Host = undefined>(
  path: string,
  host: object,
  { name = "default", args = [], override, methods }: Fixture<View>,
) {
  const exports = fixtureModules(host, override)(path);
  const ViewClass: unknown = Object.getOwnPropertyDescriptor(exports, name)?.value;
  if (!constructor<Host extends undefined ? View : Windowless<View, Host>>(ViewClass, methods)) {
    throw new Error(`${path} did not export ${name} with ${methods.join(", ")}`);
  }
  return new ViewClass(...args);
}

function exportsMethods<API extends object>(exports: object, methods: Array<keyof API>): exports is API {
  return methods.every((name) => typeof Object.getOwnPropertyDescriptor(exports, name)?.value === "function");
}

export function installedFunctions<API extends object>(
  path: string,
  host: object,
  ...methods: [keyof API, ...Array<keyof API>]
) {
  const exports = fixtureModules(host)(path);
  if (!exportsMethods<API>(exports, methods)) {
    throw new Error(`${path} does not export ${methods.join(", ")}`);
  }
  return exports;
}
