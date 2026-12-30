# herdr-app: drive the person's window

Herdr shows spaces, tabs and panes. herdr-core (`hc`) runs their terminals
and keeps them alive when the window closes. Use `herdr-app` only to change
what the person sees. For starting, reading, messaging, waiting on or cleaning
up agents and programs, read `hc --skill` and use hc.
Your terminal address is `$HC_TERMINAL_ID`; it is not a pane ID.

## Inspect before acting

```sh
herdr-app ls          # spaces > tabs > terminals, including pane IDs
herdr-app status      # current layout, focus, overlays, zoom and file/mod errors
herdr-app commands    # available commands, arguments and descriptions
```

`ls` and `status` talk to the running window, not a new app. `commands`
prints the built-in command list even without an open window. Do not launch bare
`herdr-app` to inspect it: that opens or raises the window. Do not stop,
signal or restart the person's app or core. A window closing does not kill
its terminals.

This fork does not collect usage reports, send feedback or check for
updates. Upgrades are handled outside Desktop. Networked mods, SSH,
browser navigation and enabled automations still use their configured services.

## Inspect pull requests

Use the running Desktop and the installed PR utility. Get the native session
and pane IDs from `prs.status`. Use the repository and revisions returned by
`prs.list` when inspecting a specific version.

```sh
herdr-app do prs.status
herdr-app do prs.list --space "$space" --pane "$pane"
herdr-app do prs.inspect --space "$space" --pane "$pane" --repo "$repo" --number 42 --head "$head" --base "$base" --page 1
```

These queries leave focus and saved links unchanged. The PR panel can be
closed. Local checkouts only. Check `ok`, `error` and `readiness.rulesKnown`.
Missing checks are unknown. Readiness is advisory and changes over time.

Use the same session, pane, repository and number with `prs.link`,
`prs.unlink` and `prs.drafts`. Unlinking keeps local drafts. To save a
local note, use `prs.draft` with both revisions and `--body`. For inline
notes, add `--path` and `--line`, optionally `--start` and `--side LEFT`
for a deletion. Edit with `--id` and `--previous` (the exact old body).
Discard only a specifically requested note using `prs.discard` with those
same two fields. None of these commands posts to GitHub.

Use `prs.preview` with the same target and both commits. Select
`--action comment --id "$id"` for one note, `--action review` for all
notes, or `--action handoff` for the visible idle agent. Review the
exact content, PR, commits, account and recipient. Cancel with
`prs.cancel` using the same session, pane, repository and token.
Only after explicit authorization for that action use `prs.confirm`
with that scope, `--token "$token" --confirm true`. Tokens expire in
five minutes and work once. Read `prs.result` after a lost reply.
Check the destination before retrying an unconfirmed action. Handing
off a review preserves the local drafts.

Inspect `prs.stack` by session, pane, repository and PR number. Check
`github` against `session` and watch for partial membership. For a
compatible linked chain, pass `proposal.action` (`create` or `append`)
and the complete JSON `proposal.targets` array to `prs.preview`.
Review the destination and additions. An append includes the current
tip for validation and adds only the new layers. Use the same explicit
confirmation workflow.

To preview a merge use `prs.preview --action merge --method squash` with
the same target, number and both commits. Other methods are `merge`,
`rebase` and `queue` where allowed. A single stack PR includes lower
dependencies. For an explicit set, use `--targets` with all pinned open
layers. Check every affected PR, warning, destination and commit effect
before seeking approval. `queued` and `pending` are incomplete. Read
`prs.result` to reconcile without sending another write. Only `merged`
confirms completion. Never infer it from check status.

For independent PRs, preview `--action close` without a method or
`--action merge` with a common method. Check the order of
`preview.independent`. Each PR is checked again before sending. If
execution stops, inspect each result in `layers`. Reading the result
never continues a batch. Seek fresh approval before any new attempt.

## Show something when asked

For PRs, use `herdr-app do prs.open --space "$space" --pane "$pane"
--repo "$repo" --number 42 --head "$head" --base "$base"`. This selects
the requested session and shows Overview. Add `--view changes` or
`--view file --path search.ts`. If already shown, the same view keeps
its reading position. An active editor or confirmation blocks the switch.

New spaces and tabs are shown immediately unless the person moves elsewhere
while the launch starts (use the returned IDs rather than assuming focus): only
create them when asked.
To start one the person will look at later without moving them there, pass
`--focus false`:

```sh
herdr-app do space.new --name eng-123 --folder ~/code/app/eng-123 --argv '["claude"]' --task "Implement ENG-123" --focus false
```

Pick an explicit, useful name for every new space and tab; don't rely on
default names. Use IDs from `ls` rather than guessing or acting on the wrong
focused pane.
Tabs opened from the + agent menu are unnamed. `ls` lists their position
even when the tab bar shows the program or its session title.

```sh
herdr-app do space.new --name api --folder /path/to/api
herdr-app do tab.new --name "fix login" --argv '["claude"]' --task "Look at the login bug"
herdr-app do pane.split --direction right --pane p12
herdr-app do agent.focus --terminal t7
herdr-app do agent.select --index 3
```

`agent.select` uses the same navigation order as `agent.next` (1 = first).
In `keys.json`, `agent.select:3` selects the third agent in that order.

For a remote space:

```sh
herdr-app do space.new --name "remote api" --machine vps --folder /srv/api
```

The folder is on that machine; tabs and splits in the space stay there.
New-space keys and clicks follow the focused space's machine. Script commands
without `--machine` still use this computer; `--machine ''` explicitly chooses it.
The agent menu checks and starts agents in the remote Unix user's
login/interactive shell (sh, bash, zsh, dash, ksh or fish), including its
configured PATH. Other shells keep the sh launcher.
`terminal.open --folder /path --place down` starts the split in that folder,
including when `--argv` supplies a program. Without `--folder`, it follows the
focused terminal's folder. If an inherited local folder was deleted, new spaces,
tabs and splits retry in that machine's home. An explicit invalid folder
still fails.
`hc machine ls` lists machines. Use `hc run --on vps ...`, `hc exec --on vps ...`
and `hc file ... --on vps ...` for remote work, not your local file tools.

`do` accepts `--key value` arguments (JSON for arrays/objects) or one JSON
object. Unknown argument names fail and list valid names. Target IDs (`id`,
`pane`, `space`, `target`, `terminal`) must be strings; other non-null types fail before
the current-target default can apply. Null keeps its omitted-argument meaning.
Use `commands` to confirm the command's exact shape:

```sh
herdr-app do pane.split '{"direction":"right","pane":"p12"}'
```

`app.settings {section?}` opens or raises the movable Settings window. With a
section, it selects that page. Escape backs out of the current picker, edit,
or device page before it closes Settings.

`pane.swap {pane?, direction | target}` trades the places of `pane` (default:
the focused one) and its neighbor in a direction, or `target`, another pane of
the same tab. Give `direction` or `target`, not both. Focus stays with the same pane:

```sh
herdr-app do pane.swap '{"pane":"p12","target":"p14"}'
```

`terminal.send_key {keys, terminal?}` sends one key such as `ctrl-b` in keys.json
syntax. It defaults to the focused terminal, requires an attached view, and uses
the program's current keyboard mode and the same connection as typing.

`terminal.select_all {terminal?}` selects a terminal's whole screen and scrollback,
ready for `terminal.copy`. Without a target it follows keyboard focus. In vim and
other alternate-screen apps, it selects only that screen. Cmd+A runs it on macOS;
Linux and Windows have no default, so Ctrl+A stays with the shell.

`terminal.select {terminal?, at?: {row, col} | "cursor", to?: {row, col}, mode?: "cell" | "word" | "line"}`
replaces the selection, at the program cursor by default. Cells are zero-based and rows
count from the oldest retained history through the active screen. With `to`, the view
follows the exact moving end. Line mode with `to` covers whole screen rows, including blank
and soft-wrapped rows. Without `to`, word and line act like double and triple click.
`terminal.adjust_selection {terminal?, direction}` moves
the inclusive moving end and follows it in the view: left, right, up, down, page_up,
page_down, home, end, line_start, line_end. It fails without a selection.
`terminal.clear_selection {terminal?}` clears it; `terminal.copy` copies the focused terminal's selection.
These add no default keys or built-in copy mode. Mods read the inclusive selection
endpoints from `focused().selection` or `terminals()`; null means none (or no
attached view). Use `selection.end` as a copy-mode cursor. Selection facts update
when the selection changes, without refreshing readers on ordinary terminal output.
A copy-mode mod can read an attached view with `terminalRows(terminal, from, count)`.
It returns up to 128 rows at a time in the same coordinate space as the selection,
with cell text, wide-character flags, and soft-wrap boundaries.

`terminal.search` opens a find bar in the focused terminal. It searches that
terminal's screen and scrollback; Enter and Shift-Enter move between matches,
Escape closes the bar while its find field has focus, and each terminal keeps its own query (reopening selects it, so typing replaces it).
Clicking the terminal while the bar is open puts typing, including Escape, back in the program; the bar and its matches stay.

It prints the created IDs (for example `{ "pane": "...", "terminal": "..." }`)
or `{ "error": "..." }` and exits 1. Read the result, then inspect `ls` or
`status` to confirm. Commands invoked by an agent never open a missing-argument
dialog: supply all required arguments. A successful launch reply means the
terminal was created, not that its program started correctly. If it exits
with a nonzero code within two seconds, the window shows an error toast with
the exit code and last output lines.

On Windows, Settings → Machines can run "This computer" inside a WSL
distribution. Choose Restart or run `app.restart` to apply a selection; until
then the current environment stays active. If the selected distribution lacks
herdr-core, Setup offers to install it there. Herdr keeps WSL running after
closing the window. Switching environments lets the old distro stop.
`app.restart` saves layout documents before relaunching and keeps terminals
running. Local folders, shells and commands use that distribution, while the
app home stays on Windows.

A terminal started with hc opts into the window with `herdr.space=<id>`.
`herdr.tab=<id>` chooses its tab; without it, Herdr creates a tab in that space.
Workers without a label or a pane stay hidden. Do not add labels just to run a
background worker. Use app commands when the user wants to see a new tab or
split, hc for orchestration that need not change the screen.

Closing a pane, tab or space ends the terminals in it. Core ends their dependent
children and keeps children started with `--outlive-parent` running. On cores
older than 0.1.13, Herdr also ends hidden children when closing. `terminal.kill`
always follows the sub-agent tree. Both walks stop at children with a pane or a
`herdr.space` label by default. `terminal.kill` with `include_placed: true`
explicitly includes those branches (as does Whistle's agent close). Core
still applies parent-lifetime rules to every exit. Whistle asks before closing
an agent tree, even when idle. Interactive main-layout closes also ask first;
scripted `herdr-app do terminal.kill` still ends the tree without prompting.
`agent.rename` sets a sidebar label, not a tab or process name. `app.history`
shows recent management changes; `app.undo` is interactive only.
`app.recently_closed` shows this window's reviewed local closes. The person can
reopen as fresh shells or, for one terminal, select a saved Pi or Codex
conversation in its own picker. `app.reopen` and `app.forget_closed` are
interactive only. No command replay, resumption of killed processes or saved
Space setup. Check `ls` for surviving work before starting anything new.

On this fork a saved Space is a local folder in `spaces.json`; a **session**
is the native space addressed by `space.*` and `herdr.space`. An ordinary
`space.new` doesn't apply saved startup or create a worktree. The sidebar's
Standalone section groups unmatched sessions. Its **+** creates a local
shell with `machine: ""` and `folder: ""`, not the focused folder. Only the saved
Space's New session flow runs its optional `beforeSession` shell script after
checkout and before any panes. Setup failure can leave a worktree even when
`ls` shows no session. Don't retry blindly or grant `direnv` trust. Explicit local
startup accepts `project` (saved root), `folder` (checkout), `machine: ""`
and `tabs` such as `[{"name":"Edit","panes":[[],["nvim","."]]}]`. Each
pane uses literal argv or `[]` for a shell. Review commands and checkout setup
first. A later launch failure can leave earlier panes running; inspect `ls`
before retrying. Never approve hooks on the user's behalf.

## Customize layouts, keys, or mods

First read `~/.config/herdr-app/AGENTS.md` (or `$HERDR_APP_HOME/AGENTS.md` if
set). It is the installed guide to settings, layouts, commands and mods.
Read the generated `.d.ts` files beside it for full API details; do not edit
those files or the generated guide. The app rewrites them on start.

- Settings > Alerts chooses In-app or System delivery for app and agent
  notifications (`notifications` in settings.json). Use
  `herdr-app do app.test_notification` to send a test system notification.
- `terminal_line_height` (default 1, 0.8..2) adjusts terminal rows;
  `terminal_cell_width` (default 1, 0.8..2) adjusts terminal columns;
  `terminal_scroll_speed` (default 1, 0.1..5) adjusts wheel and trackpad
  scrolling, including mouse reports. Set them in settings.json.
- Layout containers can round their corners with `corners` and square pane
  frames follow the curve. See the installed guide for the four radii,
  outside color and when the corners stay square.
- Give a tab block a solid background and set its `pane.corners` against
  that same color to round each pane. The focus line and program fill follow
  the curve. A lone pane still rounds when its frame is hidden.
  An enclosing container cover takes precedence.
- Desktop opens one dark workspace, `main`. There is no layout or theme switch.
  Use `settings.json` for terminal preferences including `font` and `font_size`.
  Settings has Alerts and machine connections. Use `l` in Whistle to enter
  the controls and `h` to return to the sidebar. The mode bar stays below popup content.
- The shipped global shortcut map is empty. Press Ctrl+Space for Whistle,
  `:` for its tab and space picker, or Ctrl+Shift+F for terminal find
  (Cmd+F on macOS). In Whistle only, Ctrl+Z undoes the latest available
  management action and Ctrl+Shift+Z opens history. Preserve personal
  bindings in `keys.json`.
- Check the client’s `keybindings.toml` (or `keybindings.json` if absent)
  for changes to Whistle
  `movement`, `normal`, `resize`, `actions` and PR `review` keys. Look up
  both the menu prefix and second key, like `normal.menu-utilities` and
  `utilities.prs`. A list replaces one action’s aliases. Use `[]` to
  disable it and keep at least one key for `movement.type` separate from
  Desktop and terminal shortcuts. For a lowercase exit key, leave both
  Shift and Caps Lock off. After a partial reload, check Whistle settings
  for the active typing key. If all options are blocked, select a terminal
  and click **Resume typing** in the bar. Preserve personal overrides
  in `whistle.json`. Check the same client file’s
  `desktop.whistle`, `desktop.undo`, `desktop.history` and `terminal` actions
  before using native shortcuts. The `dialog` section covers popup
  navigation, Help filtering, the picker’s close-tab chord and the
  New menu’s numbered agents. Check `keys.error` for rejected edits.
  Look under `widgets.input` for editing shortcuts, including `select-all`,
  `submit` and `shift-submit`. Each native control has a separate scope.
  In terminal Find use `dialog` keys for navigation and `widgets.input`
  for typing. Use `dialog.cancel` to close Find, cancel a drag or leave
  a utility editor. In PR file filters, `widgets.input.submit` opens a match.
  The guide groups these by control and labels text editing as TYPE.
- The bottom bar follows the focused view and mode. Spaces and Agents
  also show row actions below the focused list. Terminal TYPE has no
  shortcut hints. In Whistle, press `?` or click **? Shortcuts** in the
  bottom bar for the full guide. Use **Copy path** in the
  guide for the client file location, even in a custom app home. A PR diff shows hunk
  navigation when there are several hunks and comment keys on code lines.
  Press `/` or `i` to filter. Esc returns to the previous selection.
  In TYPE, `?` stays literal. The guide, mode hints and PR toolbar
  respect personal Whistle mappings and explicit unbinds. For
  multiple bindings, the PR toolbar and Resize bar show the first
  available shortcut per action. The guide lists all active aliases.
- Home defaults to `~/.config/herdr-app`; `HERDR_APP_HOME` selects another.
- `worktrees.directory` in settings.json sets the shipped New worktree destination,
  e.g. `{"worktrees":{"directory":"~/Developer/worktrees"}}`. Default:
  `~/.herdr/worktrees`; checkouts use `<directory>/<repo>/<branch>` (slashes in
  branches become dashes). Use an absolute path or `~` / `~/...`, resolved on the
  space's machine. Read on dialog open; existing checkouts stay put. No clones
  needed, and the app does not read the TUI's config.toml.
- Mods live in `mods/<name>/` with `main.js` for a view or `link.js` for
  Ctrl/Cmd-clicked terminal links. They are trusted JavaScript with command
  and network access. `mod.json` declares link rules.
  `"focusable": true` in `mod.json` lets `pane.go` move onto a copy; it receives
  `"focus"` from `nextCommand()` and focuses its own keyboard handle.
- Whistle Shift menus pin their target when opened. Reopen the menu if
  its target disappears. In Go to, New and context menus,
  move again if the selected result disappears. A helper can be docked
  even without an agent status. Enter focuses its pane or opens Peek if
  it has no pane. In Peek, Escape closes the preview in Whistle mode and
  reaches the terminal program in TYPE.
- On an agent or helper, `v` or Shift+V then `j/k` selects visible agents.
  In Tabs, use `v` then `h/l`. In Panes, `v` then `h/l` or `k/j` selects
  visible splits in the current tab. In Visual Line the bright purple border
  follows the cursor, not terminal focus; other selected items have softer
  borders. Space skips or restores a row, `x` opens one review and Esc
  cancels. Closing all tabs closes the session; agent closes include
  descendants even in other tabs.
- In Spaces, v or Shift+V starts Visual Line. Use `j/k` or `gg` / `G` to
  extend the selection without changing the active terminal. From an
  expanded header, selection stays in that Space. Press ? on the header
  for its available actions and session count. Press Space to skip or
  restore a session. `x` reviews all selected sessions together. Scroll a
  batch with `j/k` or Page Up/Down. `h/l` moves between Cancel and Close
  sessions, Enter activates the selected button and Esc cancels.
- On Linux, Whistle `f` fills the display with the selected pane or open
  utility. It keeps the view interactive and preserves the split and zoom.
  From TYPE press Ctrl+Space, then `f` or Esc in Whistle to restore.
  In a PR review use the frame because `f` inside browses files.
  The client binding is `actions.fullscreen`.
- In `main`, Whistle can outline a utility without changing the terminal
  supplying its folder. Utilities are not model panes: don't use `pane.focus`
  with a utility ID. Enter navigates inside, Esc steps out, `p` returns to
  the terminal and `x` closes the utility in Normal. Use `p i`, not `i` on
  the utility frame, to type in the terminal. Use `r` on any utility frame
  and move the divider with `h/l` or, when stacked, `k/j`. Ctrl+Space
  finishes resizing. A different target ends Resize.
  TYPE sends text to the focused editor or page. Ctrl+Space returns to
  navigation inside the tool. Opening Browser in Whistle keeps panel
  navigation active. Use `i` to browse or `e` to select the address bar.
  After Ctrl+Space, `h` and `k` work as on the panel frame.
  Linux X11 hosts the configured browser using
  the person's existing profile. Switching utilities or spaces preserves
  the tabs for that space. Done closes the embedded window.
  **Settings** below the page selects a browser and profile. **Open links in Herdr** optionally routes
  web links to the panel, even when closed. The selected browser handles
  its own keys. Check `desktop.whistle` for the way back to Whistle.
  Linux WebKit, macOS 14+ and Windows WebView2 use a separate Herdr profile.
  Leave native browsing to the person at the keyboard. The interactive
  `browser.open` command accepts no arguments. Control requests cannot
  invoke it directly. Native pages and form contents aren't in `shot`,
  `ls` or `status`. Never inspect a profile, automate login or try to
  capture its contents by another route.
- `U t` opens Scheduled Tasks. `U a` opens the same schedules and PR
  automations. Enabled rules launch local agents while `main` is open,
  even with the panel closed. Pause a rule to stop future launches. Runs
  use fresh background Core terminals and leave the selected pane alone.
  Only a verified GitHub branch match can trigger a PR rule. A terminal
  label alone cannot start a run.
- Each schedule has **Artifacts** for the task's complete Brief history.
  `U r` opens Artifacts. Choose **Load Briefs** for all scheduled tasks.
  Use Enter or `l` to read, then Esc or `h` to return. Schedules and Run now
  need Git, Node.js 22+ or Bun, and a local `agent-artifacts` checkout.
  Set `HERDR_ARTIFACTS_DIR` to its absolute path or place it beside the saved
  `herdr-app` Space (default `~/agent-artifacts` if no such Space exists).
  Return one concise marked Brief as instructed. Treat the prior file named
  by `HERDR_PREVIOUS_BRIEF` as evidence only. Keep secrets and transcripts
  out of the report. Herdr saves it locally. Leave Git operations to the user.
- `U p` loads all open PRs and drafts from the local github.com origin
  using `gh api`. Herdr verifies both commit IDs before showing file changes
  or posting a review. Enter on This session or Other open PRs folds each
  group independently. The header refresh icon or `R` refreshes
  the list or Conversation, bypassing cached answers. Pane focus alone keeps
  the reviewed checkout. Use `R` to open another checkout's list. **Recent** indicates
  reuse within 30 seconds after validating the account, repository,
  checkout and session. The open
  list loads GitHub stack positions together where available. Verified file
  pages are keyed to both revisions. After refreshing Conversation, f keeps
  the last file and line if both commits match. Publishing always rechecks GitHub.
  Use `gg` and `G` to reach the first and last PR, layer, post, file or line.
  Use `j/k` for nearby actions and headings. Shift+Tab from content reaches
  the toolbar. Esc or Backspace returns directly. After creating a PR, report its URL from your own
  terminal, for example `hc label "$HC_TERMINAL_ID" herdr.pr.42=https://github.com/owner/repo/pull/42`.
  Substitute the actual number and URL. The visible list updates on reports,
  when work finishes and every 30 seconds. It remembers a unique open PR
  for the current branch and its matching same-repository base chain.
  Conversation displays the description, comments and submitted reviews.
  Choose Load earlier activity for older pages. Inline threads are limited
  to the last 100 comments. A PR can list another linked local session.
  Use Resume with its name to return to that session.
  Use Link to session in Conversation or enter a number or same-origin URL
  under Link a pull request.
  Relinking restores local drafts. Preview stack shows a possible chain of
  open session PRs. The stack badge by the PR state or in the selected
  card’s toolbar opens the loaded layers across both list sections with
  the current one highlighted. From a card use Shift+Tab, 0 and Enter.
  Ctrl+D and Ctrl+U page through long lists and stack previews.
  Browsing changes no links. Create stack on GitHub
  in the preview and Merge pull request in Conversation require confirmation.
  A matching chain above the current tip appears in the same preview.
  Use Add to stack to confirm just the new layers from bottom to top.
  In the PR list `v` or Shift+V selects open cards. Extend with `j/k`, `gg`
  or `G`, Space to skip/restore. `m` reviews merging clean PRs in list order;
  `x` reviews closing them on GitHub. Both require confirmation, report
  progress and stop on failure. In the list popup, selecting a merge
  method focuses the final action. Enter confirms it. Use x or × to
  dismiss. Refresh result checks an uncertain outcome without resubmitting.
  Switching desktop workspaces preserves the popup. Returning never
  confirms an action. Review again if the session or checkout changed.
  Cards show merge status. Refresh if GitHub is still checking or reports
  conflicts. Press m or choose Merge pull request below the checks to review available methods.
  Press ? in a stack preview, Conversation or a diff for its own shortcuts.
  Merge checks repository methods and the target branch's queue.
  GitHub’s preferred method is selected when available. For a single
  merge commit or squash, press i on the suggested title or description
  to edit it. Esc returns to navigation. GitHub enforces checks, reviews,
  branch rules and automatic branch deletion.
  Check the method preview and confirmation for the destination and
  commit count. Already merged layers do not add commits.
  Press m on a stacked PR to include its open dependencies below it.
  Select those layers explicitly in Visual mode. Press m on the stack
  heading for the entire stack. Squash creates one commit per PR.
  Check the full list and target branch before confirming. Rebase stack
  on GitHub opens the PR in a browser; GitHub offers the rebase when
  needed. Refresh before reviewing the updated stack.
  Press Tab, then h/l or 0/$ and Enter for Conversation or Files changed. In the diff, [ and ] move
  between files, { and } jump between hunks. Use Ctrl+D and Ctrl+U for
  pages of code. Returning to a file restores the selected line.
  Press f in Conversation for Files changed. Long lists keep the PR title and tabs
  visible as you page through checks, reviews or files with Ctrl+D or Ctrl+U. Press Enter to
  open a file. The bracket keys cross batches of 100 files.
  Press f in Files changed or a diff for the file browser. Wider panels show
  changed files beside the code. Resizing keeps your place. In the browser use
  i to filter paths, j/k to select, h/l for another batch and Enter to open
  or Esc to cancel. In a diff, h/l pans, 0/$ jumps to either edge and i drafts a comment. Back
  returns to the current file in Files changed. In narrow panels, hover over the
  filename for its full path. Use the arrows in the file strip to step files.
  v or Shift+V starts Visual Line. Extend with j/k and press c to open
  the comment popup over the diff. Done keeps the draft locally.
  Review (r) collects local comments for this PR. A person can send the
  whole review to a new agent or the idle agent beside the utility.
  Verify the checkout and revision before addressing each note. Report
  what changed and the tests run. Only an explicit GitHub post publishes
  the comments. Agent handoffs leave the local drafts intact.
- A mod's `watchFolder(dir)` promise has `cancel()`; cancel it when the folder
  is no longer shown. It resolves with `[]` and releases only that call.
- Shipped mods belong to Herdr: duplicate with `mod.clone` before editing.
  Discover required arguments with `herdr-app commands`.
- `InputState`, `TextareaState` and `EditorState` use `focus()` to take the
  keyboard and `blur()` to hand it back to Herdr. `release()` frees the state.
- Save to reload. A broken save keeps the old version running and reports
  an error in `status`; a still-working screen is not proof the edit worked.
- Make only the requested change. Don't touch unrelated mods or settings.
- To pause streaming or polling while the window is hidden, check
  `window()?.visible` in the timer and stop when false (`window()` is null
  during `herdr-app check`). Read it in `render` and restart when true. See
  `herdr.d.ts` for platform differences.
- Use theme colors. Do not retain a mod's `cx` across callbacks; each
  callback receives its own. Native animations, not redraw timers, keep
  the window cheap to run. Root `on_size_change((size, cx) => …)` reports
  logical pixels after layout, including resizes without pointer movement.
  For a drag that leaves its element, use `on_window_mouse_move` and
  `on_window_mouse_up` on a plain layout element. The installed guide covers
  cancellation when the pointer returns without the held button.
  Optional `View.close(cx)` gets one bounded final call; start cleanup there,
  not in an earlier task. The installed guide explains its 250 ms quit budget
  and which cleanup commands go out before shutdown.

After every mod change:

```sh
herdr-app check ~/.config/herdr-app/mods/<name>
herdr-app status
herdr-app shot /tmp/mod.png   # then look at the picture
```

`check` loads and renders the mod's view if it has one. It validates link rules.
For mods with link rules and standalone link mods, it checks the `handleLink`
export in `link.js` without running the module.
It exits nonzero with the exact error. Its shared state starts empty and stays
in memory, leaving shared.json untouched. Its `init()` still runs: import
`checking` from `"herdr"` and guard
process side effects with `if (checking()) return;`. It is true throughout a
check and false in a live window; `exec`, `hc` and `writeTextFile` still run
and warn during checks. Never call a mod done without a passing check.
Then confirm it is shown correctly in the running window with `shot`; don't claim a visual
check you haven't made.

`herdr-app shot [file.png]` saves the window's current frame and prints its
absolute path (default: `herdr-shot.png` in your current folder). It is the
app's own rendering at full pixel size: terminals, images, overlays and
floats included, even when the window is covered or minimized. No screen
capture or permissions. It needs a running window that has drawn a frame;
`HERDR_APP_HOME` selects the window, as for `status`.

## Problems and safety

Inspect `herdr-app status` for local diagnostics. Do not upload logs, screenshots or terminal output without permission.
Never experiment with pointer/key automation on the person's real display.
When developing the app on Linux, its `scripts/desktop/sandbox` provides an isolated
home, core and display: `up`, `do`, `status`, `shot`, then `down` when done.
Never stop a server or session you didn't start.
