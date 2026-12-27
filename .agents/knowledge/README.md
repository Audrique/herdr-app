# Herdr knowledge index

| Question | Start here |
| --- | --- |
| Who owns this behavior and how can I test it? | [Current architecture](architecture.md) |
| Why is the boundary here? What could change next? | [Decisions and direction](direction.md) |
| How do I change a view, storage or the public mod API? | [Mod conventions](../mod-conventions.md) and [security](../../docs/security.md) |
| What happens across windows, terminals or machines? | [Rust conventions](../rust-conventions.md) |
| Which tools and checks do I need? | [Development](../../DEVELOPMENT.md), [recipes](../../justfile) and [CI](../../.github/workflows/ci.yml) |
| What used to live outside Desktop? | [Migration record](../../docs/desktop-migration.md) |
| How are upstream releases prepared? | [Release notes](releases.md) |

## Skills

Each guide works as plain Markdown. Open the one that matches the task.

- [herdr-mod-change](../skills/herdr-mod-change/SKILL.md) covers a shipped view and its Rust bridge.
- [herdr-ui-check](../skills/herdr-ui-check/SKILL.md) covers automation on a private display.
- [herdr-review](../skills/herdr-review/SKILL.md) traces a diff across state and persistence boundaries.

## Knowledge loop

Update the owner's guide in the same PR as a contract change. Replace a
superseded rule. Record the reason when the next reader could easily undo
a safety property. Keep proposals in [direction](direction.md) until shipped.

- Explain changed commands, settings, layouts and mod files in the installed
  [app home guide](../../defaults/AGENTS.md) alongside the code. Give a short
  example. Tests can check a name but cannot check an explanation.
- For agent-facing window behavior update [the --skill manual](../../src/SKILL.md).
  Regenerate [commands](../../docs/commands.md) from [the catalog](../../src/commands/catalog.rs)
  with `just docs-generate`.
- Link new repository guides here. Run [the guidance tests](../../scripts/quality/agent-guidance.test.ts)
  to check reachability, links and skill metadata. A review-only task reports gaps.

## Lint loop

Reproduce the mistake at the boundary that can detect it. Prefer an existing
compiler check, the [bundle planner](../../scripts/frontend/bundle.ts), a
[crate dependency check](../../scripts/quality/crates/dependencies.ts) or a behavior regression.
For a new gate show one accepted case, one rejected case and the command that
fails. Fix every existing violation before enabling it in [just lint or just test](../../justfile).
Keep the [published preset](../../oxlint.config.ts) intact. Avoid a second tool
for the same rule, baseline exceptions and suppressions. Leave judgments such
as whether similar code has the same owner to [review](../skills/herdr-review/SKILL.md).
