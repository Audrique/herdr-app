# Using the fork's main layout on Linux

[Try the disposable build](../DEVELOPMENT.md#run-the-candidate) to explore without changing your installed window. Start in **TYPE**. Press **Ctrl+Space** for navigation, **i** to type. Herdr Core remains external.

## Spaces and sessions

A Space is a saved project folder. Its sessions are Herdr's native spaces, each
with its own tabs and panes. Empty Spaces stay in the sidebar. Session names
are indented with guide lines under their Space. For local sessions without a saved
Space, Herdr matches the original folder to the most specific Space. Unmatched
sessions appear under **Standalone** at the bottom of the list.

For a scratch shell or a one-off chat, click **+** beside **Standalone** or
outline that header and press **n**. Name the session and press **Enter**.
It opens a local shell without inheriting the current folder, worktree or
startup plan. You can start an agent there just as in any other shell.

Use **+** or **Shift+S n** in Normal to create a Space. Enter a name and an
absolute folder or `~/…`. Select a header and use **Shift+S e** to edit or
**Shift+S x** to remove the entry. Sessions and files stay in place.
**Shift+S r** renames a session.

To [close several sessions](#close-several-sessions) in one Space, select its
expanded header in Whistle and press **v G x**. Check the names before
confirming. **Esc** cancels.

Press **s** in Normal, then **j/k** to move between Space headers and visible
sessions. **gg** and **G** jump to the first and last visible rows. Click a
Space or Agent group header or press **Tab** on it to toggle the fold.
**Shift+Tab** expands it. The same controls work on the left chevron of
an agent with helpers, except when a blocked helper needs attention.
A right-pointing chevron and a count mark hidden sessions;
they keep running. Desktop remembers each fold by folder, not in `spaces.json`.

In Spaces navigation, press **e** or **Shift+E** to edit the outlined row. You
can also hover over another row and press the key without clicking or switching
sessions. Moving off the row or navigating with the keyboard returns the target
to the outline. In TYPE, both keys still type normally.

On a header, edit the saved Space settings. On a session, edit only its name;
clearing it restores the automatic label. Renaming a session doesn't rename its
worktree or branch. **Enter** in the session name saves it. In a Space form,
**Enter** advances from Name to Folder. In either form, **Ctrl+Space** or
**Esc** leaves text input. Press **j/k** to move between rows, **h/l** to
choose between side-by-side controls, **i** to edit a text field and **Enter**
to activate a control. **Tab** and **Shift+Tab** cycle through controls. When
editing a row directly, use **Ctrl+Space Shift+Tab Enter** from Name to save,
or **Esc Esc** from text input to cancel.

**Enter** focuses the session (the first one on a header) without changing the
fold. If the active session is hidden, its header takes the outline. Press **n**
on a Space or one of its sessions. Press **Enter** to accept the suggested name
or edit it first. The Space expands and the outline moves to the new session,
so pressing **Enter** again focuses it even while Git is loading. The session
starts in that Space's folder. The folder must already exist;
check the expanded path in New session (`~` is temporary in `just dev`).
No agent or launcher is needed for Shell. Changing directories
in a shell doesn't move the session to another group. **x** asks before closing
a session and does nothing on a Space header. After a successful native
New session, the outline follows that session, not the previous empty Space.

The saved list lives in `spaces.json` under the app home. It can be a writable
symlink. No personal list ships in this repo. Reopen Desktop after editing it
by hand. `space.new` without project arguments opens a native session directly,
without running a saved startup plan or saving a new Space.

### Session names

New sessions use the first free number in the Space, starting at `Website-1`
for a Space named Website. Set **Session prefix** in Create or Edit Space
(`"sessionPrefix": "site"` in JSON) for names like `site-1`. Clear it to use
the Space name again. Worktree suggestions replace branch-unsafe characters
and slashes with hyphens and skip existing local branches.

### Session startup

In Create or Edit Space, use **Open with** to choose Shell, Agent or
Agent + `nvim .` side by side. Use **Harness** to choose Pi, Codex or Claude.
Changes apply to new sessions only. The corresponding JSON fields are `startup` (`shell`, `agent` or `agent+nvim`) and `agent`
(`pi`, `codex` or `claude`). Omitting both starts a shell.

For custom layouts, add `tabs` to a Space in `spaces.json`. This overrides
the simple choices and survives dialog edits. For example:

```json
{
  "name": "Website",
  "folder": "~/website",
  "worktree": true,
  "base": "main",
  "tabs": [
    { "name": "Code", "panes": [["pi"], ["nvim", "."]] },
    { "name": "Shell", "split": "down", "panes": [[], []] }
  ]
}
```

Each pane is a command and its literal arguments, or `[]` for a shell.
Additional panes split right unless the tab specifies `down`. All start in
one session directory. The first pane of the first tab gets focus. Review
commands before launching sessions from a changed file. If a later pane fails,
Herdr reports its tab and pane number and leaves earlier panes running. Check
those panes before retrying so you don't run a startup command twice.

### Run commands before a session

In **Create Space** or **Edit Space**, put an optional shell script in
**Before session**. From Name, use **Ctrl+Space G k i** to edit it. Enter adds
a line. Use **Ctrl+Space G Enter** to save. Clear the field to disable it.
Saving, editing and reopening Desktop do not run the script.

For example, if you trust every checkout of this project and want to grant
`direnv` approval there, set the field to `direnv allow`. The equivalent
entry in your personal `spaces.json` is:

```json
{
  "name": "Website",
  "folder": "~/website",
  "worktree": true,
  "beforeSession": "direnv allow"
}
```

Use **s**, select a saved Space, then **n**. Review the script in New session.
**Run & start** (or Enter from Name/Branch) runs it **once**, not once per pane.
For **New worktree**, Desktop first waits for Worktrunk and verifies the checkout,
then runs the script there. For **Same folder**, it runs in the saved folder.
Only after success does Desktop start the shell, agent or custom tabs.
Go to → New session, `space.new` and adding tabs or splits bypass these saved settings.

- Desktop uses non-interactive `/bin/sh -e` with its environment, no stdin and
  a ten-minute timeout. Use newlines for multiple commands (`\n` in JSON).
  Keep them in the foreground. An unsuccessful exit blocks **all** panes;
  inspect the error and any files left behind before retrying. An already
  created branch and worktree are **not** removed or reused automatically.
- No command is enabled by default. `direnv allow` trusts the checkout's
  `.envrc` and code it loads, which may differ by branch. Leave it out for
  untrusted code. It does **not** import variables into subsequent processes:
  shell hooks or an explicit `direnv exec . …` launcher handle that. Use the
  latter in a pane's `argv` if a directly launched agent needs the environment.
- Review scripts as code and keep secrets out of them. A script runs with your
  access, not in a sandbox. Worktrunk approvals are separate; don't duplicate
  setup you already run in a blocking hook.

### One worktree per session

Select **New worktree** in Create or Edit Space (`"worktree": true` in JSON).
**n** now asks for a new branch name. Herdr runs Worktrunk in the project
folder, using its default branch unless you set `"base": "main"` or another
local branch. The checkout can live outside the project folder. Closing the
session leaves the worktree and branch intact.

Review Worktrunk commands before approving: **Approve & continue** saves trust
across branches, not just for this launch. Back cancels the approval. If
blocking setup fails, inspect the checkout before retrying. For background
`post-start` or `post-switch` hooks, prepare the checkout separately. See the
[approval guide](../DEVELOPMENT.md#optional-local-push-guard-and-worktrees).

### When a worktree session won't start

Worktree setup belongs to **each repository**, not to the app. A project
without `.config/wt.toml` can still open normally, but won't install Git hooks
or trust `.envrc` for you. In a trusted project, for example:

```toml
# .config/wt.toml — review both commands and the code they load first
[pre-start]
repo-hooks = "bash scripts/repo-hooks/setup.sh --nix"
nix-environment = "direnv allow"
```

This example uses **this fork's** installer. Adapt it to the repository; omit
commands you don't need. The commands run in parallel. `direnv allow` neither
installs Lefthook nor changes Desktop's `PATH`. Use an installer that can find
its own dependencies without an interactive shell. Approval covers project
command text, not the contents of scripts, `.envrc` or the flake. Don't enable
automatic trust for unreviewed checkouts.

1. In the **saved folder**, run `wt config approvals list --format json`,
   `wt hook show` and `git worktree list`. Worktrunk reads the invoking
   checkout's hook definitions but runs setup in the new checkout. Check that
   the selected **local base** includes the installer and is up to date.
2. If approval succeeded but no session appeared, inspect the reported folder
   and hook error. A failing `pre-start` stops Desktop **before** it opens
   panes. Another hook may already have succeeded. Check dependencies in the
   environment Desktop launches from, not just inside `nix develop`.
3. If splits repeat a direnv warning, check `pwd` and `direnv status` **in that
   checkout**. A new shell checks the same folder again. Review `.envrc` and
   everything it loads before granting trust. New hooks aren't retroactive.
4. After fixing the failed step, use **Open worktree** for an existing checkout,
   not **New** with the same branch. This opens the folder without rerunning
   Worktrunk, **Before session** or saved startup. Don't delete a checkout to
   dismiss an error.

## Recent actions and undo

In Whistle, press **Ctrl+Z** to undo the latest available management action
or **Ctrl+Shift+Z** to browse the history. Neither shortcut takes over in
TYPE. You can also open the list with `herdr-app do app.history`.
The list shows the last 32 management actions in this window, newest
first. Click an available undo action, or use **j/k** to select one and press
**Enter** for the action named at the bottom. **Esc** dismisses the list.

You can undo changes such as a tab rename, a session move or an agent label
change while the target still matches. Undoing a new terminal placement asks
before parking the terminal. Parking removes it from the layout without killing
it, but it can still exit with its parent. Undo does not roll back shell commands
or file edits. Ended processes and whole-session creation or closure are shown
for reference only.

## Recently Closed

Run `herdr-app do app.recently_closed`, or press **l** in Recent actions.
Use **↑/↓** to pick an item, **←/→** to choose an action and **Enter** to
review it. **Esc** cancels.

- **Reopen** creates fresh shells in the last known folders. Sessions regain
  their tabs and split directions, not exact sizes, zoom or focus. A pane
  splits beside a surviving neighbor when possible. Otherwise it opens as a
  tab in the original session, or in a new local session if that one is gone.
- **Pi…** and **Codex…** open the agent's own conversation picker for a
  single terminal (`pi --resume` or `codex --no-daemon resume`). Choose the
  conversation yourself. An agent's terminal ID isn't its conversation ID.
  Closing from Agents records only the selected agent, not its helpers.
- **Forget** removes the entry immediately. It doesn't delete files or chats.

The list keeps up to 20 reviewed local closes in this window, cleared on Core
reconnect or window exit. It covers terminal-only layouts up to 32 panes, not
mod panes, remote machines, WSL, normal process exits or scripted cleanup.
It stores no commands, terminal output or chat transcripts. If the terminal
is still running, show it instead of launching a duplicate.

Reopen doesn't replay jobs, run saved startup, approve hooks or recreate a
worktree. Normal shell profiles and agent configuration still apply. Review
the folders before confirming. Reopen refuses missing or changed directories;
if only some panes start, inspect them before continuing. A confirmed attempt
consumes the entry so a second click can't start the same layout twice.

## Whistle keyboard mode

[Whistle](https://github.com/Tuuxic/herdr-whistle)
adds a Vim-style navigation mode and a bar that shows **TYPE** or **WHISTLE**.
On the managed `main` layout, Herdr starts in **TYPE**. **Ctrl+Space** enters
**WHISTLE** (Normal mode); only plain **i** returns to typing by default.
**Enter** on a terminal and a second **Ctrl+Space** leave Normal on. Selecting,
clicking, creating, splitting or closing panes does not start typing. Normal
blocks ordinary local terminal keystrokes; explicit paste and scripted terminal
input still work.

### Fullscreen

On Linux, select a [pane](images/whistle/split.png) or an [open utility](images/whistle/utility-panel.png)
in Whistle and press **f**. The [selected pane](images/whistle/pane-fullscreen.png)
or [utility](images/whistle/utility-fullscreen.png) fills the display.
The sidebar, tab strip, other panes and Whistle bar disappear.
Press **f** again or **Esc** in Whistle to restore the previous layout.

Use **i** to type in a fullscreen terminal. In Browser, **Enter** resumes
browsing and **e** edits the address. **Ctrl+Space** returns to Whistle.
Inside Pull Requests, **f** keeps its file navigation action. Select the
utility frame to toggle fullscreen there.

Changing the selection, entering Resize or leaving the current view
restores the workspace. Fullscreen leaves **Shift+P z** pane zoom and
divider positions intact. It ends when you quit Herdr.

### Finding shortcuts

The bottom bar shows a few shortcuts for the current view and mode.
In **Changes**, for example, it shows how to switch tabs when the tabs
are selected and how to open a diff when a file is selected. Spaces and
Agents also show actions below the focused list. In Visual Line, that
strip shows how to skip or restore the current row. Resize replaces the
list shortcuts with resize controls. Terminal TYPE leaves hints off.

Press **?** in the main Whistle view or click **? Shortcuts** in the
bottom bar. The guide puts the active view or selection first, then
groups movement, menus and other shortcuts by where they work. In a PR
diff it shows file navigation, hunk jumps for multi-hunk files, and
different actions for a code line and a discussion thread. In a stack
preview, the guide explains how to review the proposed layers. In Overview,
it shows the merge shortcut when available. The list includes your Whistle
mappings and Desktop key bindings. The mode hints and PR toolbar also
follow your Whistle mappings. Compare the
[guide for a diff](images/prs/hunk-guide.png) with the
[guide for an expanded Space](images/whistle/space-guide.png).

Use **j/k** or **Page Up/Down** to browse, **G** for the last shortcut
and **gg** to return to the first. Press **/** or **i** to search
by shortcut, action or view. **Esc** returns to the same selection. You
can also press **?** again outside the filter. In TYPE, **?** is literal.
A personal binding or `null` for `?` in `whistle.json` takes precedence.

The default picker key is **:** in both the main layout and the fallback
Whistle profile (previously **/** in the fallback). Personal mappings win.

### Change client shortcuts

Choose **Copy path** in the shortcut guide for the current client file.
With no file yet, it copies the location where you can create
`keybindings.toml` beside `keys.json` in the Desktop app home.
On Linux this is normally `~/.config/herdr-app/`. Each action takes a list
of aliases. The PR toolbar and Resize bar show the first available key per
action. Open the guide to see every active alias. Omit an action for the default,
or use `[]` to turn it off. For example, to open the guide with **Q**, use
**w** for Visual Line and move between PR files with **,** and **.**, save

```toml
[actions]
guide = ["Q"]
visual = ["w"]

[review]
previous-file = [","]
next-file = ["."]
merge-options = []
```

A symlink to a dotfile works too. Save the target to change the running
app. If `keybindings.toml` is absent, Desktop reads `keybindings.json`
with the same sections and action names. A broken TOML file keeps its
priority until repaired or removed. Each shortcut file must be a regular
file of at most 1 MiB. On first launch, if the native shortcuts cannot
load, Desktop tries your `keys.json` alone, then uses the shipped keys
in memory. You can repair the file while Desktop is open.

Use uppercase letters for Shift, the character for punctuation, and names
like `ctrl-j`, `shift-tab`, `enter`, `space` and `f1`. Each alias is one
keystroke. Allow a couple of seconds for both Desktop and Whistle to
refresh.
A bad edit keeps the last working shortcuts and puts a problem in Whistle
settings. Removing both files restores defaults. Personal `whistle.json`
mappings, explicit unbinds and keys declared by a view still take precedence.

Desktop reads `desktop` and `terminal` before passing keys to Whistle.
For example, to enter Whistle with **Ctrl+G** or **F6** and open terminal
Find with **F4**, use

```toml
[desktop]
whistle = ["ctrl-g", "f6"]

[terminal]
search = ["f4"]
```

Existing `keys.json` shortcuts and the first strokes of personal chords
take priority. Changing a terminal action replaces the shipped shortcuts
for it. Desktop leaves your `keys.json` alone. With the default Whistle
entry, Desktop tries **Ctrl+Shift+Space** if **Ctrl+Space** is taken.
Native errors appear in `keys.error`. Desktop and Whistle validate their
own sections independently and keep their last working shortcuts. On Linux,
if an active Desktop or terminal shortcut would block `movement.type`,
both layers reject the edit. Check `keys.error` or Whistle settings for
the conflict. A personal chord reserves its first stroke too.

If only one layer accepted a change, Whistle checks which keys Desktop
actually installed. It keeps any working typing aliases. If they are
all taken, it tries the requested typing keys and then the default **i**.
Check Whistle settings for the temporary shortcut. If no key is free, select
the terminal and click **Resume typing** in the bottom bar. Correct the
file to restore normal shortcuts.

| Section | Actions |
| --- | --- |
| `desktop` | `whistle`, `undo`, `history` |
| `browser` (Linux) | `address`, `reload`, `search`, `back`, `forward`, `close` |
| `dialog` | `left`, `down`, `up`, `right`, `first`, `last`, `row-start`, `row-end`, `page-up`, `page-down` |
| `dialog` | `edit`, `pick`, `cancel`, `next`, `previous`, `filter`, `close-tab`, `agent-1` through `agent-9` |
| `terminal` | `copy`, `paste`, `paste-image`, `search`, `select-all`, `word-left`, `word-right`, `delete-word`, `line-start`, `line-end`, `delete-to-start` |
| `movement` | `field-left`, `field-down`, `field-up`, `field-right`, `left`, `down`, `up`, `right`, `pick`, `type`, `cancel` |
| `normal` | `picker`, `focus-spaces`, `focus-agents`, `focus-tabs`, `focus-panes`, `focus-utilities` and the same five names with `menu-` in place of `focus-` |
| `normal` | `first`, `last`, `row-start`, `row-end`, `page-up`, `page-down`, `resize` |
| `resize` | `left`, `down`, `up`, `right` |
| `spaces` | `create`, `edit`, `rename-session`, `remove` |
| `agents`, `tabs` | `create`, `close`, `rename` for each menu |
| `panes` | `split-right`, `split-down`, `close`, `rename`, `zoom`, `swap-left`, `swap-down`, `swap-up`, `swap-right` |
| `utilities` | `prs`, `tasks`, `automations`, `artifacts`, `browser` |
| `actions` | `guide`, `create`, `close`, `rename`, `edit`, `fullscreen`, `visual`, `skip`, `fold`, `expand` |
| `review` | `previous-file`, `next-file`, `previous-hunk`, `next-hunk`, `browse-files`, `comment`, `review`, `merge-options`, `back` |

To replace **U p** with **Y q**, change the prefix in `normal` and the
second key in `utilities`. This example also changes **gg** to **bb** in
lists. In a terminal, **b** alone scrolls to the top.

```toml
[normal]
menu-utilities = ["Y"]
first = ["b"]

[utilities]
prs = ["q"]
```

Keep at least one key for `movement.type` to get back to typing. If you
choose a lowercase letter, holding Shift with Caps Lock on still counts as
the uppercase shortcut. Use different keys for entering Whistle and returning
to typing. For example, with `desktop.whistle = ["ctrl-g"]`, keep `i` or
choose another free key for `movement.type`. Native shortcuts run first.

Use distinct shortcuts in the same context. A menu can reuse a key from
Normal because it waits for the second stroke. In PRs, **r** opens
Review. On a divider the same default starts Resize.

In Browser, the same `actions.edit` key as Spaces selects the address.
Your chosen Linux browser handles its own shortcuts. Herdr listens for
`desktop.whistle` to return to navigation. The optional Linux
[WebKit toolbar](browser.md#controls) reads `browser` keys live and also
follows `dialog.cancel` and the submit keys for `widgets.input`.

The [complete Linux JSON file](keybindings.json) is a copyable
reference. It includes the native controls under `widgets`. To select all
text with **F10** and submit a focused input with **F9**, use

```toml
[widgets.input]
select-all = ["f10"]
submit = ["f9"]
```

In the guide, search for **Text fields** to see editor actions, or
**Controls** to see shortcuts for lists, popovers and other widgets.
Each control has a separate scope. Keep printable text keys free in
`widgets.input`. A focused text field can handle its own shortcuts
before the surrounding popup. Use `dialog.pick` for the outlined
button in Whistle and `widgets.input.submit` for the focused input.
An action keeps its original meaning when moved. For example,
`shift-submit` still requests the previous match in terminal Find.
Other platforms can have different sets of control actions. Only
override actions that exist on your platform.

### Dialog keys

The shortcuts below are defaults. The `dialog` section controls navigation
inside popups independently of the main view. For example, to edit a
selected field with **q**, use **F6** to cycle and **F5** to dismiss, set

```toml
[dialog]
edit = ["q"]
next = ["f6"]
cancel = ["f5"]
```

`first` repeats the same key twice. `filter` focuses the guide's search
box. `agent-1` through `agent-9` launch the corresponding installed agent
in the New menu. `close-tab` closes the selected tab in the picker.
Use a chord or a non-printing key for `cancel`, `next`, `previous` and
`close-tab` because those shortcuts also work during text entry.

Terminal Find uses `dialog.cancel` to close and the same dialog keys
to move, pick and edit in Whistle. In TYPE use `widgets.input.submit`
and `widgets.input.shift-submit` for the next and previous matches.
The Find bar shows the first active aliases. `dialog.cancel` also stops
a drag in progress.

The PR file filter uses `widgets.input.submit` to open the selected
file. Use `dialog.cancel` to return to navigation from a filter, a
draft or a task editor. These shortcuts work in TYPE. After leaving
the field, `movement.cancel` takes you back in Whistle.

Read the mode bar at the **bottom of the popup**. It stays below the choices
while they scroll. The main bar shows where you'll return.
A green **TYPE** outline marks the input. In **WHISTLE**, a blue outline marks
the selected row or control. If filtering leaves no matches, the outline stays
on the filter; **i** lets you edit it again. A menu or confirmation with no
input stays in **WHISTLE**; **i** doesn't start typing in a pane behind it.

New session, Create/Edit Space and
rename prompts open ready to type. In **TYPE**, letters including **h j k l i r** are
literal. Use the same configured **Ctrl+Space** shortcut as in the main view to
enter **WHISTLE**. Repeating it stays in WHISTLE. By default, **i** on an
editable field starts typing again. Closing a dialog restores the previous
view and mode.

- In popup **WHISTLE**, **gg** jumps to the first visible choice and **G** to
  the last. **0** or **^** and **$** select the first and last controls on a
  row (Cancel and Save, for example). A single control stays selected. These jumps don't
  activate anything. In **TYPE**, the same characters are literal.
- **j/k** move down/up through visible rows; **h/l** move left/right. At the
  bottom, **j** stops. From Save, **h** selects Cancel and **l** returns to
  Save. **l** on a text field does not edit it. Use **Enter** to activate the
  outlined choice. **Esc** closes a rename prompt; in the Space and session
  forms it first leaves text input or backs out of an open list.
- In Settings, **j/k** choose a section. Press **l** to move into its controls,
  **j/k** to move between them, **Enter** to activate and **h** to return to the
  sidebar. In Add a machine, **l** moves to Over SSH and **h** returns to
  Your herd from the first SSH column. Use **Ctrl+Space** first when typing.
- In History, **l** moves from Recent actions to Recently Closed. **h/l** move
  between actions on a closed entry. From Reopen, **h** returns to Recent actions.
- In a close dialog, **Enter** confirms by default. **h Enter** cancels.
  In the PR list, choosing a merge method focuses the final merge or
  queue button. **Enter** submits it. **x** dismisses the popup.
  The full confirmation page in Conversation starts on **Cancel**.
  The Worktrunk approval screen starts on Back. **l** selects Approve.
- Use **Ctrl+Space** then **j/k** to browse the Go to picker. Clear the
  search to see New tab and New session. For safety,
  pressing **Enter** on an unmatched search does nothing. If activity reorders
  results, the same tab stays selected. If it disappears, move to a new result
  before pressing **Enter** or **Ctrl+D**. You can fold Earlier
  while filtering; editing the query reveals matching rows again without
  changing the unfiltered fold. In terminal search, **j/k** step through matches and
  **h/l** move between the query, arrows and close button.
- Context menus keep your choice as new commands arrive.
  If a selected agent disappears from **New**, move to another row before
  pressing **Enter**. Switching sessions closes **New**.
- **r** has no Resize target in these dialogs. A pane, utility or sidebar in Resize
  stays put behind the dialog, then resumes in Resize when it closes.

On Linux, **Ctrl+Shift+V** and **Shift+Insert** paste in the terminal.
Use **Ctrl+V** to paste text in a focused dialog input. Terminal Find
also accepts the terminal paste shortcuts while editing.

### Main view

In Normal, **a**, **s**, **t**, **p** and **u** jump to Agents, Spaces, Tabs,
Panes and Utilities.
Press **n** to create or **x** to close in the outlined field. In Spaces,
Tabs and Panes, moving the pointer over another item **in that field** targets
it without a click. Keyboard navigation takes precedence again. For close,
rename, split, zoom and swap, the matching Shift menu takes its target when
you open it. If that target disappears, reopen the menu. A helper that exits
while the Agents menu is open won't redirect a close to its parent.
Movement and folding still start at the outline.

| Field | **n** | **x** |
| --- | --- | --- |
| Agents | Open the new terminal menu | Ask to close the outlined agent and its descendants |
| Spaces | Start a session in the targeted Space | Ask to close the session |
| Tabs | Create and select a tab | Ask to close the tab |
| Panes | Split right | Ask to close the pane |

Outside [PR selection](#select-several-pull-requests), **x** closes the
selected utility without closing the terminal. It does nothing on a section
header. **Shift+S x** removes a saved
Space entry, not its sessions. In `main`, closing a session, tab or pane asks
for confirmation once, whether the terminal holds an idle shell, a running
command or an agent. Closing the last pane closes its tab; closing the last tab closes its
session. The dialog names what will close and counts the affected panes and
terminals. **Esc** cancels. **Enter** activates the selected button. If the set
changes while the dialog is open, review the target again. Scripted Desktop
commands keep their existing confirmation requirements.

#### Select agents, tabs and panes

In Whistle, outline an agent or helper and press **v** or **Shift+V**.
Use **j/k** to extend the selection across visible agents, skipping section
headers. In Tabs, use **h/l** instead. The cursor moves without switching
terminals. **gg** and **G** reach the ends of the list. **Space** skips or
restores one row. **Esc** cancels.

In Panes, press **v** or **Shift+V**. Use **h/k** for the previous pane or
**l/j** for the next in split order. The highlighted headers show which
panes are selected. Only visible panes in the current tab participate.

Press **x** to inspect the batch, then **Enter** to close. Closing every pane
closes its tab. Closing every tab also closes the session. Agent review counts each selected tree once and
includes descendants even in other tabs. To keep a helper, exclude its
parent too. If the order changes during selection, start a new range.

#### Close several sessions

Press **s** and use **j/k** to outline the Space header. Press **?**
to see the sequence for that Space and the number of sessions it covers.
On a folded header the guide shows how to expand it. Press **v**
or **Shift+V** to select its first visible session, then **G** to select
all visible sessions in that Space. Start on a session instead to extend
across groups. **j/k** and the arrow keys extend or shrink the range.
**gg** and **G** reach its first and last available sessions. Press **Space**
to skip or restore the row under the cursor. The **VISUAL LINE** bar shows
the selected count. Headers and folded sessions are excluded. Your active
terminal stays in place.

To keep one session open, press **v** on the expanded header, move to
that session, press **Space**, then **G**. In [this example](images/whistle/selected.png),
skipping Toolbar leaves 11 of the 12 sessions selected.

Press **x** to review the selected sessions and the terminals that will end.
In the [batch review](images/whistle/batch-review.png), use **j/k** or
**Page Up/Down** to inspect the tab, pane and terminal counts.
The machine and session ID below the list identify the highlighted row,
even when names repeat. **h/l** choose
Cancel or Close sessions. **Enter** confirms the selected action.
**Esc** cancels the selection or the dialog.
If the session list changes during selection, start a new range. Saved Space
entries, worktrees and files stay in place.

#### Tabs and utilities

In Tabs, **h/l** select the previous/next tab. Hold Shift with a jump key to
open its action menu instead: **Shift+P** then **v** splits right and **Shift+P** then **s**
splits down. Press **r** in the Panes, Tabs or Spaces menu to rename the
selection, or **x** to close it. **:** opens the Go to picker, ready to
find a tab, space or agent. Use **Ctrl+Shift+F** for terminal Find on Linux
and Windows, or **Cmd+F** on macOS.

The default global key map is empty. **Ctrl+Shift+T** no longer creates a
tab, and **Ctrl+Z** in TYPE goes to the terminal. Whistle keeps its mode
switch and navigation. Use `whistle.json` for Normal mappings or `keys.json`
for your own native shortcuts. Only byte-identical old defaults upgrade
automatically. Existing personal bindings take precedence.

In Agents, Spaces, Tabs and Utilities, **gg** jumps to the first visible item
and **G** to the last. In Tabs and Utilities, **0** or **^** also goes to the
start and **$** to the end. These jumps stay within the current section and
skip folded rows and settled tabs. In Panes, **g** and **G** still scroll the
terminal.

Tabs and Utilities form one row. Press **l** on the last tab to outline the
first visible utility, or **h** on the first utility to select the last open
tab.

**u** outlines a utility in the top bar. Browse the utilities
with **h/l** without opening them. **Enter** does the same thing as clicking
the outlined icon. **j** selects the open utility frame, or the top-right
visible pane if no utility is open. **p** returns directly to the selected terminal. **Shift+U** opens the
Utilities menu. Choose **p** for PRs, **t** for Scheduled Tasks,
**a** for Automations, **r** for Artifacts or **b** for Browser. The menu also works
when the window is too narrow for icons. When both columns won't fit,
the utility moves below the terminal. Making the window wider restores the
side-by-side layout. Dismissing the picker over a draft returns typing
to that editor while it remains visible.

Opening a utility in Normal outlines the whole utility. In Browser,
press **i** to browse and **Ctrl+Space** to navigate again.
From the rightmost terminal press **l** to select the
utility. **h** goes back and **k**
selects its toolbar button. When stacked, **j** enters the frame from the
bottom terminal, **k** returns, and **h** goes to Spaces. A restored utility
doesn't take selection just because you switched sessions.

**Enter** moves the outline inside. On an icon or frame, **i** never starts
typing into a terminal behind it. Use **p i** to type in the current terminal.
From Spaces, Agents or Tabs, **i** still returns to the current terminal.
Use **Esc** to back out one level at a time, or **p** to skip straight to
the terminal in Normal. The utility stays visible until you toggle it off or
press **x** on the active icon, frame or inside the utility. In TYPE, **x**
enters text.

**Scheduled Tasks and Automations.** **Shift+U t** lists schedules.
**Shift+U a** lists those same schedules plus event rules. Edits and pauses apply in both views.

Choose **New scheduled task**, enter a name and instructions, then choose
a local start date and time. For a price check every two days, choose
**Every N days** and set **Repeat every (days)** to `2`. You can also run
once or choose weekdays. Use **Enter** for choices, **i** to edit a field,
**Esc** to leave typing and **G** to jump to **Save and enable**.

Choose Codex, Pi, Claude Code or a custom command. Install and sign in to
the agent first. Leave model and reasoning blank to use its defaults.
**Stop when** adds an instruction for the agent. Each preset runs one
non-interactive prompt and finishes when the program exits. A custom
command takes a JSON array, for example
`["my-agent", "--model", "{model}", "--effort", "{effort}", "{prompt}"]`.
Include `{prompt}` and omit unused flags. Use an agent that exits on completion.
Rules run with your permissions in the chosen local folder.
Before a scheduled task can start, set up [scheduled Briefs](#scheduled-briefs).

For **New PR automation**, select a local terminal pane in a checkout with
a github.com origin and authenticated `gh`. Desktop checks once a minute
while that session exists. It looks for new, still-open PRs from the
saved branch in the same repository, including drafts. Each matching
number triggers once. A changed checkout waits for the original branch
and origin. The agent gets the PR URL. A PR opened and closed between
checks can be missed. Recreate the rule to target a different session.

The main layout checks the clock every five seconds, even with both panels
closed. On reopening, each enabled schedule runs only its latest missed
occurrence. A busy task skips a due slot. If a run ended while Desktop
was closed, Desktop checks its finish time in Core to avoid repeating work.
If Core cannot confirm when it ended, Desktop skips the missed slot.
**Run now** leaves the calendar unchanged. **Pause** prevents future runs
and **Resume** skips paused time.
A run already in Core can finish after you quit Desktop. Every run starts
fresh. Open a rule to see its ten most recent results. Choose **Output**
on a running or finished entry for a snapshot of the last 320 lines
(up to 16,000 characters) while Core retains it. Deleting a rule leaves its Core terminals
alone. See [security and privacy](security.md) before enabling a rule.

### Pull requests

In a local session, select a terminal in a checkout with a github.com
`origin` and sign in with `gh auth login`. Press **Ctrl+Space** for Whistle,
then **Shift+U p** to open PRs. Press **Enter** to move inside the panel.
Use **j/k** to choose a PR and **Enter** to open **Conversation**.
You can also click **PRs** in the top bar and then click a PR.

| Where you are | Default keys | What happens |
| --- | --- | --- |
| Any main Whistle view | **?** then **/** | Search the shortcuts for this view |
| PR list or Conversation | **R** | Refresh from GitHub |
| Inside PRs | **Tab** or **Shift+Tab** | Switch between content, tabs and toolbar |
| Conversation | **f** | Jump to Files changed |
| Files changed or a diff | **f** then **i** | [Browse files](images/prs/file-browser.png) and filter paths |
| Diff | `[` and `]` | Open the previous or next file |
| Diff with multiple hunks | `{` and `}` | Jump to the previous or next hunk |
| [PR list](#select-several-pull-requests) | **v**, **j/k**, **m** or **x** | Review merging or closing selected PRs |
| Code line | **v**, **j/k**, **c** | Select lines and draft a comment |
| [Stack preview](#create-or-extend-a-github-stack) | **G**, **j**, **Enter** | Review the PRs to create or extend a stack |
| [Conversation with merge options](#merge-options) | **m** | Check available merge methods |

#### Read PRs from an agent

With Desktop running on the main layout, the PR utility can answer
queries even when its panel is closed. Reads leave focus, selection and
local notes alone.

```sh
herdr-app do prs.status
herdr-app do prs.list --space "$space" --pane "$pane"
herdr-app do prs.inspect --space "$space" --pane "$pane" --repo "$repo" --number 42 --page 1
```

- `prs.status` reports the selected native session and pane, local checkout
  candidates, key bindings and the displayed PR selection or range.
- `prs.list` reads GitHub and returns `open` and `linked` arrays. A linked
  PR missing from the open list can still be inspected by number. Choose
  a pane if the session has multiple working folders.
- `prs.inspect` accepts `owner/repo`, a PR number and optionally both
  `head` and `base` commit IDs. It returns the revision, stack, checks,
  review decision, advisory merge readiness and file count. Add `page`
  for up to 100 file paths and change counts. `changes.truncated` flags
  GitHub's 3,000-file limit.

Replies from the utility have `version` 1 and an `ok` flag. Errors return
a nonzero exit code and an `error` message. Remote sessions are unsupported.
Offline reads fail explicitly. Missing checks or rules are unknown.

#### Show a PR or file

`prs.open` explicitly shows a local session and its PR utility. Omit
`view` for Overview. Pass `changes` to see files or `file` and an exact
path to open a patch. An optional page limits the file search.

```sh
herdr-app do prs.open --space "$space" --pane "$pane" --repo "$repo" --number 42 --view changes
herdr-app do prs.open --space "$space" --pane "$pane" --repo "$repo" --number 42 --view file --path search.ts --head "$head" --base "$base"
```

Supply both revisions to reject an outdated comparison. Missing files and
stale revisions fail before switching sessions. Repeating the same request
returns `changed: false` and keeps the reading position. Finish an edit,
selection or confirmation before opening another view. This command never
posts a comment or changes a PR on GitHub.

#### Session links and local comments

`prs.link` verifies and pins a PR in this session. `prs.unlink` hides the
link, including automatic matches, and keeps local comments. `prs.drafts`
reads the same Review tray, optionally filtered by draft ID. Reading notes,
unlinking and discarding work without GitHub.

```sh
herdr-app do prs.link --space "$space" --pane "$pane" --repo "$repo" --number 42
herdr-app do prs.draft --space "$space" --pane "$pane" --repo "$repo" --number 42 --head "$head" --base "$base" --body "Check empty results" --path search.ts --line 12
herdr-app do prs.drafts --space "$space" --pane "$pane" --repo "$repo" --number 42
herdr-app do prs.unlink --space "$space" --pane "$pane" --repo "$repo" --number 42
```

Omit the path and line for a general comment. For a range, add an
inclusive `start` in the same hunk. The default side is `RIGHT`. Use
`LEFT` for deletions. The utility checks both commits and the actual
patch before saving. To edit, pass `id`, the exact `previous` body and
the new `body` without changing the location. To remove just one note,
use `prs.discard` with its ID and previous body. For text that looks like
a JSON value, pass the whole argument object as JSON to preserve its type.
These operations never publish to GitHub.

#### Confirm a review action

Preview before acting. Choose `comment` with a draft ID, `review` for all
nonempty notes, or `handoff` for the visible idle agent beside the review.
Inspect the returned content, PR, commits, account and destination. A
preview never publishes anything.

```sh
herdr-app do prs.preview --space "$space" --pane "$pane" --repo "$repo" --number 42 --head "$head" --base "$base" --action review
```

Use the returned `token` with the same checkout. To stop, run
`herdr-app do prs.cancel --space "$space" --pane "$pane" --repo "$repo" --token "$token"`.
Only after explicit approval of that exact action, confirm once.

```sh
herdr-app do prs.confirm --space "$space" --pane "$pane" --repo "$repo" --token "$token" --confirm true
herdr-app do prs.result --space "$space" --pane "$pane" --repo "$repo" --token "$token"
```

The running utility keeps up to 32 previews and results in memory. Preview
tokens expire after five minutes and are consumed on confirmation, even
when validation fails. Results last up to 30 minutes. Reloading the
utility clears them. A confirmed post clears only the published drafts.
A handoff keeps the notes and uses Core's idle check. On a lost reply,
read the result. If it says `unconfirmed`, check the destination before
making another request.

#### Preview a stack from the CLI

`prs.stack` lists GitHub membership and the local session's view separately.
Read layers in base-to-tip order. `partial` means at least one layer is
absent from that view. A compatible linked chain includes a `proposal`
with `action` and `targets`. Pass the exact array of `{number,head,base}`
objects to `prs.preview`.

```sh
herdr-app do prs.stack --space "$space" --pane "$pane" --repo "$repo" --number 42
herdr-app do prs.preview --space "$space" --pane "$pane" --repo "$repo" --action create --targets "$targets"
```

For `append`, the first target is the existing tip. It is checked again
and excluded from the additions. Review `preview.adding`, the destination
and each revision before using the same single-use confirmation flow.
If the links or order change, inspect the proposal again. Only GitHub
can confirm that it created or extended the stack.

#### Merge a PR from the CLI

```sh
herdr-app do prs.preview --space "$space" --pane "$pane" --repo "$repo" --number 42 --head "$head" --base "$base" --action merge --method squash
```

Choose `merge`, `squash`, `rebase` or `queue` when GitHub allows it.
Like **m** on a card, this includes the required lower layers of a
native stack. To limit a selection explicitly, replace the number and
commits with `--targets` and an array of pinned PRs. An exact selection
must include every required open dependency. Review `pulls`, `preview.open`,
the destination, commit effect and warnings before choosing whether to
confirm. Confirmation checks the account, checkout, links, revisions and
branch rules again.

A `queued` or `pending` result is incomplete. `prs.result` checks the
receipt and affected heads using read-only requests. A rejected merge
reports `failed`. Only `merged` confirms completion. CI checks alone
cannot establish the result. Automatic deletion of remote branches is
controlled by GitHub repository settings. These commands do not remove
local branches.

For independent PRs, pass `--targets` in the intended order. Choose one
common merge method or close without merging. To close one independent
PR you can also supply its number and both commits.

```sh
herdr-app do prs.preview --space "$space" --pane "$pane" --repo "$repo" --action close --targets "$targets"
```

Inspect `preview.independent` before confirming. Herdr checks the whole
selection and then each PR before sending. A batch can stop partway
through. Read each entry in `layers`, including any marked `Not sent`.
`prs.result` can verify uncertain outcomes but never resumes a batch.

#### List and refresh

Moving between panes in one session keeps the current checkout, scroll
position and selection. To review a different checkout, focus its terminal
and press **R** in PRs. Herdr opens that checkout's list. Return to the
reviewed checkout before confirming an action.

Switching desktop workspaces keeps your merge popup, selection and
scroll position. Returning never submits an action. If the session or
checkout changed, review the new list before confirming again.

The list includes drafts and contributions from forks. The header
refresh icon or **R** refreshes the list or Conversation. The
visible list also updates when an agent finishes work, a PR report arrives
or 30 seconds pass. Herdr loads stack positions with each page of open
PRs. It checks linked PRs separately when GitHub omits that information,
when a PR leaves the open list or after changing a stack or merging.

**Recent** means Herdr reused a list from the last 30 seconds. On a
reopen it verifies the GitHub account and repository, checkout, session,
links and reports before restoring folds and your reading position.
The original refresh time still applies. A verified older list can stay
visible during an update. If that fails, the panel flags the previous
results and retries on the next poll.

Revisiting Conversation can reuse details, checks and comments for up to
20 seconds. **m** can reuse the same details and checks. It always reads
current merge rules and permissions. Closing a large preview stops later
groups of requests. Verified changes stay in a bounded memory cache for up to
five minutes, keyed to the PR, head and base commits, and page. Refresh
to bypass the cache. After checking revisions, Herdr verifies the GitHub
account, repository and checkout again before publishing a review, closing
or merging PRs, changing a stack or pushing a rebase. If the account
changed, refresh the list and review the action again.
Cached patches and comments never go in the local draft store.
After refreshing Conversation, **f** restores the file batch, selection,
scroll and horizontal position only if both commits are unchanged.

Click or press **Enter** on **This session** or **Other open PRs** to fold
or expand each group independently. Without links the second heading reads
**Open PRs**. Counts, linking and refresh stay available while folded.
Links stay here across branch switches,
closure and merge. The list remembers a unique open PR whose head matches
the checked-out branch in this repository. For a series created with
`gh pr create --head feature-b --base feature-a`, it also follows the
unambiguous chain of open base PRs when branch names and revisions agree.
**Branch** marks a match. Anyone with access could have opened that PR.
If another local session has linked the PR, its name appears on the card.
Open the PR and choose **Resume** with the session name to return to its work.
Each session keeps its drafts separate.

Use **Link to session** in Conversation or **Link a pull request** at the bottom
of the list. In the [link form](images/prs/link.png), enter a number, `#42`
or the full pull request URL for that origin. Press **Enter** to verify it
with GitHub. This also works for a PR closed before the list first saw it.
An agent can report a PR from its terminal or helper with
`hc label "$HC_TERMINAL_ID" herdr.pr.42=https://github.com/owner/repo/pull/42`.
Replace the number and URL. **Unlink from session** keeps local notes and
prevents an automatic relink. Open PRs return to the repository list.

#### Read a pull request

**Conversation** starts with the title, number, state, author and source
and target branches. Click the **Stack** badge beside the PR state in
Conversation or Files changed. It opens the loaded layers with the current
PR marked. Choose another layer to read it. Local
stack suggestions appear separately under **Preview stack**.

The opening post shows the full description or **No description provided**.
Headings, checklists, links, tables and code use GitHub-flavored Markdown.
Images show their alternative text. Comments and submitted reviews follow
in time order. Replies stay with their inline thread. Select **Load earlier
activity** to read beyond the most recent 30 comments and reviews.
Herdr loads the latest 100 inline comments separately. If a read fails,
the panel says which part of the conversation is missing.

The title and tabs stay in view. Use **j/k** to move through a long post
and **Ctrl+D** or **Ctrl+U** to read a page at a time. **G** selects the
last readable post. Continue with **j** to inspect actions and checks.
Expand **Checks** after the
discussion to inspect up to 100 results. GitHub’s overall status includes
any additional checks.

Choose **Files changed** or press **f** to see patches, discussion counts
and local drafts without checking out the branch. Open a file and select a
thread under a line to read the discussion on that revision. **Esc** returns
to the file list. Return to **Conversation** to continue where you left off.

Herdr uses `gh api` to verify both commit IDs when loading a file batch
or posting a review. This works even if your version of `gh pr view`
cannot show the base commit.

#### Create or extend a GitHub stack

**Preview stack** appears in the [session list](images/prs/stack-list.png)
and [Conversation](images/prs/stack-overview.png) when open PRs from the same
repository form a chain. Each PR targets the branch below it, and both
revisions of the shared branch must match. Draft PRs can be part of a
stack. Refresh after a push. Herdr skips ambiguous chains and fork branches.

The [preview](images/prs/stack-preview.png) shows the top PR first and the
base branch at the bottom. Layer 1 is closest to the base. Click a layer
or press **Enter** to review it. **← Stack** returns to the preview. Your
selection stays visible in a [narrow window](images/prs/stack-narrow.png).
On long lists and [stack previews](images/prs/stack-long.png), **Ctrl+D**
and **Ctrl+U** page through the cards. Hover over a two-line title to read
the full text.

Select a PR in an [existing stack](images/prs/stack-existing.png) and click
its toolbar badge, or press **Shift+Tab**, **0**, **Enter**. Use **j/k**,
**gg** or **G** to browse the stack, then **Enter** to read a PR.
**Esc** returns to the previous view. The badge shows loaded layers across
both list sections. A [gap](images/prs/stack-partial.png) marks a missing
layer. Browsing leaves session links and GitHub unchanged. Choose the stack
heading for merge and rebase actions.

To create a [GitHub stack](https://docs.github.com/en/rest/pulls/stacks#create-a-pull-request-stack),
link each PR in an existing branch chain. In **Preview stack** choose
**Create stack on GitHub**. Check the list from bottom to top and confirm.
This groups the PRs without pushing, rebasing or retargeting branches.
If GitHub stacks are unavailable, the branch chain still works in Preview.

To [extend an existing stack](https://docs.github.com/en/rest/pulls/stacks#add-pull-requests-to-a-pull-request-stack),
link its current top PR and the new PRs. The first new PR must target
the top branch, and each next PR must target the previous one. **Preview
stack** marks [proposed layers above the existing stack](images/prs/stack-add.png).
Click **Add to stack** or press **G**, **j**, **Enter**. Review the
[current tip and new layers](images/prs/stack-confirm.png) in order, then
confirm. Only the additions go to GitHub. If a branch or membership
changed, refresh and check the new preview.

In the sample stack, `#42` is the current top PR. The two new PRs target
the branch below them. The preview shows `#71` at the top. The confirmation
lists `#68` first and `#71` second, the order GitHub adds them.

#### Select several pull requests

On an open PR, press **v** or **Shift+V** and extend with **j/k**, **gg**
or **G**. Selection skips closed PRs and headings. **Space** skips or
restores a card. **Esc** cancels. For example, **v G** selects all visible
open PRs from the current card to the end of the list.

- **m** checks the selected PRs and offers the available methods. For a
  GitHub stack, include every open layer from the base through the target.
  Skipping a required PR blocks the selection.
- **x** reviews closing the selected PRs **on GitHub without merging**.
  This does not discard local review drafts.

Keep the panel open. For independent PRs it processes one at a time
in list order. A shared base can advance to the result of the preceding
merge. A conflict, unexpected revision or failed request stops the batch;
earlier writes are not rolled back. Check the result before retrying.
Hiding the panel prevents further requests but cannot cancel one already sent.

#### Merge options

From the PR list press **m** and choose a method. The confirmation opens
with the final merge or queue button outlined. Check the target and press
**Enter** again to submit, or use **x** or **×** to dismiss the popup.
While Herdr checks the stack and submits the request, further clicks or
keypresses cannot resubmit it. The result stays visible until dismissed.

On a stacked PR, **m** includes that PR and its open dependencies below it.
On the stack heading, **m** targets the whole stack. Check the count and
destination before you confirm. Herdr submits one request through the target.

The list and Conversation show GitHub’s merge status. **Ready** means
GitHub reports a clean merge. **No conflicts** leaves other requirements
unconfirmed. **Checking** and **Conflicts** let you refresh after GitHub
finishes computing or you resolve a conflict. **Blocked** or **Behind**
can require a branch update, review or merge queue. Conversation also calls
out pending or failed checks, including optional ones.

The method picker shows the destination branch and what each method adds.
**Through #N** includes the selected PR and its open dependencies below it.
**Full stack** includes all open layers. Already merged layers do not add
commits. For example, squashing three open PRs adds three commits to the
destination branch. The confirmation shows this count again.

To merge an open PR, press **m** in **Conversation** or choose
**Merge pull request** below the checks. Herdr checks the repository's
[merge methods](images/prs/merge-methods.png), your access and the target
branch's merge queue and [rules](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/configuring-pull-request-merges/about-merge-methods-on-github).
For stacked PRs it checks the stack’s base. A linear history requirement
excludes merge commits. When available, GitHub’s preferred method
is selected among the permitted choices. Open it or choose another.
Review the destination and revisions. **Cancel** starts selected.
For a single PR, **Squash and merge** and **Create a merge commit**
show [GitHub’s suggested title and description](images/prs/commit-message.png)
when available. Click a field or press **i** to edit it. **Enter** in the
title moves to the description. **Esc** returns to navigation. Cancel
discards edits. If the preview is unavailable, **Commit options on GitHub ↗**
opens the PR for editing the message there.

Choose the final confirmation to submit. Herdr checks the checkout,
GitHub account, permissions, branch rules and reviewed revisions again.
GitHub enforces required checks and reviews.

**Queue accepted** means GitHub accepted the request. The layers can land
separately. **Merge pending** means the request is still awaiting a result.
**Merge unconfirmed** means Herdr could not verify what happened.
If a receipt identifies a different commit, method or operation, Herdr
checks the reviewed PRs instead. Use **Refresh result** in the list
popup to check GitHub without sending another merge. Expand **Pull
requests** for the last observed state of
each layer. CI checks on a PR card are independent of the merge result.

Manage automatic remote branch deletion in [GitHub repository settings](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/configuring-pull-request-merges/managing-the-automatic-deletion-of-branches).
Herdr does not change this policy.

For a **GitHub stack**, press **m** on the stack heading or choose
**Merge stack** to review the whole stack at once. A session heading
requires the complete linked stack. GitHub handles a direct stack merge
in one request. **Squash and merge** creates one commit per PR,
**Create a merge commit** preserves
commits with one merge commit per PR, and **Rebase and merge** replays
the individual commits. Availability depends on repository rules.

If the base has moved, **Rebase stack** can update eligible branches
without merging. Review the revisions before confirming. Herdr rebases
in a temporary checkout and pushes the updates together, with a lease
on each original revision. A conflict or a changed branch stops the
push. Your local checkout stays untouched. If only **Open stack on
GitHub ↗** is available, review the [stack on GitHub](https://docs.github.com/en/pull-requests/how-tos/merge-and-close-pull-requests/merging-stacked-pull-requests)
and refresh in Herdr after the update.

To merge part of a stack, open **Conversation** on that layer. The
[merge box](images/prs/stack-merge.png) marks the current PR in blue.
Its button counts that PR and **every open layer below it**. Link those PRs
before merging. To merge only the bottom PR, open that PR.

For a **suggested stack**, each PR merges into its own base branch.
Herdr checks the displayed revisions again
before sending the request. Refresh after a push and review any changes.

#### Navigate changed files

Use **j/k** to move down or up within the current region and **Ctrl+D/U**
to page. **gg** and **G** select the first and last PR, stack layer, post,
file or patch row, including those outside the viewport. Folded groups
hide their contents. Move up from a PR to select its group or stack heading.

Press **Tab** from a post or file to reach the pinned tabs. **h/l** moves
left or right on the same row. **0** and **$** select its ends. A single
item stays selected. Press **Enter** to activate the outlined control.
**Shift+Tab** returns to the previous region and restores your selection.
From the content, **Shift+Tab** reaches the toolbar directly.

In the diff **h/l** pans the code and **0/$** goes to either edge without
moving the cursor. The old and new line numbers stay visible. Stronger shading marks the changed text in paired lines. Use
**Prev** and **Next** or `[` and `]` to step between files. Click a file in
the scrollable list above the code. Drag the divider to widen the panel
and see [changed files beside the diff](images/prs/file-column.png).
The list and code scroll independently. You can resize while choosing a
file without losing the selection. If every file in a batch shares a
directory, the column shows that directory once at the top. Filtering
still matches the full path.

Press **f** in Conversation to jump to Files changed. On a
[long file list](images/prs/changes-long.png), the PR title and tabs stay
visible as you page through the paths. The markers match the diff browser.
For example, **M** means modified, **A** added and **D** deleted. The
counts under a path show discussion and local drafts for that file.
Click a file or press **Enter** to open it. In the diff, `]` takes you from file 100 to 101 and `[` takes
you back without reopening Files changed.

From Files changed or a diff, **f** opens the file browser, even in a
short window. Use **j/k**,
**gg**, **G** or **Ctrl+D/U** to select a path. Press **i** to filter by
name or directory. The [filter](images/prs/file-filter.png) also matches
old paths after a rename. Press **Enter** to open a match or **Esc** to
move among matches. When a PR spans several batches of 100 files,
**h/l** loads the previous or next batch with the same filter. Press
**Esc** in the browser to keep reading the original diff.

![The file browser above a diff, with the first 100 of 103 paths loaded](images/prs/file-browser.png)

In a file with several hunks, press `{` or `}`
or click **↑** or **↓** to jump between them. **Ctrl+D** and **Ctrl+U**
move the selection by a page of code. Switching files on the same revision
restores the selected line and its surrounding code. The **← Files**
button returns to the current file in Files changed. **G** goes to the
last row. On nested pages, the back arrow takes you to the previous screen. In a narrow panel the
header shows the filename. Hover for the full path. **←** and **→** in the
file strip replace the Prev and Next labels. Press **Esc** or **Backspace**
to return directly, or **Shift+Tab** to the toolbar, **0** for the back arrow
and **Enter** to return.

#### Comments and reviews

Press **i** on a PR or click a diff line to draft a comment. For a range,
press **v** or **Shift+V**. The diff outline turns purple. Move with
**j/k** and press lowercase **c**. Use lines on one
side of a single hunk. **Esc** cancels the selection. The
[comment popup](images/prs/comment-popup.png) keeps the selected lines
highlighted behind your draft. In the editor,
**Esc** or **Ctrl+Space** returns to navigation. **Done** keeps your draft
and returns to the diff.
**Post to GitHub** in the editor publishes just that comment after confirmation.

Open **Review** or press **r** to read, edit or discard local comments and
jump to the lines they cover. A changed diff needs a new line selection.
Choose where to send all nonempty comments for this PR.

- **New agent** starts an installed agent in a new tab in the current folder.
- **Send to** names the rightmost visible agent in the same tab. Check its
  terminal address and folder before confirming. The agent must be idle.
- **Post to GitHub** publishes a single review with inline threads and
  general notes. Herdr removes the corresponding drafts after GitHub confirms.

Both agent options ask the agent to address every comment and keep the
drafts local. They include the PR URL and revision. Leave out secrets.
Drafts are stored as plain text by session, repository and PR, and sent
as process arguments when you choose a destination.

See [Conversation](images/prs/overview.png),
[Files changed](images/prs/changes.png), [line diff](images/prs/diff.png),
[Visual Line](images/prs/visual-lines.png), [local review](images/prs/review-local.png)
and [review thread](images/prs/thread.png) in a sample session. Compare
[a stacked file list](images/prs/stacked.png) and
[a wider diff](images/prs/wide.png) when resizing the utility.

### Browser

In a local space, press **Shift+U b** or click **Browser**.
In Whistle, press **e** to edit the address. Type `example.com` or
`localhost:3000` and press **Enter**. The page
opens [in the utility panel](browser.md). On Linux X11, the panel hosts
a new window of your configured browser using its current profile. Your
existing windows stay where they are. Chrome needs no setup. Each local
space keeps its tabs when you switch to another utility or space.

**Ctrl+Space** returns to Whistle. Press **f** for [fullscreen](#fullscreen)
or **e** to select the browser's
address bar or **Enter** inside the utility to resume browsing. **Done**
closes the view.

Use **Settings** below the page on Linux to choose a browser and
profile or enable **Open links in Herdr**. With the switch on, web links
in terminals and views open the panel even when it's closed. See
[profiles and routing](browser.md#profiles-and-links) for details.

### Movement, agents and resizing

**Ctrl+U/D** scrolls the terminal when it is selected. Inside a utility the
utility handles scrolling. Lists and the frame never scroll a pane behind them.

**h/j/k/l** move within a field first and never wrap. At a pane's left or
upper edge, **h** outlines the current Space and **k** outlines the current
Tab. **j** from Tabs and **l** from Spaces or Agents return to the selected
pane. If that selection is gone, navigation uses the first visible item.
**j** at the bottom of Spaces outlines the current agent or its folded group,
falling back to the first visible agent without activating it. **k** from the
top row returns to the current Space. You can also reverse immediately with
**k** if you landed on the first agent. Hidden or empty fields are skipped.

In Agents, **j/k** move through the sidebar in visual order, including section
headers and visible sub-agents. Folded rows are skipped; if only headers are
visible, entering from Spaces selects the first header. Press **Enter** on a
header to open or close its section.
On an agent, **Enter** takes you to its pane or peeks at an undocked helper.
The preview shows the mode below the terminal. **Escape** closes the preview
in Whistle mode. In TYPE it goes to the program, so use the close button instead.
**Shift+A** then **r** gives the outlined agent a sidebar name, without changing
its pane, tab or Pi session name. A blank name restores the automatic label.
**x** (or **Shift+A** then **x**) asks before closing the outlined agent, even
when idle. Confirming ends its entire tree, including sub-agents with their
own panes or tabs. **Esc** cancels. Neither action runs on a
section header or outside Agents. The compact rail only navigates the cells it shows;
expand it to navigate section headers and nested rows.

From Normal, press **r** to enter **Resize**. Resize stays on the original
pane, utility or sidebar. Changing or closing the target ends Resize.
In Panes, **h/j/k/l** move the nearest split divider left/down/up/right.
From Spaces or Agents, **h/l** narrow or widen the sidebar.

Select any utility frame and press **r**. Its outline turns amber.
Use **h** to widen the utility and **l** to narrow it. When it sits
[below the terminal](images/browser/stacked-utility.png), **k** makes it taller and **j** makes it shorter.
You can also drag the divider. The side-by-side width is saved separately
from the temporary stacked height. Inside PRs, **r** opens Review, so
return to the frame with **Esc** before resizing.

Press **Ctrl+Space** to return to Normal. **Esc** stays in Resize. In TYPE,
**r** types normally. The default step is 24 px. An `r` mapping to
`whistle.resize:16` in `whistle.json` would use 16 px instead.

The app supplies **Ctrl+Space** on `main` without rewriting `keys.json`.
When that key is already assigned, **Ctrl+Shift+Space** is the fallback.
Existing personal assignments take precedence, including chords that start
with **Ctrl+Z** or **Ctrl+Shift+Z**. To change the entry shortcut, set
`desktop.whistle` in [the client file](#change-client-shortcuts).
Explicit mode commands, disabling Whistle, and the behavior of opt-in Whistle
copies are unchanged.

Whistle uses no network and can run `hc` to pass keys through when it is off
or inert. It reads `whistle.json` and keeps your settings there. The bar draws
the mode and the corner displays hints when the bar is hidden.

### Scheduled Briefs

Each successful scheduled task, including **Run now**, can leave one Brief.
The same Markdown file supplies the Desktop view and the next run's comparison.
Ordinary sessions and PR triggers skip this step. Herdr never converts past
terminal output into reports.

1. Install Git and either Node.js 22+ or Bun on the Desktop PATH.
2. Clone your private Git repository as `agent-artifacts` beside the
   `herdr-app` checkout. The development launcher uses this sibling.
   Installed Desktop looks beside the local `herdr-app` folder saved in
   `spaces.json`. With no such Space it uses `~/agent-artifacts`.
3. If you have more than one such Space or store your reports elsewhere,
   set `HERDR_ARTIFACTS_DIR` to an absolute path ending in `agent-artifacts`
   before launching Desktop. It overrides both defaults.

The checkout must already exist and be writable. A missing checkout stops
the affected task before its agent starts. The task shows the expected path.
Restore the checkout and choose **Run now** to retry a manual run. A due
schedule retries after one minute. Herdr never clones, stages, commits,
pulls or pushes reports. Review the files before sharing them.

Open **Scheduled Tasks → a task → Artifacts** to see all its Briefs, including
those older than the ten recent runs. To browse across tasks, use
**Shift+U r**, enter the panel and choose **Load Briefs**. Use **j/k** to move,
**Enter** or **l** to read and **h** or **Esc** to go back. Use **Older Briefs**
and **Newer Briefs** to page through the archive. **Refresh** returns to the
newest page. Renaming a task preserves its history. Removing a task leaves its
files in the global archive.

Herdr adds the [Brief instructions](../defaults/mods/automation-runner/brief.mts)
to the task prompt. The agent must print the marked answer to standard output
and exit successfully. The Brief has a title and four sections. Lead with the
**Conclusion**, explain **What changed**, give **Evidence** and specify the
**Next check**. Use short, direct sentences. For technical text, follow
ASD-STE100 principles. Use consistent terms and give one action per step.
This is writing guidance. Herdr checks only the file structure.

Herdr supplies the task ID, run ID and start time. It saves the `scheduled/v1`
file under `scheduled/<task-id>/<UTC-start>--<run-id>.md` in the checkout.
Use UTF-8 and keep each file within 64 KiB. Evidence can be text or a small
pipe table. A numeric result can include a metric, value, unit and optional
target. Desktop compares it only with the referenced earlier Brief for the
same task, metric and unit. The change is the current value minus the
previous value. A rise from 60% to 72% shows as +12 percentage points.
Treat previous results as observations.
An incomplete answer leaves the task marked **Brief unavailable**. Open
**Output** for the reason. The archive skips invalid files without deleting them.

### Persistent selection outline

Before the first session opens, the empty main area takes the same outline as a pane.
On `main`, the selected terminal has a green outline in TYPE, matching Neovim's
Catppuccin Macchiato Insert color. In Normal (WHISTLE), the blue outline follows
the active field and its selection. Resize turns that outline amber, whether
resizing panes or the sidebar. In Visual Line, a bright purple border follows
the cursor and softer purple borders mark the rest of the selection. Skipping
the item under the cursor removes its fill but leaves the cursor visible.
The status bar uses the same mode color across the full width of the work area.

In Panes, **h/l** move between side-by-side panes. Press **t** to outline the
current tab, then **h/l** to move the outline between tabs. Press **p** from
Tabs, Spaces or Agents to return the outline to the selected pane without leaving
Normal. Use **i** to return to typing and restore the green pane outline.

Only the current field gets an outline; native selection backgrounds can still
show elsewhere. The sidebar rail uses the same item selection as the expanded
sidebar. A folded section can outline its header in place of its selected row.
With no selected item (for example, no agents), there's no outline in that
field; the Whistle bar still names it. A dialog dims the outline with the rest
of the layout.

The [main layout](../defaults/layouts/main.json) owns the outline
width and the shared mode colors. Changes apply after rebuilding and reopening
Herdr Desktop. The pane
outline recolors the existing border and the item outlines paint inside their
bounds, so switching fields or modes doesn't resize the layout or terminal grid.

To opt in a view, bundle [the field-outline helper](../defaults/shared/input/field-outline.ts)
with the mod and call `fieldOutline(fieldId, selectedItemKey)` once per render.
Pass the layout block ID Whistle publishes as its `field`, and get the selected
key from the view's own model. Decorate each candidate item using
`outline(element, itemKey, cornerRadius)`; only the matching key paints by default.
Pass a color as the fourth argument to outline other items in a range.
Supply the selected key to a folded header or its hidden item, never both. The
bundled views get their block IDs from the layout's `selectionField` prop; no
registry or change to Whistle is needed for additional views.
