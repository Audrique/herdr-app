---
name: herdr-review
description: Review a Herdr Desktop diff for behavioral regressions across the Rust window, TypeScript mods, Core and installed user data. Use for code and PR reviews in this fork.
metadata:
  scope: repository
---

# Review a Desktop change

1. Verify the fork and base, then compare from the merge base. For local work
   include staged, unstaged and relevant new files. Review without editing
   unless the caller asked for corrections.
2. Trace the affected action to its [state owner](../../knowledge/architecture.md)
   and back to the screen. Check a second entry point such as a key and the
   control socket. Look for an action that can reach a stale row, a new Core
   or another window after a delay. For a [Rust transition](../../rust-conventions.md#builders-and-typestate),
   check whether a caller can skip verification, publish twice or lose cleanup
   by abandoning a partially built value.
3. For [mods or defaults](../../mod-conventions.md), compare a fresh home with
   an upgrade. Inspect saved props, personal edits and recovery on write failure.
   Check the regression at that boundary and use [isolated evidence](../herdr-ui-check/SKILL.md)
   for visual claims.
4. Then review cost and maintainability. Look for a second owner, duplicate
   decoding or a compatibility branch without a current caller. Measure hot
   paths before claiming a speedup. The [duplicate scan](../../../scripts/quality/duplicates.ts)
   reports matching runs of ten trimmed code lines. For example, run
   `bun scripts/quality/duplicates.ts defaults/mods/prs/` to see matches involving that
   path. Inspect the decision they share. Similar fixtures and GPUI styling
   are common, so a match alone cannot fail CI. Suggest a [test or rule](../../knowledge/README.md#lint-loop)
   for recurring failures. Check [guides](../../knowledge/README.md#knowledge-loop)
   and [CI](../../../.github/workflows/ci.yml) for gaps.
5. For each finding give the location, triggering state, observed or
   inferred consequence and missing protection. Separate verified results
   from source reasoning. If none, say so and identify remaining test gaps.
