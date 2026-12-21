# Herdr Desktop repository guidance

This is **Audrique/herdr-app**, a fork of the native GPUI Desktop client.
Herdr Core runs the terminals and remains external. Read `AGENTS.local.md`
if present. Start with the [knowledge index](.agents/knowledge/README.md)
and load only the conventions and [skills](.agents/knowledge/README.md#skills)
that match the task. This file is for contributors, not installed app users.

## Before editing

- Preserve released behavior, mod compatibility and installed user data.
  Discuss breaking changes or removing compatibility code with the maintainer first.
- [TypeScript is the frontend default](DEVELOPMENT.md#typescript-frontend).
  Edit bundled `.ts` and `.mts` sources. Run `just typecheck` and
  `just build-frontend` before the relevant behavior checks.
- Prefer mods. Before growing the app model, machine layout documents, commands
  or shared mod APIs, answer: Does the app act on it? Can only the app see it?
  Can mods not do it correctly? If all three are no, keep it in mods, even at
  the cost of some repetition. For native changes, explain the boundary in the
  fork PR. Keep Core external and preserve its published protocol.
- Use [DEVELOPMENT.md](DEVELOPMENT.md) for the [Nix shell](flake.nix), setup,
  Worktrunk and hook approvals. Don't grant trust or install hooks implicitly.
  Discover recipes with `just --list`; inspect the [justfile](justfile) before
  running commands that write files, install software or update baselines.
- Never test against a real app home or Core session. Don't launch a bare debug
  binary, automate input on a real display, or stop, signal or restart someone
  else's app or Core. Use the [isolated UI workflow](.agents/skills/herdr-ui-check/SKILL.md).

## Before handing off

- Apply the [knowledge loop](.agents/knowledge/README.md#knowledge-loop), including
  after review fixes. Follow [validation](DEVELOPMENT.md#validation) for the
  actual diff. Report checks run and gaps; local checks aren't all of [CI](.github/workflows/ci.yml).
- Use a topic branch and target **Audrique/herdr-app** explicitly, not the
  upstream repository. The default base is `master`; for a stack, verify the
  predecessor. Never push directly to `main` or `master`. Write single-line,
  lowercase conventional commits without AI co-author lines.
- [Upstream contributions](CONTRIBUTING.md) and [release notes](.agents/knowledge/releases.md)
  have separate rules. Don't merge, bless APIs, tag or release as routine development.
