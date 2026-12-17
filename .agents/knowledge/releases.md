# Upstream releases

These are upstream maintainer rules, not instructions to publish the fork.
Upstream PRs require passing CI and Can's approval and are squash-merged.
Only Can releases (a `v*` tag after the [API floor](../mod-conventions.md#mod-api-lock)
advances and `just pre-release` passes). Don't run release or upload recipes
for a development check.

## Update notes

Write [CHANGELOG.md](../../CHANGELOG.md) at release time from commits since the
last tag. Herdr displays it. Use `## [x.y.z] - YYYY-MM-DD`, `### New` and
`### Fixed`. One line per user-visible change, with the issue or PR number and
`thanks @name` for contributors. Omit internals and fixes for bugs that never shipped.

- Put `<!-- spotlight -->` below a version heading to open What's New once
  on update, including skipped versions. `<!-- spotlight macos linux -->`
  restricts that behavior to the named systems. Other platforms still get the
  corner notice and can open the notes manually.
- Put `<!-- only windows -->` immediately after an item to filter it and its
  media in both What's New and Settings → Updates. Place media below the marker.
  Both markers accept space-separated `macos`, `linux` and `windows`.
- Keep markers in the file. The [release workflow](../../.github/workflows/release.yml)
  uploads the changelog unchanged; [media checks](../../scripts/notes-media.ts)
  validate links rather than rewriting the notes.
