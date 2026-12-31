import { rebaseAllowed, rebaseStack } from "../../../../defaults/mods/prs/github/rebase.ts";
import { fakeClient } from "../fixtures/panel";
import { repository } from "../fixtures/merge";
import { baseLayer, liveTip } from "../fixtures/stacks";
import { expect, test } from "bun:test";
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

test("a stack rewrite is limited to complete, writable, same-repository chains", () => {
  const full = [baseLayer, liveTip];
  expect(rebaseAllowed(full, repository)).toBeTrue();
  expect(rebaseAllowed([baseLayer], repository)).toBeFalse();
  expect(rebaseAllowed(full, { ...repository, archived: true })).toBeFalse();
  expect(rebaseAllowed(full, { ...repository, permissions: {} })).toBeFalse();
  for (const change of [
    { headRefName: "master" },
    { headRefName: "main" },
    { headRefName: baseLayer.headRefName },
    { headRepository: { nameWithOwner: "fork/Repo" } },
    { baseRefOid: "moved" },
    { state: "MERGED" },
    { baseRefName: "other" },
  ]) {
    expect(rebaseAllowed([baseLayer, { ...liveTip, ...change }], repository)).toBeFalse();
  }
});

// Exercise Git itself with only a local bare remote. A concurrent change
// after the API read must reject the entire transaction, including layer 1.
test.skipIf(process.platform === "win32")(
  "isolated stack rebase preserves the checkout and never partially pushes",
  async () => {
    for (const scenario of [
      "success",
      "conflict",
      "lease",
      "retarget",
      "advanced",
      "amended",
      "rewritten",
      "account",
    ]) {
      const dir = mkdtempSync(join(tmpdir(), "herdr-test-stack-"));
      const remote = join(dir, "remote.git");
      const env = {
        PATH: process.env.PATH,
        HOME: dir,
        GIT_CONFIG_NOSYSTEM: "1",
        GIT_ALLOW_PROTOCOL: "file",
        GIT_AUTHOR_NAME: "Fixture",
        GIT_AUTHOR_EMAIL: "fixture@example.invalid",
        GIT_COMMITTER_NAME: "Fixture",
        GIT_COMMITTER_EMAIL: "fixture@example.invalid",
      };
      const git = (...args: Array<string>) => {
        const result = spawnSync("git", args, { cwd: dir, env, encoding: "utf8" });
        if (result.status !== 0) {
          throw new Error(result.stderr);
        }
        return result.stdout.trim();
      };
      let scratch = "";
      let pushes = 0;
      const run: Parameters<typeof rebaseStack>[3] = async (command, args = [], options) => {
        if (options?.cwd) {
          expect(options.cwd).toEqual(scratch);
        }
        const argv = args.map((arg) => (arg === "https://github.com/Owner/Repo.git" ? remote : arg));
        if (args.includes("push")) {
          pushes++;
          expect(args).toContain("--atomic");
          if (scenario === "lease") {
            git("--git-dir", remote, "update-ref", "refs/heads/topic", "master");
          }
        }
        const result = spawnSync(command, argv, { cwd: options?.cwd ?? dir, env, encoding: "utf8" });
        if (command === "mktemp") {
          scratch = result.stdout.trim();
        }
        return { code: result.status ?? 1, stderr: result.stderr, stdout: result.stdout };
      };
      try {
        git("init", "--quiet", "-b", "master");
        const commit = (name: string, file = name) => {
          writeFileSync(join(dir, file), name);
          git("add", file);
          git("commit", "-qm", name);
          return git("rev-parse", "HEAD");
        };
        commit("start");
        git("switch", "-c", "parent");
        let parent = commit("lower");
        if (scenario === "rewritten") {
          commit("discarded");
        }
        git("switch", "-c", "topic");
        const topic = commit("upper");
        if (scenario === "advanced" || scenario === "amended" || scenario === "rewritten") {
          git("switch", "parent");
          if (scenario !== "advanced") {
            git("commit", "--amend", "-qm", "replacement");
            parent = git("rev-parse", "HEAD");
          } else {
            parent = commit("extra");
          }
        }
        git("switch", "master");
        const trunk = commit("advance", scenario === "conflict" ? "upper" : "base");
        git("clone", "--bare", ".", remote);
        git("--git-dir", remote, "config", "uploadpack.allowFilter", "true");
        writeFileSync(join(dir, "start"), "uncommitted");
        const layers = [
          { ...baseLayer, baseRefOid: trunk, headRefOid: parent },
          { ...liveTip, baseRefOid: parent, headRefOid: topic },
        ];
        const client = fakeClient({
          policy: async () => repository,
          noRewrites: async () => scenario === "advanced",
          pull: async (number) =>
            number === 10 ? layers[0] : scenario === "retarget" ? { ...layers[1], baseRefName: "other" } : layers[1],
        });
        const outcome = rebaseStack(
          client,
          layers,
          repository,
          run,
          run,
          () => {},
          async () => {
            if (scenario === "account") {
              throw new Error("Account changed");
            }
          },
        );
        const ref = (name: string) => git("--git-dir", remote, "rev-parse", name);
        const success = scenario === "success" || scenario === "advanced";
        if (success) {
          expect(await outcome).toEqual({ note: "Rebased 2 PRs", changed: [10, 11] });
          expect(ref("topic^")).toBe(ref("parent"));
          expect(ref(scenario === "advanced" ? "parent^^" : "parent^")).toBe(trunk);
          expect(git("--git-dir", remote, "log", "--format=%s", "master..topic")).toBe(
            scenario === "advanced" ? "upper\nextra\nlower" : "upper\nlower",
          );
        } else {
          const failure = await outcome.catch(String);
          expect(failure).toMatch(
            scenario === "conflict"
              ? /#11 · Conflict/
              : scenario === "retarget" || scenario === "account"
                ? /changed/
                : scenario === "lease"
                  ? /rejected|failed/i
                  : /previous parent revision/,
          );
          expect(ref("parent")).toBe(parent);
          expect(ref("topic")).toBe(scenario === "lease" ? trunk : topic);
        }
        expect(pushes).toBe(success || scenario === "lease" ? 1 : 0);
        expect(ref("master")).toBe(trunk);
        expect(git("rev-parse", "HEAD")).toBe(trunk);
        expect(git("diff", "--name-only")).toBe("start");
        expect(scratch).toStartWith("/tmp/herdr-rebase.");
        expect(existsSync(scratch)).toBeFalse();
      } finally {
        rmSync(dir, { recursive: true, force: true });
      }
    }
  },
  30_000,
);
