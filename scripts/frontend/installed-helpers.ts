import { posix, relative, resolve } from "node:path";

const root = resolve(import.meta.dir, "../../defaults");

// Run source tests before building. Only the installed shared/ directory
// is virtual. Bun can resolve sibling files and the host mocks itself.
Bun.plugin({
  name: "herdr-installed-helpers",
  setup(build) {
    build.onResolve({ filter: /^\.{1,2}\/.*\.js$/ }, ({ importer, path }) => {
      const source = relative(root, importer).replaceAll("\\", "/");
      if (source.startsWith("..") || source.startsWith("shared/")) {
        return;
      }
      const local = source.split("/").slice(2).join("/");
      const target = posix.join(posix.dirname(local), path);
      if (target.startsWith("shared/")) {
        return { path: resolve(root, target.replace(/\.js$/, ".ts")) };
      }
    });
  },
});
