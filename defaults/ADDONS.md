# Desktop add-on sources

`addons/nix-whistle` and `addons/nix-whistle-ui` are maintained here, based on
[Tuuxic/herdr-whistle at 00ca233b](https://github.com/Tuuxic/herdr-whistle/tree/00ca233b8c3cfab8f580bd1ddad0cfb5888a163f).
Both retain the upstream MIT license. Keep it with reused code, including
`bar.ts` and `keynav.ts`, and in the [notice inventory](../licenses/inventory.json).
These are modified sources, not a submodule or a patch application step.

The `nix-` names are existing installation identities. Changing them would
strand layout references, key bindings and personal copies. The unprefixed
`whistle` and `whistle-ui` folders still belong to the user. The bundled
pair does not supply standalone `keys.json` files. [Desktop](../src/keys/mod.rs)
adds the mode switch in memory. The bundled anchor reads `keys.json` for
[diagnostics](addons/nix-whistle/bindings/composition.ts), never to claim or rewrite keys.
Its settings edits target only `whistle.json` and must match the last read;
see the [upgrade check](../scripts/desktop-ui/workspaces/upgrade.sh).

## Whistle state and effects

[main.ts](addons/nix-whistle/main.ts) samples the host once per input and
applies effects. [router.ts](addons/nix-whistle/router.ts) owns the transition.
Keep host calls out of it. [commands.ts](addons/nix-whistle/bindings/commands.ts)
decodes untrusted command strings, [targets.ts](addons/nix-whistle/focus/targets.ts)
resolves focus, and [profile.ts](addons/nix-whistle/bindings/profile.ts) rebuilds the
active bindings. [state.ts](addons/nix-whistle/publication/state.ts) compares
the last published state and emits changes for views and the native outline.

The driver, sidebar and UI share [one wire protocol](shared/whistle/protocol.ts).
Change field identity, version checks or event cursors there. The build
follows imports to install the helpers each mod needs. Run
`bun test tests/frontend/input/protocol.test.ts scripts/frontend/bundle.test.ts`
to check the protocol and the installed module graph.

## Managed interaction targets

Declare a [block](addons/nix-whistle/modes/blocks.ts) with `whistle(motion, actions)`.
Add `.insert("terminal")` to return to a pane or `.insert("owner")` to edit
inside the view. Add `.resize("sidebar")` or `.resize("pane")` only for a
[divider](addons/nix-whistle/modes/resize.ts) the block can move. Finish with
`.visualLine(...)` for a [pinned range](addons/nix-whistle/modes/range.ts).
Resolve keys and aliases in [one place](addons/nix-whistle/bindings/sequences.ts)
for dispatch, the [guide](addons/nix-whistle/publication/guide.ts) and the
[bar](addons/nix-whistle/publication/shortcuts.ts). Keep the live cursor
and any operation that needs it with the list owner.

[Movement](addons/nix-whistle/focus/movement.ts) follows the outline. Actions
can follow a hover in the same field. A [menu](addons/nix-whistle/bindings/menu.ts)
retains its original target. Recheck visibility on each input.
A missing operation does nothing. Publish a moved cursor before the next
paint and recheck the original row on delivery. Check `panes()` for docking
because `agents()` omits terminals without a status report. Only synchronous
keys have pane geometry. Explicit `key-*` commands can still verify the
selected pane against the focused tab. Closing a terminal must still go
through native confirmation. Exercise direct keys, menus, invalidated rows
and custom or unbound mappings in [the router tests](../tests/frontend/input/whistle/).

Use [Visual Line](shared/input/visual-lines.ts) to mark inclusive row ranges.
Paint the cursor with `VISUAL_ACCENT` even if skipped. Other included items
use `VISUAL_SECONDARY`. Whistle publishes `paneOutlines` with the selection
so native pane frames can use the same colors without moving terminal focus.
Pin the IDs of changing lists and cancel if a refresh would retarget the
selection. Declare the range kind and motion axis in the block.
The PR utility owns its own cards and diff lines. Publish only the selected
count, not repository data, and recheck the cards on delivery as well as paint.
Exercise [short and virtual lists](../scripts/desktop-ui/utilities/prs.sh) separately:
[cardSizes](mods/prs/pages/measurements.ts) keeps small lists on a different renderer,
so a correct count in the mode bar does not guarantee highlighted rows.
The [close review](mods/confirm/main.ts) checks the entire batch before
dispatch. Pin agent trees as in `AppWindow::kill_tree`. Close tabs from the
right because unnamed tabs use their position; review all tabs as one
session because Desktop promotes the last tab close to a session close.
Likewise review all panes as one tab. Close partial pane ranges in reverse
split order because the first terminal can supply the session name.
Keep the scopes in sync with `AppWindow::ask_close`
in [the window](../src/window/mod.rs) so native validation and Recently Closed
still apply to each session. The [keyboard scenario](../scripts/desktop-ui/input/keyboard.sh)
exercises a reversed range and confirms both sessions together. The
[first session scenario](../scripts/desktop-ui/workspaces/spaces.sh) scrolls through a
large review. Keep the inspection cursor independent of the selected button
and check that the batch leaves sessions in other saved Spaces alone.

On the utility strip, queue a close through the same key navigation path as
motion and Enter. Recheck both the selected icon and the open panel on
delivery. A close from inside a panel can still work when its icon is hidden.
The [tab tests](../tests/frontend/sidebar/tabs.test.ts) exercise both cases.

## Popup interaction contract

Return `keys.frame(body)` around the completed dialog. Its last child draws
the same Whistle bar as the Space forms. Keep scrolling and padding on
`body`. Pass `{ fill: true }` for a fixed-height dialog or `{ height }` for
a window that measures its own height. Short menus grow with their rows.
Settings registers each enabled control by stable ID on every render so a
removed control cannot redirect Enter. The [dialog tests](../tests/frontend/input/popup.test.ts)
check mode changes and the [desktop suite](../scripts/desktop-ui/input/dialogs.sh)
checks that moving between the sidebar and page keeps input in the dialog.

A [terminal peek](../src/window/mod.rs) contains a live terminal between two
blocks. The last block uses the Whistle UI's `peek` part to show the mode
without another key handler. The [input safety test](../scripts/desktop-ui/input/safety.sh)
checks the footer and where Escape goes in each mode.

Use [DialogKeys.popup](shared/input/dialog-keys.ts) for ordinary controls. Supply
visible `rows` of field IDs or a `list` with `count`, a live `index()` and
`select(at, cx)`. Supply `activate` and `cancel` separately. Leave
`overlay.close` to Desktop unless Escape must unwind a nested control first.
An asynchronous close can swallow the next motion after Escape (see the
[rapid picker sequence](../scripts/desktop-ui/input/keyboard.sh)). Native submit
owns Enter while typing. Register inputs explicitly; `editable` can further
restrict them while busy. Don't treat every rendered button as activatable.

| Surface | Movement and activation |
| --- | --- |
| Rename, confirmation | Field rows; Tab traverses, Vim motion stops at the edge. Only Name is editable. |
| Context menu, agent sort, New | List of enabled actions. New also supports explicit numbered shortcuts. |
| Go to, More tabs | Vim motions clamp; only physical arrow keys wrap. |

Use `reconcile` and `chosen` for a changing list whose index could redirect
an action. `resetList` starts a new selection on intentional query edits.
More tabs retains its own nearest-tab fallback for selection-only navigation.
Test focus, key repeats, edge movement and invalidated choices in the
[popup](../tests/frontend/input/popup.test.ts) and [picker](../tests/frontend/input/picker.test.ts) suites.

The lower-level `bind` remains appropriate for nested forms, multi-page
settings and history, worktree approval and scroll-only help.
They share key normalization and local mode handling. Each control
decides when Enter can activate it.

## Acceptance requirements for shipped utilities

1. Register a stable ID, mod, unique **Shift+U** key, label, icons, hint and
   platform limits in [utilities.ts](shared/whistle/utilities.ts). Welcome,
   the toolbar, the menu and the mode hint use that registry. Keep disabled or
   unsupported entries out of the controls. Preserve installed layout IDs.
2. Add one `place: "none"`, non-focusable view under `panel-body` in
   [main.json](layouts/main.json), with `bare: true` and `selectionField`
   matching its block ID. Embed [Utility](shared/desktop/utility.ts) and its local
   imports via [build.rs](../build.rs). This is a private convention, not a
   new Core pane, public mod API or required registration for personal mods.
3. Use `new Utility(id, cx, move)`, `frame` and `mark`. Enter from the frame
   **only selects**. Handle `left/right/up/down`, `first/last`, `pick`,
   `page-up/down`, `type` and `cancel` locally. Stop at edges. Never send
   motions to a PTY. Esc backs out one level. Whistle routes `p` back to the
   terminal and `x` to the selected open tool. Use `Utility.close()` for a
   close button so a delayed click cannot toggle a replacement panel.
   For changing lists, use `ListSelection` from [dialog-keys.ts](shared/input/dialog-keys.ts)
   without creating a focus-owning dialog. Reconcile IDs on paint and check
   the chosen ID before activating it. A [late PR report](../tests/frontend/pull-requests/session/selection.test.ts)
   can reorder rows between a keypress and delivery.
4. Keep navigation separate from native focus. Editable controls must call
   `input(true/false)` on focus/blur, including clicks, and use `bindEditor`
   and `normal()` to restore navigation on Esc or Ctrl+Space. Use
   `restoreFocus(editor)` for the native handoff. Calling `pane.focus`
   directly would discard a temporary `terminal.show`. While TYPE is
   displayed, `hjkl` and `x` are text. Test popup return and hidden views.
5. Don't launch helpers during checks or while moving through the utility
   strip. Opening PRs starts a read-only refresh. Bound background work to
   its visible owner. Retire it on hide, switch or close.
   The [automation runner](mods/automation-runner/main.ts) has a separate
   layout owner so an enabled rule keeps working after either panel closes.
   Mount the runner once, never in the utility stack. The [restart test](../scripts/desktop-ui/utilities/automations.sh)
   checks that two panels never create two runs.
   The [Artifacts scenario](../scripts/desktop-ui/utilities/artifacts.sh) checks a shared
   read-only view from both task history and the global archive. Opening the
   global frame alone must not launch its local helper. Only the scheduled
   run in Core owns a report write, so closing the viewer cannot lose it.
6. Pass [the contract suite](../tests/frontend/utilities/visibility.test.ts) via
   `bun run test:scripts`. Add view tests and a private Desktop scenario
   covering pointer and keyboard entry, outlines, edge motions, literal input,
   close and terminal safety. Run `just test-ui --utilities --input-safety`
   and the tool's own scenario. Router tests alone can't verify native focus.

## Browser isolation

`addons/nix-browser` owns the Linux launcher, profile picker and previews.
Only its live Linux view gets the private launcher functions. The window
rechecks the visible copy on activation. The [launcher](../src/workspace/browser.rs)
passes a validated web address as an argument and never starts a debugging
session on an existing profile. The shared `browser` preference also applies
while the panel is closed. Route terminal fallbacks after link handlers
and shell URLs through the originating window. Exercise the
[isolated launcher](../scripts/desktop-ui/browser/launcher.sh) with
`just test-ui --browser-launcher`. Keep the regular address selected on
Linux even when an older installation saved `launchMode` as `persistent`.
Use `just test-ui --browser-tab` to check a running Chrome profile on
the private display. The first tab must observe the second tab's storage
change and the second must receive the first tab's cookie.

Only the app window can place a native view, clip it against the layout
and keep page input away from mod key handling. Keep `browser.open`
argument-free and interactive. Its native lifecycle notifications carry
focus and visibility only. No address, input, page data or profile paths
belong in mod state. On Linux and Windows, keep the native helper's
[placement pipe](../src/window/browser/child.rs) limited to geometry,
focus and teardown. An in-process Windows view on the GPUI thread would
pass page key events through its
[dead-key handling](../vendor/gpui-pre-windows/src/platform.rs).
Exercise the shared lifecycle with the Linux
[private browser scenario](../scripts/desktop-ui/browser/native.sh).

The Linux **Preview** action uses a per-session mailbox. Give each JPEG a unique
path there and retain only the last six. GPUI caches images by path; reusing
filenames under `mods/` can briefly show an older frame before Desktop
processes file changes. Only the Node helper owns Chrome's debugging pipes.
Keep the watchdog and default disposable profile. Each helper handles
public web **or** one explicit loopback origin.
Web traffic uses an ephemeral loopback SOCKS listener, not a control port.
Only approved names and ports can connect; resolve at connection time and
check every IPv4 answer before dialing a numeric address. Other local clients
could reach the same approved destinations. This isn't OS network isolation.
Never inherit a personal profile or credentials in Go.

On explicit Go the helper reads `browser_use_chrome` from `settings.json`
once per web session. Local previews bypass this opt-in. The live transport
uses Chrome's Linux data root and interactive approval, not a site list.
Never run discovery or browser-wide cleanup on that transport: the disposable
helper closes unexpected tabs, which would destroy unrelated user work. Use
only the new target ID, private tmpfs for live frames and input, and fail
closed if unavailable. See [the trust boundary](../docs/security.md#connecting-your-own-chrome).
Test with synthetic pages:
`HERDR_BROWSER_SMOKE=1 bun test tests/frontend/utilities/browser/` and
[the private Desktop scenario](../scripts/desktop-ui/browser/preview.sh).

`shared/` holds the single sources of project startup, worktree approvals,
field outlines and dialog input. The four `nix-space-*` manifests select
different actions on one [project dialog](addons/project-dialog.ts).
The [editor](shared/projects/dialog/editor.ts) owns input and review state.
[Submission](shared/projects/dialog/submit.ts) receives the captured draft and
rechecks the project or session before starting it.
A mod can only import files inside its installed directory. Keep shared
imports relative to its root, such as `./shared/input/dialog-keys.js` in
`main.ts` or `../shared/input/dialog-keys.js` one directory down.
The [build](../scripts/frontend/bundle.ts) installs just the files it uses.
