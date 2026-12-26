# Rust conventions

## Trace the owner

- **Commands:** keys, menus, mods and `herdr-app do` converge on the
  [catalog](../src/commands.rs) and `run_command` in [the window](../src/window.rs).
  Keep argument validation and errors consistent across callers. The
  [control socket](../src/control.rs) is a client of that path, not a second
  implementation. Regenerate docs with `just docs-generate` when the catalog changes.
- **State:** keep [the model](../crates/herdr-model/src/lib.rs) independent of GPUI. The window
  drives it. In [the mirror](../crates/herdr-model/src/mirror.rs), `Document` shares spaces, tabs
  and splits per machine; `View` keeps focus and zoom private. Preserve unknown
  space and tab fields across writes. [Sync](../src/mirror_sync.rs) flushes
  versioned snapshots, not queued operations. Test a conflict or reconnect
  before relying on an edit surviving one.
- **Layout files:** [layout clicks](../crates/herdr-model/src/layout_sync.rs) live separately from
  the [layout tree](../crates/herdr-model/src/layout.rs). A file edit must win over the older click
  for that field, including edits made while the app was closed.
- **Terminals:** the [Core connection](../src/hc.rs) carries RPCs and byte streams.
  A Core terminal address is not a pane ID. Qualify remote identities, not
  arbitrary mod props. Respect [shared label semantics](../docs/labels.md).
  Follow bytes and input through [the pane](../src/terminal.rs), [VT adapter](../src/vt.rs)
  and [Ghostty bindings](../crates/ghostty-sys/), not through the mod runtime.
- **Runtime:** [herdr-shell](../crates/herdr-shell/README.md) is maintained here.
  Keep app-specific host calls in [the bridge](../src/mods.rs). Check
  [workspace patches](../Cargo.toml) before assuming a dependency comes from crates.io.

## Test the contract

Name the condition and observable outcome. Keep pure state regressions next to
that state; test both sides of a boundary, e.g. a shared tab survives a round
trip but another screen's focus doesn't follow it. Use [window tests](../src/window/)
for GPUI interactions and [integration tests](../tests/) for binary or API contracts.
For a bug, reproduce the failure before fixing it when possible. A passing
[smoke check](skills/herdr-ui-check/SKILL.md) isn't a substitute for that regression.

Gate by OS only where behavior differs. Explain a one-line `cfg!` beside the
quirk; isolate larger differences in a small module per concern. Test on the
affected OS and preserve the other platforms' behavior. Cross-compiling alone
doesn't verify Windows or macOS. Windows recipes default to PowerShell;
use `just --shell pwsh --shell-arg -Command <recipe>` for pwsh.
