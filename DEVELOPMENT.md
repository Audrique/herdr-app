# Developing the fork on Linux

Use a feature branch in **Audrique/herdr-app**. The fork's default branch is
`master`. No installation, dotfiles checkout or changes to a running Herdr are
needed. For the other platforms see [the native build instructions](README.md#build-from-source).

## First checkout

Install Git and Nix with flakes and `nix-command` enabled. Review
[flake.nix](flake.nix) and [flake.lock](flake.lock) before entering a shell.
Start at the repository root.

```sh
nix develop
just setup        # fetch pinned Ghostty and install frozen Bun dependencies
just check        # Linux lint, hook fixtures, tests and docs
```

For an isolated window, run `nix develop .#ui -c just smoke` after setup.
[The UI shell](scripts/desktop/ui-tools.nix) adds checksum-pinned Core 0.1.23 and
Worktrunk 0.85.1 to PATH. It leaves installed copies alone.

For one command use `nix develop -c just build`. With direnv and its shell
hook installed, review `.envrc` and run `direnv allow` in each trusted checkout
instead of entering `nix develop`. Approval of `.envrc` also trusts the flake
it loads: review changes before entering a branch. `just setup` never grants
approval. The [optional Worktrunk hooks](#optional-local-push-guard-and-worktrees)
include an explicit `direnv allow`.

The shell pins Rust 1.95, Zig 0.16 and Bun 1.4.4 to match CI. The first run
needs network access for Nix, Git submodules, Bun, Cargo and Zig dependencies.
Allow space and time for separate native builds. [GPUI tests](scripts/ci/test-base)
use their own lockfile and target directory. The interactive build optimizes
dependencies, while the test profile keeps compilation fast. The shell sets
up a Mesa lavapipe fallback for Vulkan tests without a GPU. It targets x86-64
and Arm64 Linux. The native macOS and Windows jobs remain separate.
If a fixture reports permission denied in a no-exec temporary directory,
set `HERDR_TEST_TMPDIR` to an existing writable, executable directory.
For missing tools, check `type -a bun node just biome cargo zig` inside the
shell. After switching worktrees run `just setup` in the new checkout.

On NixOS the dev shell sets Cargo's native runner to use bubblewrap (requires
user namespaces). The shell fixtures clear PATH and expect `/bin/bash`,
`/bin/sh` and `/usr/bin/printf` like Ubuntu. The runner supplies these in a
private mount namespace for `cargo test` and `cargo run`, without adding files
to the system. This is path compatibility, **not** a security sandbox.

Do **not** run the binary without arguments against your usual home or use
`just install` for testing. Herdr Core is an external program, not built or
updated by these recipes.

## TypeScript frontend

**TypeScript is the default language for bundled frontend code.** Edit the
`.ts` sources in [mods](defaults/mods/), [frame](defaults/frame/),
[add-ons](defaults/addons/) and [shared](defaults/shared/). Run `just setup`
once per checkout and again after lockfile changes. Cargo also needs Bun and
the project-local compiler when invoked directly.

| Command | What it checks or produces |
| --- | --- |
| `just typecheck` | Check QuickJS views, Node helpers, Bun tooling and tests without emitting JavaScript. |
| `bun run lint` | Run the same type-aware Oxlint command as `just lint` without building Rust. |
| `just build-frontend` | Runs `bun run build:frontend` to type-check and emit the production modules in `target/frontend/`. |
| `bun run test:scripts` | Tests routing, views and API compatibility. Focused runs such as `bun test tests/frontend/input/picker.test.ts` compile their inputs on demand. |
| `just build` | Cargo runs the same frontend build in its own `OUT_DIR` and embeds the modules and assets in the app. |

The [locked tools](package.json) use [Cloudflare's default Oxlint preset](oxlint.config.ts)
with type checking. The [fixture](scripts/quality/oxlint.test.ts) runs that command on
both valid code and mistakes such as unsafe assertions and floating promises.
`just test` builds the shipped frontend through Cargo. Use `just check` for
the repository-wide lint and tests. Generated JavaScript belongs in build output.

Run any of the three dependency checks from `just lint` on its own to
investigate a reported import path.

- `bun scripts/frontend/dependencies.ts` follows imports and re-exports,
  including type-only cycles. Keep wire contracts type-only. Pass host operations
  from `main.ts` through the smallest interface the consumer uses. The checker
  uses the emitted JavaScript to tell which imports actually load the host.
- `bun scripts/quality/crates/dependencies.ts` checks the locked Cargo graph. Wire workspace
  crates and platform adapters in Desktop. Keep QuickJS in the shell. New
  crates start independent of GPUI and of other workspace members.
- `cargo run --quiet --locked --profile test -p herdr-lint` checks
  [Desktop layers](.agents/knowledge/architecture.md#where-to-put-a-change),
  layout isolation in the model and the [shell boundaries](crates/herdr-lint/src/main.rs)
  between inputs, host policy, the VM and rendering.
  Pass window state to mod bindings at mount. The lint rejects direct
  thread-local declarations in bindings and snapshot readers. Keep window
  effects outside the readers so each view subscribes to its own window.
  Keep keymaps on the app. Shortcut parsers cannot import installation
  code, and the lint flags static locks in `src/keys`.
  It follows rooted paths and named crate-root imports across both Rust file
  layouts, including inactive platform branches and expression arguments to
  macros. It does not expand macros or resolve wildcard re-exports.

### Writing a view

- Name the view `main.ts` and a link handler `link.ts`. Keep view-specific
  code in that view's directory. Put reusable helpers in [shared](defaults/shared/).
  Use the emitted extension and the installed path, for example
  `import { DialogKeys } from "./shared/input/dialog-keys.js"` in `main.ts`.
  Add each new view root to `rootDirs` in [the view project](tsconfig.views.json).
  [The bundle planner](scripts/frontend/bundle.ts) follows imports and writes
  `bundle.json`. [build.rs](build.rs) embeds those files inside each mod,
  preserving subdirectories. Two features can both have a `state.ts`.
  A process launched outside the graph needs an entry in `installedModules`.
  Run `bun test scripts/frontend/bundle.test.ts` to catch unreachable modules,
  missing imports, name collisions and runtime boundary mistakes.
- Use `import type` for shared interfaces in [defaults/types](defaults/types/)
  and [the frontend types](defaults/frontend.ts). The strict QuickJS project
  uses the shipped [Herdr](api/herdr.d.ts) and [GPUI](api/gpui-kit.d.ts)
  declarations without DOM or Node globals. It skips checking declaration
  internals. The [API lock tests](scripts/api/compatibility.test.ts) separately check
  public compatibility against the released declarations.
- The automation helper uses `.mts` and a [Node project](tsconfig.node.json).
  Desktop launches the emitted `artifacts.mjs` with Node 22+.
  Keep Bun-only APIs in the [tools project](tsconfig.tools.json).

### JavaScript at runtime

The host loads ordinary JavaScript ES modules, including `main.js` and
`link.js` in personal mods. Existing mods keep working without a compiler.
The [kitchen-sink fixture](tests/fixtures/kitchen-sink/main.js) stays plain
JavaScript because the shell loads it directly and the API coverage check
parses its source. Vendored examples follow their own toolchains.

## Run the candidate

Use the UI shell for window checks, or bring a compatible `hc` and `wt`
on PATH. From the repository root after `just setup` run one of these recipes.

```sh
nix develop .#ui
just smoke        # automated, private headless Weston + Xwayland display
just dev          # manual use on your own display only
```

Both build first, clear inherited Core routing, and use a unique `/var/tmp`
directory for HOME, XDG data, sockets and app settings, plus a new Core
session. **Closing the dev window or pressing Ctrl-C discards the session and
its local terminals.** Don't do durable work there. This isolates app state,
not the filesystem, network or credentials in your environment. In a dev Space, `~/` points to that temporary home, not your usual one.
Use `~` for a disposable shell, or an existing absolute directory if you intend
to work there. Files in an outside directory are **not** disposable. The dev
window uses your real display. Never automate input on it. SIGKILL or a host
crash can prevent cleanup; do not use an unscoped `hc server stop`.

For [scheduled Briefs](docs/desktop.md#scheduled-briefs), `just dev` uses the
sibling `../agent-artifacts` Git checkout. Files written there survive the
disposable session. To test with fixtures, point `HERDR_ARTIFACTS_DIR` at a
temporary, initialized Git checkout named `agent-artifacts`. The automated
Desktop suites always use their own temporary homes and repositories.

`just smoke` opens a space, checks its active pane and Core terminal output,
captures a PNG and checks for reported window errors. It requires a working
Vulkan driver, not a physical display. It does not check pixel correctness,
remote connections or installed plugins. It runs separately from `just check`
so the latter needs no external Core. CI uses the Linux test binary and the
same pinned UI tools. For longer interactive headless
sessions, the existing `scripts/desktop/sandbox up` / `down` commands remain available.

Keep separate Cargo target directories for different checkouts and archived
revisions. Reusing one across older source timestamps can leave stale shell
artifacts or embedded mod lists. If a freshly launched candidate reports a
missing shared helper such as `field-outline.js`, verify the checkout and
target first. In a private build directory, `cargo clean -p herdr-shell -p herdr-app`
followed by `just smoke` rebuilds both without touching installed mods.

### Desktop interaction tests

In `nix develop .#ui`, run the suites that cover the change.

```sh
just test-ui                              # rebuild and run the default suites
just test-ui --browser-launcher           # add-on upgrade, synthetic profiles, terminal links and restart
just test-ui --browser-tab                # optional: real Chrome inside Herdr, a disposable X11 profile and form input
just test-ui --native-browser             # optional: WebKitGTK, synthetic form, restart, clear and stub external browser
just test-ui --first-session              # Welcome through the first split
just test-ui --fullscreen                 # Whistle pane and utility focus, geometry and restoration
just test-ui --automations                 # fixture agent, fake gh, restart and catch-up
just test-ui --artifacts                   # per-task and global Briefs with keyboard and pointer input
just test-ui --prs                        # private Git checkout and fake gh; no network
just test-ui --prs-merge                  # 24-layer stack, delayed replies and interrupted requests
just test-ui --dialogs --keep-shots       # retain evidence even on success
just test-ui --input-safety --space-forms --popup-fixes  # drafts, small screens and menus
just test-ui --session-setup --spaces    # setup failures, retry and real worktree startup
just test-ui --close --reopen            # reviewed closes, fresh shells and surviving panes
```

Each suite starts its own authenticated Xvfb display, app home and Core. The
keyboard and pointer driver checks the X server and window PIDs before input.
No physical display or inherited app routing is used. On an interaction failure,
the driver prints the scenario's file and line, saves the last screenshots,
window status and Whistle state under `/var/tmp` and prints the path. Delete
that directory when done. For a test-script-only change, `scripts/desktop-ui/test`
accepts the same options and skips the rebuild. The
Spaces suite needs JSON approvals from Worktrunk. Outside the UI shell,
check support with `wt config approvals list --help`. The suite inspects
hooks in a temporary Git repository.
The [session setup checks](scripts/desktop-ui/workspaces/session-setup.sh) use real
`/bin/sh`; the [worktree check](scripts/desktop-ui/workspaces/spaces.sh) uses a private
stand-in for `direnv`, never a real `.envrc` approval.

For `--browser-tab` (also `--browser`), use Google Chrome and the
[Linux X11 runtime](docs/browser.md#linux-x11). The driver starts Chrome
on its authenticated private Xvfb with a disposable profile. A loopback
page in the original window must see the embedded tab's storage event.
The driver verifies the native window's ancestry and profile before
typing, switches utilities and local spaces with a form in progress,
and verifies profile data after restart. Never redirect this scenario to
a real browser or display.

For `--native-browser`, follow the [WebKitGTK setup](docs/browser.md#linux-x11).
Keep WebKit's sandbox on. The driver puts only this suite's runtime
directory in a private directory under `/tmp`. WebKit maps `/var/tmp` to
`/tmp` inside the sandbox and needs its D-Bus proxy mount to stay distinct.
The [synthetic site](scripts/desktop-ui/browser/page.py) binds to loopback
and checks an expiring cookie and local storage after a full app restart.
The [test](scripts/desktop-ui/browser/native.sh) uses a stub Firefox,
checks the focus handoff and compares native pixels with a GPUI snapshot.

This suite covers the X11 host. On Windows the MSVC build links the
WebView2 SDK loader. The [Evergreen Runtime](docs/browser.md#windows)
is a separate requirement for interactive testing. The
[address and handoff tests](src/window/browser/navigation.rs) run on
every OS without launching a browser. For Windows UI verification, use a
disposable Windows VM with a fresh test user, app home and separate Core.
Use synthetic loopback data only. Check keyboard focus, a narrow panel,
redirects, Find, masking during a dialog, persistence across a full restart,
clear-data confirmation and the absence of page content in Herdr snapshots.
Never point the helper at an existing profile or use a debugging port.

`scripts/desktop-ui/test --help` lists the suites. The optional
`--legacy-whistle=/absolute/path` runs upgrade with a **trusted** unpacked
`whistle/` and `whistle-ui/` pair (the previous opt-in installer payload,
not a live home). This executes their JS in the test window. The managed
layout leaves custom keys alone; an explicitly activated legacy copy can
claim its own `mod:whistle` bindings. See the [migration map](docs/desktop-migration.md).

## Optional local push guard and worktrees

Review `lefthook.yml` and `scripts/repo-hooks/`, then run `just test-hooks`
(local scratch Git repositories only). To opt in manually, run `just install-hooks`
from the trusted dev shell. The guard rejects updates to remote `main` and
`master`, including force pushes and deletions. It's a reminder, not access
control: `--no-verify` can bypass it. Use a topic branch and target the fork.

For Worktrunk, have `wt`, `direnv`, Nix, Bash and Git on the launching process's
PATH. From the starting checkout inspect `.config/wt.toml`, `wt hook show` and
`wt config approvals list`. The two blocking `pre-start` commands run **in
parallel in the new checkout**:

- `direnv allow` trusts that checkout's `.envrc`, including the flake it loads.
  It doesn't activate the dev shell for the other command.
- `bash scripts/repo-hooks/setup.sh --nix` installs the shared guard. Only on
  first install does it enter `nix develop --no-update-lock-file` to get
  Lefthook 2. Desktop doesn't need Lefthook on PATH.

Review the **target** `.envrc`, `flake.nix`, `flake.lock`, installer and guard
before creating a worktree (e.g. `wt switch --create my-topic --base master`).
Worktrunk remembers command text, not script contents. Review **all** commands
and aliases before approving interactively or using `wt config approvals add`.
Clearing Worktrunk approvals with `wt config approvals clear` doesn't revoke
existing direnv grants (`direnv deny` in that checkout) or remove Git hooks.
Plain Git worktrees skip both setup commands. `just setup` remains separate.

**Shared files and recovery.** Inspect `$(git rev-parse --git-common-dir)/hooks/`.
New installs snapshot `pre-push` and `herdr-pre-push.yml` and link
`herdr-lefthook` to the absolute binary resolved at install time. This affects
**all linked worktrees**. Pushes don't enter Nix or load the pushing branch's
Lefthook config, and work outside the dev shell. The link isn't a Nix GC root:
if the binary disappears, pushes fail closed. Re-enter the original trusted
dev shell to restore it, or reinstall.

Setup refuses conflicting hooks and custom `core.hooksPath`. It leaves an
exact previous two-file install alone; keep pushing from the dev shell or
upgrade explicitly. To reinstall, inspect and move aside only the files and
link you installed, then run `just install-hooks` from a reviewed dev shell.
A failed `pre-start` can leave a worktree and either command's effects behind.
Check `git worktree list` and inspect that checkout before retrying only the
failed command there.

## Validation

| Linux recipe | Scope |
| --- | --- |
| `just format` | Write Rustfmt and Biome formatting across owned sources. |
| `just lint` | Read-only formatting, Cloudflare Oxlint, frontend and Rust dependency checks, Biome for the JS fixture, cargo-machete and workspace Clippy. |
| `just test` | Bun including API and bundle checks, Rust workspace, GPUI base and Python distribution tests. |
| `just check` | The [Linux CI](.github/workflows/ci.yml) recipe. Runs lint, hook fixtures, tests and the CLI documentation check. |
| `just smoke` and `just test-ui` | Separate checks with a real, isolated Core. CI also runs smoke on the already-built Linux test binary. |

Use `just format-check` for formatting alone. [Source selection](scripts/quality/format)
includes new non-ignored files and is independent of branch history. It omits
vendor sources and declaration snapshots. Oxlint handles TypeScript. Biome
lints the plain JavaScript [API fixture](tests/fixtures/kitchen-sink/main.js)
and formats both languages. Warnings fail lint. [Clippy](Cargo.toml) checks
all workspace targets without linting dependencies.

For a short loop run one Bun file or `cargo test --locked -p herdr-model`,
then the [relevant behavior checks](.agents/knowledge/architecture.md).
Changes to command help need `just docs-generate` and `just docs-check`.
For a dependency change inspect [the inventory](licenses/inventory.json),
follow [license setup](licenses/README.md) for cargo-about 0.9.3 and run
`just notices`. Review the generated notices.

CI separately runs dependency policy checks and platform tests. A Linux
pass cannot verify native macOS or Windows behavior. On those systems
`just check` runs the platform's `just test` recipe.
