import { basename, dirname, join, relative, resolve } from "node:path";
import { emitted, frontendSources, sharedHelpers } from "./bundle";

const root = resolve(import.meta.dir, "../../defaults");
const modules = new Set(frontendSources().map(emitted));
const helpers = sharedHelpers(modules);

// The tests execute source, even before a build. Mirror the installed helper
// lookup for local JS imports without taking ownership of host mocks.
Bun.plugin({
  name: "herdr-installed-helpers",
  setup(build) {
    build.onResolve({ filter: /^\.{1,2}\/.*\.js$/ }, ({ importer, path }) => {
      const source = relative(root, importer);
      if (source.startsWith("..")) {
        return;
      }
      const local = join(dirname(source), path).replaceAll("\\", "/");
      const helper = helpers.get(basename(path));
      if (helper && !modules.has(local)) {
        return { path: join(root, helper.replace(/\.js$/, ".ts")) };
      }
    });
  },
});
