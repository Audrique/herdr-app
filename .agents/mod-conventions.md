# Mod Conventions

## Shipped Defaults

Follow [the TypeScript build](../DEVELOPMENT.md#writing-a-view). Run
`bun run lint` and `just build-frontend`. Keep shared runtime imports local
with `.js` extensions. A new entry outside `main.ts`, such as a separate link
handler, needs a root in [the bundle graph](../scripts/frontend/bundle.ts). Test its
[installed path](../scripts/frontend/bundle.test.ts).

[The installer](../src/workspace/install/mod.rs) reconciles the app home on startup.

- Herdr replaces shipped [mods](../defaults/mods/) and [layouts](../defaults/layouts/),
  moving edited versions to personal copies. On upgrade or retirement, remove
  only verified shipped files. Editor settings in a stock mod belong to the user.
  Layout clicks are stored separately.
  Herdr rewrites its own [frame screens](../defaults/frame/) (`frame-<name>`)
  without preserving edits.
- [Managed add-ons](../defaults/ADDONS.md) have a separate `installed-addons.json`.
  Preserve edited and untracked copies, including symlinks. The [editor helper](../crates/herdr-shell/src/typings/editor/mod.rs)
  creates `gpui-kit.d.ts` beside nested imports and `jsconfig.json` only at
  the root. Share the [editor file check](../crates/herdr-shell/src/application/watch.rs)
  across upgrades and reloads so opening a shipped view cannot block
  the next update. When renaming
  a block, verify [data imports](../src/workspace/install/tests.rs) using
  the complete props of the actual [main layout](../defaults/layouts/main.json).
- Herdr installs a missing `keys.json` from [Linux defaults](../defaults/keys.json),
  [Windows defaults](../src/keys/shipped/v0.1.20-keys.json) or
  [macOS defaults](../defaults/keys.macos.json). It upgrades only byte-for-byte
  matches of earlier shipped originals, never edited files. When changing defaults,
  keep release originals in [shipped keys](../src/keys/shipped/) and register them
  in the [platform lists](../src/keys/mod.rs).

## View State

Copies share module code. Keep per-copy state on the `View`, not at module scope.
Copies with the same mod and props share `localStorage`; preserve existing data.
A click or key event's `Context` expires when the handler returns. Inside
`cx.spawn(async (task) => …)`, pass `task` to helpers that notify the view
after a read. [The capture test](../scripts/frontend/context.test.ts) checks
async functions for references to an outer event context. Guard helper launches
and writes in `init()` with `checking()` because checks run real initialization.
See the [view rules](../defaults/AGENTS.md#a-mod).

At host, JSON and process boundaries check fields before trusting them.
[Preference defaults](../defaults/shared/json.ts) can recover a cosmetic setting.
Keep malformed draft data intact and surface the error. Await writes and tie
each late result to the original visit, run or row. Use names that distinguish
a visible index from a stable ID and a decoded result from a raw response.

For large collections, render just the visible rows. On a virtual list,
pass the selected index directly to `scroll_to_item`. The [native scroll
handle](../vendor/gpui-kit/crates/base/src/virtual_list.rs) scrolls just
enough to reveal it. Passing the first desired row can leave the cursor
offscreen. Test both ends in a [rendered frame](../scripts/desktop-ui/utilities/prs.sh)
because shared state can advance even when drawing fails. When two cards
have the same outline at the same coordinates, wait for a distinct frame
between them, such as the Back button after Shift+Tab from the content.

For wrapped prose or rows of unknown heights, use `list` with a
`ScrollHandle`. Give the list a definite height. Use `on_item_click` with
a stable key and keep multi-button rows outside the lazy renderer. Test
jumps over unmeasured rows and back to the start.

## Client shortcut recovery

The native and Whistle sections can fail independently. When changing
[shortcut validation](../defaults/addons/nix-whistle/bindings/preferences.ts), compare
the proposed return to typing with the first strokes in `herdr.keys()`.
Read that list alongside the client document in one synchronous step and
keep private command arguments out of diagnostics. The
[keyboard scenario](../scripts/desktop-ui/input/keyboard.sh) covers partial
reloads in both directions. Check the actual return to TYPE and empty
terminal input, since a correct-looking hint alone can hide a captured key.

## Mod API Lock

Follow the [repository boundaries](../AGENTS.md) before expanding shared APIs.
Keep the `herdr` exports in [the Rust bridge](../src/mods/host/mod.rs) in sync with
[the installed declarations](../api/herdr.d.ts). The [kitchen-sink test](../tests/kitchen_sink.rs)
exercises those exports and [smoke](../scripts/desktop/smoke) checks the installed file.

- After changing the [GPUI type generator](../crates/herdr-shell/src/typings/mod.rs), run
  `just api-update`. The [Rust check](../tests/api_lock.rs) compares its output with
  [gpui-kit.d.ts](../api/gpui-kit.d.ts). The [TypeScript check](../scripts/api/compatibility.test.ts)
  checks both APIs against the [released floor](../api/released/).
- During development leave `just api-bless` alone. It advances the
  released floor. For intentional public changes document the affected
  callers and follow the
  [upstream release rules](knowledge/releases.md).
