# Herdr knowledge index

Start at the owner of the behavior, not necessarily the file that draws it.

- **Window, model, terminal, Core protocol or platform behavior:** read the
  [Rust conventions](../rust-conventions.md) for boundaries and regression tests.
- **TypeScript, frame, layouts, key defaults or public mod API:** read the
  [mod conventions](../mod-conventions.md). For trust and permissions see
  [security and privacy](../../docs/security.md).
- **Development environment, hooks or CI:** [development guide](../../DEVELOPMENT.md),
  [recipes](../../justfile) and [native jobs](../../.github/workflows/ci.yml).
- **Release preparation only:** [release and changelog rules](releases.md).

## Skills

Use the linked file directly. In a trusted Pi project, use `/reload` after
edits, then e.g. `/skill:herdr-review`. Keep skill names aligned with their
directories and link new skills here. The [guidance tests](../../scripts/agent-guidance.test.ts)
check local links, simple heading anchors and skill metadata in the Bun suite.

- [herdr-mod-change](../skills/herdr-mod-change/SKILL.md) — change a shipped mod or its Rust bridge.
- [herdr-ui-check](../skills/herdr-ui-check/SKILL.md) — verify window behavior on a private display.
- [herdr-review](../skills/herdr-review/SKILL.md) — review a change across client, mod and persistence boundaries.

## Knowledge loop

When behavior changes, update the guide its consumer actually reads:

- In the **same commit**, explain new or changed commands, settings, layout or
  mod features and files in [defaults/AGENTS.md](../../defaults/AGENTS.md).
  The app writes this into the app home on startup. Keep it a map with short
  examples. Tests check command and settings names, not the explanations.
- For agent-facing window behavior update [src/SKILL.md](../../src/SKILL.md),
  the manual printed by `herdr-app --skill`. Neither shipped guide is a
  repository skill. Regenerate the [command reference](../../docs/commands.md)
  from [the catalog](../../src/commands.rs), not by hand.
- For a reusable development lesson, update the owning convention, skill or
  check in the same PR. Link to local evidence and explain what would break.
  Replace stale advice; skip one-off history and unimplemented plans. In a
  review-only task, flag gaps instead of editing.
