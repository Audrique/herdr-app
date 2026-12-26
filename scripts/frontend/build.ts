import { writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { bundle } from "./bundle";
import { frontendProjects } from "./compiler";

const args = Bun.argv.slice(2);
for (const project of frontendProjects) {
  const result = Bun.spawnSync([process.execPath, "node_modules/typescript/bin/tsc", "--project", project, ...args], {
    stdio: ["inherit", "inherit", "inherit"],
  });
  if (!result.success) {
    process.exit(result.exitCode || 1);
  }
}
if (!args.includes("--noEmit")) {
  const index = args.indexOf("--outDir");
  const outDir = index < 0 ? "target/frontend" : args[index + 1];
  writeFileSync(resolve(outDir, "bundle.json"), JSON.stringify(Object.fromEntries(bundle(outDir)), null, 2));
}
