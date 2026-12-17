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
