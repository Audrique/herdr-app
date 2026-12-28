# Current architecture

Herdr Desktop owns the window. Core is an external process that owns running
terminals. [The app](../../src/main.rs) connects the model, shell and terminal.
The app and shell share storage. [The crate lint](../../scripts/quality/crates/dependencies.ts)
checks the dependency directions below, including renamed and platform dependencies.

| Owner | What belongs here | First regression to run |
| --- | --- | --- |
| [herdr-lint](../../crates/herdr-lint/src/) | Checks Rust dependency direction without building Desktop. | `cargo test --locked -p herdr-lint` |
| [herdr-model](../../crates/herdr-model/src/lib.rs) | Spaces, tabs, splits, layout files and per-machine documents. No GPUI, filesystem writes or RPCs. | `cargo test --locked -p herdr-model` |
| [herdr-shell](../../crates/herdr-shell/src/) | GPUI views, the QuickJS runtime, host capabilities and per-copy lifetimes. | `cargo test --locked -p herdr-shell --lib` |
| [ghostty-sys](../../crates/ghostty-sys/) | Bindings to the pinned terminal library. [VT](../../src/terminal/vt/mod.rs) owns native handles and [the pane](../../src/terminal/mod.rs) turns snapshots into frames. | `cargo test --locked -p herdr-app --bin herdr-app -- vt:: terminal::` |
| [herdr-storage](../../crates/herdr-storage/src/) | Atomic file replacement and the on-disk mod store format, shared by Desktop and the shell. | `cargo test --locked -p herdr-storage` |

## Where to put a change

Name a directory for the behavior it owns. Read the file name together with
its path. For example, [render/diff/files.ts](../../defaults/mods/prs/render/diff/files.ts)
draws the list of changed files. [changes/browser.ts](../../defaults/mods/prs/pages/changes/browser.ts)
owns filtering and selection. Name a function for the action it performs.

Keep the entry point small enough to show what a caller can do. Hide the
steps, state and tests behind that interface. When siblings crowd a directory,
look for a workflow they can own together. File counts and length prompt a
review. Splitting a function into forwarding layers makes it harder to follow.
For Rust, keep a parent module in its directory as `mod.rs` and keep leaf
modules in individual files. The [workspace tests](../../tests/workspace.rs) flag a
parent split across a sibling file and directory.

[Desktop imports](../../crates/herdr-lint/src/main.rs) point toward the top of
this table. Peers have separate jobs. Supply data or a callback when a lower
layer needs a decision from its caller.

| Desktop modules | Ownership |
| --- | --- |
| [commands](../../src/commands/mod.rs), [platform](../../src/platform/mod.rs), [bench](../../src/bench.rs) | Command contracts, OS services and counters |
| [workspace](../../src/workspace/mod.rs) | Files, programs and [effective settings](../../src/workspace/settings/mod.rs) |
| [core](../../src/core/mod.rs), [keys](../../src/keys/mod.rs) | Core communication and native keymaps |
| [terminal](../../src/terminal/mod.rs) | Pane state and rendering |
| [mods](../../src/mods/mod.rs) | Script bridge and snapshots |
| [cli](../../src/cli/mod.rs), [window](../../src/window/mod.rs) | CLI and socket adapters, live window and [setup](../../src/window/startup/setup.rs) |

In the shell, [QuickJS](../../crates/herdr-shell/src/quickjs/views/render.rs)
records [descriptions](../../crates/herdr-shell/src/view/spec/mod.rs).
Only native views and the mount check call the [renderer](../../crates/herdr-shell/src/materialize/mod.rs).
Keep the callback scope alive through replay, including on a dock cache hit.
A [snapshot recording](../../crates/herdr-shell/src/quickjs/execution/callback/arena.rs)
publishes a claimed root and a range of handler IDs together. Each copy gets
its host functions and exit handler from the same [policy](../../crates/herdr-shell/src/host/policy.rs).
Use [bounded process reads](../../crates/herdr-shell/src/host/process.rs)
for host tools, including [Git dependencies](../../crates/herdr-shell/src/application/dependencies/git.rs).
Share [style names and roles](../../crates/herdr-shell/src/components/) with type
generation without calling the renderer.

[View dependencies](../../scripts/frontend/dependencies.ts) flow from entry
points to consumers and shared contracts. PR pages own measurements used
by both navigation and rendering. Whistle publishes [wire values](../../defaults/types/whistle.ts)
from its [private model](../../defaults/addons/nix-whistle/model.ts). Keep the
host out of the router, list selection, PR pages, session, GitHub logic and automation rules,
including via shared helpers. Pass in a snapshot or an operation instead.

## Follow an action

- A key, menu, mod or [control request](../../src/cli/control.rs) enters the
  [command catalog](../../src/commands/catalog.rs). The [window](../../src/window/mod.rs)
  applies it. [Slot traversal](../../src/window/views/slots.rs) decides which
  copies and terminals survive a layout change.
- A [terminal launch](../../src/window/session/launch/mod.rs) captures its Core
  connection and destination before leaving the UI thread. [Run](../../src/window/session/launch/run.rs)
  consumes the command. Recheck the connection and destination before
  [placing the terminal](../../src/window/session/launch/placement.rs). Only a placed
  pane can advance a [saved session](../../src/window/session/launch/project.rs).
  After a partial start, preserve earlier panes and report the failed step.
  Replaying the whole plan could run a command twice.
- Recently Closed [captures](../../src/window/session/launch/reopen/capture.rs) a
  nonempty local plan and directory identities before stopping terminals.
  Store it only on successful shutdown. [Reopening](../../src/window/session/launch/reopen/plan.rs)
  checks the original terminals with Core and verifies the folders at each step.
- The window selects the [keyboard owner](../../src/keys/mode.rs) and supplies
  each [terminal](../../src/terminal/mod.rs) with the current inventory, handlers
  and keyboard mode. [Link detection](../../src/terminal/links/detect/mod.rs)
  checks live addresses against that inventory. Send terminal events back to
  the window for overlays. Keep the mod host out of terminal input and drawing.
- Each window owns its [home watcher](../../src/workspace/watch/mod.rs). Update
  source revisions on receipt, then apply each distinct path once per burst.
  [Folder subscriptions](../../src/workspace/watch/folders/mod.rs) share a worker
  per canonical folder. Start it outside the registry lock and release it
  when the last waiting caller cancels.
- [Source polling](../../crates/herdr-shell/src/application/watch.rs) tracks file metadata without a VM.
  [Live reload](../../crates/herdr-shell/src/application/mount/reload.rs)
  and [close](../../crates/herdr-shell/src/quickjs/views/lifecycle.rs) require
  the runtime that mounted the root. Keep the current script and its tasks
  until the replacement initializes. When GPUI releases the root, retire
  the script the [view](../../crates/herdr-shell/src/view/mod.rs) owns then.
  Revoke its modules on final release. A frame can outlive the root and retain
  handles captured by host callbacks.
- [Window bindings](../../crates/herdr-shell/src/quickjs/bindings/window/mod.rs)
  check the script phase before a command runs. [Dialogs and sheets](../../crates/herdr-shell/src/view/root/modals.rs)
  inherit their opening copy's generation as nested views. When a generation
  retires, skip its layers in the focus path and preserve other copies' dialogs.
  Exercise both successful and failed [reloads](../../crates/herdr-shell/src/application/mount/tests/lifetime.rs).
- [Desktop](../../src/cli/mods.rs) parses `check` and `types`. The window
  and the [checker](../../src/mods/check/mod.rs) share [mod discovery](../../src/mods/discovery/mod.rs).
  A link handler can live beside a manifest-selected view. Validate both. [ApplicationSource](../../crates/herdr-shell/src/application/source.rs)
  resolves the entry and reads the optional [manifest](../../crates/herdr-shell/src/application/manifest/mod.rs)
  once. [Desktop](../../src/mods/host/mod.rs) passes a [Policy](../../crates/herdr-shell/src/host/policy.rs)
  to each [mount](../../crates/herdr-shell/src/application/mount/mod.rs) or check.
  A live copy owns its command route, grants and session across reloads. Copies
  share persistent storage by path. A check uses [local grants](../../src/mods/check/permissions.rs)
  and gets no live command route. Its host calls can still execute real work.
- [QuickJS startup](../../crates/herdr-shell/src/quickjs/bindings/mod.rs) installs
  native operations, builds the [JS prototype](../../crates/herdr-shell/src/quickjs/prelude/)
  and freezes built-ins. Test a new method through the
  [render workflow](../../crates/herdr-shell/src/tests/render/) that uses it.
  [Standard modules](../../crates/herdr-shell/src/quickjs/modules/standard/mod.rs)
  declare their own exports and check the calling policy before I/O. Use the
  [checked conversions](../../crates/herdr-shell/src/quickjs/execution/values.rs)
  for script arguments. Even a sparse JS array can exceed a signed 32-bit length.
  [Clippy](../../crates/herdr-shell/clippy.toml) rejects the unchecked QuickJS
  methods and panicking floating-point duration constructors. Bind JS arrays
  with `ArrayArg`. [Convert milliseconds](../../crates/herdr-shell/src/runtime/value.rs)
  before scheduling a frame, even when the JS helper already checks the range.
- The [scheduler](../../crates/herdr-shell/src/quickjs/execution/tasks/mod.rs)
  belongs to one runtime. A task keeps its mount policy and application
  generation across awaits. Cancel by generation on reload. Use a task
  checkpoint only for synchronous construction or updates. A continuation
  must drain in the owner's [call scope](../../crates/herdr-shell/src/quickjs/execution/tasks/foreground.rs).
- Declare a [builder method](../../crates/herdr-shell/src/view/spec/methods.rs)
  with its operation family. The [prelude](../../crates/herdr-shell/src/quickjs/prelude/mod.rs)
  installs ordinary calls and slots. Only add a wrapper for extra arguments,
  validation or a component-specific receiver. Check integer bounds on the
  original JavaScript number before converting to pixels or native indices.
  Group [styles with arguments](../../crates/herdr-shell/src/components/style/parameters.rs)
  by value converter and TypeScript argument type. Each entry supplies both
  the native setter and its editor documentation.
- Add a built-in control to its family in the [dispatcher](../../crates/herdr-shell/src/materialize/components/mod.rs).
  [Traversal](../../crates/herdr-shell/src/materialize/mod.rs) applies [operations](../../crates/herdr-shell/src/materialize/operations/mod.rs)
  and leaves [typed slots](../../crates/herdr-shell/src/materialize/slots.rs) to their parent.
  The [host registry](../../crates/herdr-shell/src/host/modules/registry.rs)
  accepts only validated modules. The VM resolves the calling mount's policy
  and passes its registry to the call. Keep VM imports out of the host and
  [application inputs](../../crates/herdr-shell/src/application/).
  For an app-specific component, use [HostModule::component](../../crates/herdr-shell/src/host/modules/builder.rs).
  Its builder belongs to the exported module and can be [revoked](../../crates/herdr-shell/src/tests/render/components/modules.rs).
- [Source checks](../../crates/herdr-shell/src/materialize/check.rs) construct eager elements
  without scheduling future frames. A [snapshot](../../crates/herdr-shell/src/quickjs/elements/recording.rs)
  owns its handlers until the last frame lets go. Virtual rows use the list's
  handler and must return exactly the requested number of rows. The
  [callback scope](../../crates/herdr-shell/src/quickjs/execution/callback/mod.rs)
  drains jobs after events and never during layout. [Inline tokens](../../crates/herdr-shell/src/materialize/components/fields/tokens.rs)
  record a frame of their own and hold the input weakly.
- [The entity store](../../crates/herdr-shell/src/runtime/entities/mod.rs) assigns
  application and view ownership when retaining a control. [Release](../../crates/herdr-shell/src/runtime/entities/release.rs)
  detaches the entire subtree before cancelling work or updating GPUI.
- [Nested views](../../crates/herdr-shell/src/quickjs/views/nested.rs) and
  [dock edits](../../crates/herdr-shell/src/quickjs/views/dock.rs) share a queue.
  Check the calling copy and generation again when the VM unlocks.
  [Panel classes](../../crates/herdr-shell/src/quickjs/views/panels.rs) belong to
  the mount. The [native registry](../../crates/herdr-shell/src/view/dock/panels.rs)
  stores a resolver by name, so one copy can never restore another’s class.
  Preserve the saved payload when a class is missing or fails to build.
- Each window owns its [host](../../src/mods/host/mod.rs), [request queue](../../src/mods/requests.rs)
  and [snapshots](../../src/mods/snapshots/mod.rs). Shared keys fan out across windows.
  [Input](../../src/mods/host/input.rs) preserves key order during dispatch.
  Only [visible live copies](../../src/window/views/copies.rs) receive named commands.
  Each [handle](../../src/mods/host/commands.rs) pairs an inbox with the reads that
  trigger a redraw. A failed reload keeps the last working view and its handle.
  Keep thread-local state out of host bindings and snapshot readers. A selection
  belongs to a particular pane and terminal view. When focus moves, clear the
  old selection before the next frame publishes the new one. [Commands](../../src/core/exec/mod.rs) select
  local, WSL or remote execution. [Workspace text](../../src/workspace/text.rs)
  owns file limits and rejects stale writes. [Mod previews](../../src/mods/host/previews.rs)
  coalesce concurrent reads by machine and path.
- [Shortcut installation](../../src/keys/mod.rs) belongs to the GPUI app.
  Parse [personal bindings](../../src/keys/bindings/mod.rs) first, then apply
  [client overrides](../../src/keys/client/mod.rs). Only a compiled map can
  replace the live keys and Help listing. A failed native edit still reaches
  Whistle unless it would block the return to typing. Only the managed anchor
  may read that source. Exercise both paths in [keyboard tests](../../src/window/tests/input/keyboard.rs).
- [Whistle](../../defaults/ADDONS.md#whistle-state-and-effects) resolves an
  input to a visible target. A mod owns its cursor, draft and action. Publish
  the selection before repaint. [ListSelection](../../defaults/shared/input/selection.ts)
  checks the rendered ID against live rows before a key or click can activate it.
  [PopupList](../../defaults/shared/input/popup-menu.ts) wires that check into menus.
  Test a disappearing row in [popup tests](../../tests/frontend/input/popup.test.ts) and
  actual terminal input with `just test-ui --keyboard-only`.
- [Tab actions](../../defaults/mods/sheet-tabs/row/items.ts) resolve the
  destination in the active session at drop time. Keep [sizing](../../defaults/mods/sheet-tabs/geometry.ts)
  independent of the desktop. The [utility strip](../../defaults/mods/sheet-tabs/panels/strip.ts)
  rechecks the painted panel and session before asking [session preferences](../../defaults/mods/sheet-tabs/panels/sessions.ts)
  to show or hide a panel. Use [tab fixtures](../../tests/frontend/sidebar/tabs.test.ts).
- [PullSession](../../defaults/mods/prs/session/pulls.ts) binds list and review
  reads to a checkout. It reports progress and warnings to the page, which owns
  the selection and decides how to present partial results. [Cursor movement](../../defaults/mods/prs/pages/cursor.ts)
  keeps Back separate from [rows](../../defaults/mods/prs/pages/rows.ts).
  Pick by the painted index for keys or the painted ID for clicks. Recheck
  the ID against live data before acting. [File navigation](../../defaults/mods/prs/pages/changes/navigation.ts)
  restores the cursor per path across batches. [Conversation reads](../../defaults/mods/prs/pages/pulls/read.ts)
  combine independently verified activity, timeline and inline reads.
  Bookmark a measured post by GitHub ID and offset before loading older
  pages. Keep raw HTML and image loads disabled in [PR Markdown](../../defaults/mods/prs/render/post.ts).
  The [toolbar](../../defaults/mods/prs/render/toolbar.ts)
  and [shortcut labels](../../defaults/shared/whistle/presentation/pull-requests.ts)
  consume one [page description](../../defaults/mods/prs/pages/navigation.ts), including
  loading, failure and a missing selection. Sendable notes and [stack actions](../../defaults/mods/prs/github/mutations.ts)
  must survive refreshes without repeating a write. Use
  [delivery fixtures](../../tests/frontend/pull-requests/review/delivery.test.ts) and `just test-ui --prs`.
- The [project editor](../../defaults/shared/projects/dialog/editor.ts) pins
  the opening target and captures a draft before reading files. A review
  belongs to that draft. Keep [form decisions](../../defaults/shared/projects/dialog/form.ts)
  independent of the host and pass the draft to [submission](../../defaults/shared/projects/dialog/submit.ts).
  Exercise stale clicks in [dialog fixtures](../../tests/frontend/workspaces/project-dialog.test.ts)
  and early keyboard input with `just test-ui --dialogs`.
- [SSH attempts](../../defaults/mods/machine-add/ssh/connections.ts) reconcile
  Core replies with changes made in a terminal. The dialog owns the live input
  and only probes an exact target or machine name. Exercise both completion
  paths in [machine fixtures](../../tests/frontend/workspaces/machine-add.test.ts).
  In Settings, the [inventory](../../defaults/frame/settings/pages/herd/inventory.ts)
  determines whether an SSH entry shadows a member. Recheck that identity and
  the active [edit](../../defaults/frame/settings/pages/herd/devices.ts) before acting.
- [Automation rules](../../defaults/shared/automations/rules.ts) and
  [calendar calculations](../../defaults/shared/automations/calendar.ts)
  feed the [runner](../../defaults/mods/automation-runner/runner.ts). Preserve
  the run identity when an edit races completion. In the [panel](../../defaults/shared/automations/panel/view.ts),
  pass actions into forms and details. Use [readPage](../../defaults/shared/automations/panel/pages.ts)
  for background reads so returning to a page cannot revive an earlier response.
  Test scheduling with
  [fixtures](../../tests/frontend/utilities/automations/fixtures.ts) and `just test-ui --automations --artifacts`.

## Where state survives

- [Layout](../../crates/herdr-model/src/layout/mod.rs) defines the document.
  [Tree edits](../../crates/herdr-model/src/layout/edit.rs) work on slots.
  [Pane commands](../../crates/herdr-model/src/panes/mod.rs) require a terminal
  or mod leaf. Resolve the pane before launching a split. The tab owns
  [focus history and zoom](../../crates/herdr-model/src/panes/focus.rs). A zoomed
  tab follows its keyboard focus, including across undo. [Import checks](../../crates/herdr-lint/src/main.rs)
  keep the tree independent of workspace state and the model operations independent
  of document loading.
- [Fullscreen](../../src/window/fullscreen.rs) temporarily draws one pane or
  utility across the display. Only the [live Whistle anchor](../../src/mods/host/input.rs)
  can request it. Recheck the selected block before paint, keep the mounted
  workspace and skip temporary window placement changes. Run
  `just test-ui --fullscreen --browser-tab` for focus and native child visibility.
- [Activity](../../crates/herdr-model/src/activity/mod.rs) applies one Core report at
  a time. A shared seen turn takes precedence over this window's attention.
  [Desktop](../../src/window/views/snapshots/workspace.rs) builds mod rows and Core
  location labels together. Check shared state through the [mod probe](../../src/window/tests/mods/snapshots.rs).
  [Options](../../crates/herdr-model/src/layout/options/mod.rs) preserve authored
  values. Their [projection](../../crates/herdr-model/src/layout/options/projection/mod.rs)
  applies saved choices to the visible tree without rewriting the document.
- [Mirror documents](../../crates/herdr-model/src/mirror.rs) carry shared
  structure. Focus and zoom remain local. [Layout edits](../../crates/herdr-model/src/layout_sync.rs)
  take precedence over older clicks on the same field.
- [Installation](../../src/workspace/install/mod.rs) reconciles embedded files
  with the app home. Edited defaults, managed add-ons and personal files have
  different ownership. Cover both first run and `just test-ui --upgrade`.
- [Mod storage](../../crates/herdr-storage/src/store/cache/mod.rs) validates snapshots and tracks
  revisions for copies sharing an identity. Its [QuickJS adapter](../../crates/herdr-shell/src/quickjs/bindings/host/storage.rs)
  runs writes and settles flush promises after releasing the cache borrow. [Shared state](../../src/mods/shared_store.rs)
  writes complete snapshots. Only the newest pending snapshot is needed.
  Never coalesce a sequence of actions this way.
