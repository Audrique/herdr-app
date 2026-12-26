// Keep the Node helpers separate. Node globals and modules are unavailable in
// the QuickJS views. Both compilations accept the same --noEmit or --outDir.
for (const project of ["tsconfig.json", "tsconfig.browser.json"]) {
  const result = Bun.spawnSync(
    [process.execPath, "node_modules/typescript/bin/tsc", "--project", project, ...Bun.argv.slice(2)],
    { stdio: ["inherit", "inherit", "inherit"] },
  );
  if (!result.success) {
    process.exit(result.exitCode || 1);
  }
}
