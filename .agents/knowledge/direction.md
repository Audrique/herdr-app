# Decisions and direction

## Decisions in force

- **One Desktop release owns its shipped mods.** Change the host and bundled
  consumers together. A second implementation for an older host adds branches
  that the current product cannot exercise. Personal files and the documented
  [mod API](../mod-conventions.md#mod-api-lock) have real consumers. Test an
  upgrade when changing storage or an installation identity.
- **Keep the model independent of I/O.** Passing data across a crate boundary
  costs some conversion code. In return, model tests can exercise reconnects
  and layout merges without a display or Core. Connect platform services in
  the app. A new workspace edge needs a concrete reason and a [boundary test](../../scripts/quality/crates/dependencies.test.ts).
- **Share source, install locally.** [The bundler](../../scripts/frontend/bundle.ts)
  follows actual imports and writes a helper to each consumer's directory.
  The extra copies let QuickJS load a mod without traversing another mod's
  files. Keep one source of truth for a protocol and reject unreachable modules.
- **Keep data and actions distinct.** A stale read can be discarded. A command
  might already have changed a terminal, checkout or PR. Match its original
  target and require evidence of success before clearing local work. Test
  disappearance, delay and retry in the consuming view.

## Direction

Move decisions out of rendering when they can be expressed in terms of values
and tested without a window. Keep focus, scheduling, filesystem and command
effects at the owner that can verify current state. Remove the old path in the
same change. Prefer an explicit result over a second cache or readiness flag.

## Proposals

These are candidates for the next change in the area. They confer no new
runtime guarantees.

- If another command needs asynchronous placement, compare its cancellation
  and cleanup with [terminal launch](../../src/window/session/launch/mod.rs). Share a
  helper only if both can release the result after the window disappears.
  Prove the race with a replacement Core that reuses the same terminal ID.
- When adding a PR page, move its movement and selection rules into
  [navigation](../../defaults/mods/prs/pages/navigation.ts) before adding another
  handler to the view. Keep drawing local. Verify folding and fast repeated
  motion against a rendered, scrolled list.
- Before adding another terminal cache, measure unchanged rows, a one-row
  edit and a full resize in [drawing tests](../../src/terminal/render/rows.rs).
  Retain the simpler path if the proposed cache saves no work on those inputs.

The [migration record](../../docs/desktop-migration.md) maps retired package
patches to their current owners.
