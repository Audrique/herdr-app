# Rust conventions

## Native boundaries

Consult the [component map](knowledge/architecture.md) before choosing a crate.

- Resolve aliases and arguments in [commands](../src/commands/mod.rs). Declare
  pane and document requirements in [the catalog](../src/commands/catalog.rs). Exercise
  both the [control socket](../src/cli/control.rs) and the [window](../src/window/mod.rs)
  for a routing change. Regenerate references with `just docs-generate`.
- In [the mirror](../crates/herdr-model/src/mirror.rs), preserve unknown space
  and tab fields. [Sync](../src/core/sync.rs) flushes versioned snapshots.
  Test a conflict, reconnect or offline file edit before relying on persistence.
- A [Core](../src/core/mod.rs) address identifies a terminal. A pane ID identifies
  its place on screen. Qualify remote identities only where they cross the
  machine boundary. Respect [shared label semantics](../docs/labels.md).
- [Rendered callbacks](../crates/herdr-shell/src/quickjs/execution/events.rs)
  expire with their snapshot. Subscriptions can outlive it. Drop mutable
  borrows before calling into JS or running a cleanup that can reenter Rust.
  Check [workspace patches](../Cargo.toml) when tracing a dependency.
- Keep the owner of a native handle alive through its final callback.
  For unsafe code state the lifetime or layout guarantee at the call site.
  Remove comments that only describe the next line.

## Builders and typestate

- Give a builder its required inputs up front. Name optional behavior at the
  call site, as in the [command catalog](../src/commands/catalog.rs). A plain
  constructor is enough when there are no choices to make.
- Use typestate when a successful step changes which operations are legal.
  Consume the previous state. Keep the next state's constructor private and
  give it only the methods it can safely perform. A [recording](../crates/herdr-shell/src/quickjs/execution/callback/arena.rs)
  can retry or publish once. A [published snapshot](../crates/herdr-shell/src/view/snapshot.rs)
  owns the live handlers until the last frame releases it.
- Prefer distinct types when their data differs. Use a state parameter when
  phases carry the same identity forward. A [store write](../crates/herdr-storage/src/store/cache/mod.rs)
  goes from `DiskWrite<Pending>` to `DiskWrite<Completed>`. The cache accepts
  the completion once and verifies the ticket belongs to that cache.
- Use an enum for alternatives chosen at runtime. Check external inputs, permissions and current owners again at
  the point of use. A type cannot guarantee a folder still exists after an await.

## Test the contract

Name the condition and observable outcome. Keep pure state regressions next to
that state. Cover both sides of a boundary. A shared tab should survive a
round trip without carrying another screen’s focus. Use [window tests](../src/window/)
for GPUI interactions and [integration tests](../tests/) for binary or API contracts.
For a bug, reproduce the failure before fixing it when possible. Use
[smoke](skills/herdr-ui-check/SKILL.md) to verify integration after the focused test.

Gate by OS only where behavior differs. Explain the platform
quirk beside its `cfg!`. Isolate larger differences in a small module per concern. Test on the
affected OS and preserve the other platforms' behavior. Cross-compiling alone
doesn't verify Windows or macOS. Windows recipes default to PowerShell;
use `just --shell pwsh --shell-arg -Command <recipe>` for pwsh.
