---
name: herdr-review
description: Review a Herdr Desktop diff for behavioral regressions across the Rust window, TypeScript mods, Core and installed user data. Use for code and PR reviews in this fork.
metadata:
  scope: repository
---

# Review a Desktop change

1. Establish the requested scope. For a PR verify the repository and base,
   then compare from the merge base with that branch, not necessarily `master`.
   For local changes include staged, unstaged and relevant new files. Review
   without editing unless the caller asked for corrections.
2. Trace one affected action from its caller to the [state owner](../../rust-conventions.md)
   and back to the visible result. Check a second entry point: for example,
   does a command work from a mod as well as a key? Would a reconnect, remote
   address or second screen change the result?
3. For [mods or defaults](../../mod-conventions.md), compare a fresh home with
   an upgrade. Check an existing plugin, saved props or an edited key file as
   appropriate. Don't accept regenerated snapshots as proof of compatibility.
4. Check for a regression test at the failing boundary. For visual claims use
   [isolated evidence](../herdr-ui-check/SKILL.md). Check the [owning guides](../../knowledge/README.md#knowledge-loop)
   and [CI coverage](../../../.github/workflows/ci.yml) for gaps.
5. Lead with reproducible findings: location, triggering state, observed or
   inferred consequence and missing protection. Separate verified results
   from source reasoning. If none, say so and identify remaining test gaps.
