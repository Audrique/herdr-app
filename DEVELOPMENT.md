# Developing the fork on Linux

Use a feature branch in **Audrique/herdr-app**. The fork's default branch is
`master`. No installation, dotfiles checkout or changes to a running Herdr are
needed. For the other platforms see [the native build instructions](README.md#build-from-source).

## First checkout

Start with Git and Nix (flakes and `nix-command` enabled). Review `flake.nix`
and `flake.lock` before entering the shell. From the repository root:

```sh
nix develop
just setup        # initialize pinned Ghostty and install frozen Bun dependencies
just build        # target/debug/herdr-app; does not launch or install it
just test         # Bun scripts, Rust app + shell, and Linux gpui-base tests
```

For one command use `nix develop -c just build`. With direnv and its shell
hook installed, review `.envrc` and run `direnv allow` in each trusted checkout
instead of entering `nix develop`. Approval of `.envrc` also trusts the flake
it loads: review changes before entering a branch. No setup step grants approval.

The shell pins Rust 1.95, Zig 0.16 and Bun 1.4.4 to match CI. The first run
needs network access for Nix, Git submodules, Bun, Cargo and Zig dependencies.
Allow space and time for two Rust builds: `scripts/test-base` has a separate
locked workspace and target directory. Linux graphics tests need a Vulkan
driver (Mesa lavapipe works without a GPU). The shell targets x86-64 and
Arm64 Linux; the native macOS and Windows jobs remain separate.

On NixOS the dev shell sets Cargo's native runner to use bubblewrap (requires
user namespaces). The shell fixtures clear PATH and expect `/bin/bash`,
`/bin/sh` and `/usr/bin/printf` like Ubuntu. The runner supplies these in a
private mount namespace for `cargo test` and `cargo run`, without adding files
to the system. This is path compatibility, **not** a security sandbox.

Do **not** run the binary without arguments against your usual home or use
`just install` for testing. Herdr Core is an external program, not built or
updated by these recipes.

## Optional local push guard and worktrees

Review `lefthook.yml` and `scripts/repo-hooks/`, then run `just test-hooks`
(local scratch Git repositories only). `just install-hooks` explicitly installs
snapshots of the launcher and config in the common Git directory's `hooks/`
as `pre-push` and `herdr-pre-push.yml`. This affects **all linked worktrees**,
including branches predating this tooling. Installation refuses conflicting
hooks and custom `core.hooksPath` settings. For removal or replacement inspect
those two files and remove only the copies you installed.

Push from the dev shell (Lefthook 2 must be on PATH). The guard rejects any
update to the remote branches `main` and `master`, including refspecs, force
pushes and deletions. It is a local reminder, not access control: `--no-verify`
can bypass it. Use a topic branch and target the fork, not upstream.

Worktrunk is optional. Use your host `wt` with `pre-start` support. From the
trusted starting checkout, inspect `wt hook show` and `.config/wt.toml`. The
only project command is `bash scripts/repo-hooks/setup.sh` (same shared install
as above). Run `wt switch --create my-topic --base master` from the dev shell
once the foundation is on `master`; until then use the stack tip as the base.
Review the approval prompt before allowing the hook. If you want persistent
approval, review **all** commands with `wt config approvals list` on recent
versions, then use `wt config approvals add` interactively. Trust is keyed to
command text, not the contents of the scripts: review the target checkout too.
Direnv approval and `just setup` remain separate per worktree. Plain Git
worktrees don't run Worktrunk hooks.

## Validation

```sh
just format          # writes changed Rust, JS and TS files
just format-check    # same selection, read-only
just lint            # Biome + Clippy (workspace, all targets, no dependencies)
just check           # formatting, lint, local hook tests, just test, docs-check
```

Formatting checks whole changed files, not just changed lines. The inherited
sources aren't uniformly formatted; don't rewrite them all. By default the
comparison is to `HEAD` (including staged and untracked non-ignored files).
To include commits, use e.g. `FORMAT_BASE=$(git merge-base origin/master HEAD) just check`.
Use your PR's actual base branch for stacked work. Vendor sources and `.d.ts`
API snapshots are out of scope. Rustfmt runs in edition 2024 without following
child modules; Biome covers JS/TS under `defaults`, `scripts` and `tests`.

Lint errors fail; warnings are visible but non-blocking. The four Biome rules
set to `warn` in `biome.json` and Clippy's non-octal permissions rule flag
existing code (including a test's `from_mode(0)`). This avoids editing shipped
mods or imposing a clean-slate warnings policy.

The existing Linux CI job uses the PR merge commit's first parent for
formatting (previous commit on `master`), runs Clippy with CI's faster build
profile, and enters the flake for formatting, JS lint and hook tests. The
native platform matrix and dependency checks remain in `.github/workflows/ci.yml`;
`just check` doesn't emulate other OSes, packaging or `cargo deny`.
