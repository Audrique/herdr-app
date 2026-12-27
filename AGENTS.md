# Working on Herdr Desktop

This is **Audrique/herdr-app**, a personal fork of the GPUI client. Read
`AGENTS.local.md` if present. Use the [knowledge index](.agents/knowledge/README.md)
to find the [state owner](.agents/knowledge/architecture.md), the relevant
conventions and [task guides](.agents/knowledge/README.md#skills).

- Target the current Desktop and the workflows people use here. Shipped mods
  and their host can change together. Remove obsolete fallbacks when replacing
  them. Protect personal files, saved work and the external Core protocol.
- Trace a user action to the code that owns it. Prefer a mod for presentation
  and interaction. Use Rust for native capabilities, state the app itself
  acts on or guarantees a mod cannot provide. Keep the decision in one place.
- Follow the [Rust conventions](.agents/rust-conventions.md#builders-and-typestate)
  for builders, one-way transitions and things that must be checked again.
- Start with [setup](DEVELOPMENT.md#first-checkout) and `just --list`. Use
  [TypeScript](DEVELOPMENT.md#typescript-frontend) for shipped views and helpers.
  Run a focused regression, then [just lint and just check](DEVELOPMENT.md#validation).
- Use a [private display, disposable home and separate Core](.agents/skills/herdr-ui-check/SKILL.md).
  Never launch a bare build, send input to a real desktop, or stop an unscoped
  app or Core. Use fixture repositories and fake GitHub for write paths.
  Leave trust grants, hook installation and API releases to the maintainer.
- Follow the [knowledge and lint loops](.agents/knowledge/README.md#knowledge-loop)
  after implementation and review fixes. Report the entry point tested,
  observed outcome and any gaps, including untested platforms.
- Target **Audrique/herdr-app** explicitly. Use a topic branch based on
  `master` or the verified predecessor of a stack. Never push to `main` or
  `master`. Write single-line, lowercase conventional commits without AI
  co-author lines. Leave PRs open for review. [Upstream submissions](CONTRIBUTING.md)
  and [releases](.agents/knowledge/releases.md) have separate rules.
