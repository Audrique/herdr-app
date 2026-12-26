---
name: herdr-mod-change
description: Use when changing shipped TypeScript mods, frame screens, the Rust mod bridge, or Herdr and gpui-kit declarations.
metadata:
  scope: repository
---

# Change a Herdr Mod

Read the [mod conventions](../../mod-conventions.md) and apply the
[repository rules](../../../AGENTS.md) for approvals, manuals and verification.

1. For a view, trace its layout or overlay to `mod.json` and `main.ts`.
   For navigation, resolve [target capabilities](../../../defaults/ADDONS.md#managed-interaction-targets)
   before dispatch. For overlays use the [popup contract](../../../defaults/ADDONS.md#popup-interaction-contract)
   and test reordering before a queued action reaches its owner.
   For a shipped utility follow the [acceptance requirements](../../../defaults/ADDONS.md#acceptance-requirements-for-shipped-utilities).
   Test physical focus as well as the published mode: a native editor can
   accept text even when the Whistle field is still selected.
   Check the props it receives and whether other copies share its saved state.
   For terminal links, follow `link_handlers` to `link.ts`.
2. Trace `herdr` imports to `module()` in [src/mods/mod.rs](../../../src/mods/mod.rs),
   or `gpui-kit` imports to [herdr-shell](../../../crates/herdr-shell/src/).
   Match argument validation, return values and sync versus Promise behavior
   to the declaration. Preserve frame-only guards.
3. Run [the TypeScript checks](../../../DEVELOPMENT.md#typescript-frontend)
   and exercise the real entry point. For view logic use
   [mountInstalled](../../../tests/frontend/fixtures/mount.ts) with a small host and
   the installed `.js` path. [Settings](../../../tests/frontend/settings/preferences.test.ts)
   shows how to trigger a real handler. Avoid stripping imports or mocking
   modules process-wide. For GPUI behavior use [render tests](../../../src/mods/render_tests.rs)
   or [lifecycle tests](../../../src/mods/lifecycle_tests.rs).
4. For public API changes, follow the [lock steps](../../mod-conventions.md#mod-api-lock).
   Exercise new `herdr` functions in the [kitchen-sink fixture](../../../tests/fixtures/kitchen-sink/main.js)
   and update its [host stubs](../../../tests/kitchen_sink.rs). Test real handlers
   separately; the fixture does not call the app's `herdr` implementation.
