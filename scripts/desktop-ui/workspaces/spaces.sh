# shellcheck shell=bash
# Sourced by scripts/desktop-ui/run.sh.

# A fresh home has no launcher, tabs or terminals. Exercise the user path
# before any scripted space.new call, including an unavailable project folder.
# shellcheck disable=SC2088
test_first_session() {
  local pane tab other
  shot first-welcome
  key Escape
  closed
  await shared_state '."frame.welcomed" == "skipped"'
  shot empty-type
  key ctrl+space
  await shared_state '.whistle.mode == "whistle"'
  shot empty-whistle
  # With nothing to undo the outline is on Close; Enter must dismiss it.
  action app.history >/dev/null
  opened frame-history
  shot empty-history
  key Return
  closed
  key shift+s n
  opened nix-space-create
  sleep .3
  text Other
  key Return
  text '~/'
  key ctrl+space shift+g Return
  closed
  key shift+s n
  opened nix-space-create
  sleep .3
  text Sample
  key Return
  text '~/sample'
  # G reaches Create. 0 selects Cancel and $ selects Create again.
  key ctrl+space shift+g 0 '$' Return
  closed
  jq -e '.[1].name == "Sample" and .[1].startup == null and .[1].tabs == null' "$HERDR_APP_HOME/spaces.json" >/dev/null
  key s n
  opened nix-space-session
  sleep .3
  shot first-session
  key Return
  await status '.focused_pane == null and .overlays == ["toast"]'
  shot missing-folder
  closed
  # Retry must never pick the first Space or the active session's startup plan.
  shared_state ".\"nix-whistle.project\" == \"$HOME/sample\""
  key e
  opened nix-space-edit
  sleep .3
  key Escape Escape
  closed
  action space.new >/dev/null
  await status '.focused_pane != null'
  other=$(app status | jq -er .space)
  await shared_state '."nix-whistle.space-groups" | map(.sessions | length) == [1,0,0]'
  jq -e 'length == 2' "$HERDR_APP_HOME/spaces.json" >/dev/null
  key s shift+g k n
  opened nix-space-session
  sleep .3
  key Return
  await status '.overlays == ["toast"]'
  closed
  shared_state ".\"nix-whistle.project\" == \"$HOME/sample\""
  mkdir "$HOME/sample"
  key n
  opened nix-space-session
  sleep .3
  key Return
  closed
  await shared_state '."nix-whistle.space-groups" | map(.sessions | length) == [1,1,0]'
  app ls | jq -e --arg folder "$HOME/sample" 'any(.spaces[]; .active and .name == "Sample-1" and .folder == $folder and (.tabs | length) == 1)' >/dev/null
  await shared_state '."nix-whistle.project" == null'
  key s g g l h
  await shared_state '.whistle.field == "spaces" and ."nix-whistle.project" == null'
  pane=$(app status | jq -er .focused_pane)
  tab=$(app status | jq -er .tab)
  key p
  await whistle_pane "$pane"
  shot first-pane
  check_pixels outlines
  key t n
  await status ".tab != null and .tab != \"$tab\""
  pane=$(app status | jq -er .focused_pane)
  key p n
  await status ".focused_pane != null and .focused_pane != \"$pane\""
  app ls | jq -e 'any(.spaces[]; .active and (.tabs | map(.terminals | length)) == [1,2])' >/dev/null

  # Closing the only remaining session should outline its own saved header.
  action space.close --id "$other" --confirmed true >/dev/null
  await shared_state '."nix-whistle.space-groups" | map(.sessions | length) == [0,1,0]'
  key s x
  opened confirm
  key Return
  closed
  await status '.focused_pane == null'
  await shared_state ".\"nix-whistle.project\" == \"$HOME/sample\""

  # Don't imply a retry is harmless when the first startup command is already live.
  local failure
  failure=$(action space.new --name Partial --folder "$HOME/sample" --project "$HOME/sample" \
    --tabs '[{"panes":[[],["/no-such-desktop-test-program"]]},{"panes":[[]]}]' 2>&1 || true)
  [[ $failure == *'Session started'*'tab 1, pane 2'* ]]
  app ls | jq -e 'any(.spaces[]; .name == "Partial" and (.tabs | map(.terminals | length)) == [1])' >/dev/null

  # Review a batch that exceeds the popup viewport. The session in Sample
  # stays open even when G reaches the end of the expanded Other group.
  app check "$HERDR_APP_HOME/mods/confirm"
  app check "$HERDR_APP_HOME/mods/sheet-side"
  local name
  for name in Search Reports Metrics Sidebar History Billing Profiles Calendar Accounts Parser Toolbar Docs; do
    action space.new --name "$name" --folder "$HOME" --project "$HOME" --argv "$(argv "$name" 'Release review')" >/dev/null
  done
  await test -f "$HOME/Docs.input"
  await shared_state '."nix-whistle.space-groups" | map(.sessions | length) == [12,1,0]'
  key s g g
  await shared_state ".\"nix-whistle.project\" == \"$HOME\""
  await shared_state '(.whistle.spaceHint // "") | contains("v G x")'
  key question
  opened help
  shot saved-header-guide
  key Escape
  closed
  key Tab
  await shared_state '(.whistle.spaceHint // "") | (contains("expand") and (contains("v G x") | not))'
  key v
  shared_state '.whistle.visual == null'
  key Tab
  await shared_state '(.whistle.spaceHint // "") | contains("v G x")'
  key v shift+g
  await shared_state '.whistle.visual | .cursor == 11 and (.rows | length) == 12'
  shot saved-visual
  # Skip Toolbar and extend back to Docs. The review should still end with
  # Docs, and cancelling must leave all twelve sessions available.
  key k space j
  await shared_state '.whistle.visual | .cursor == 11 and .skipped == [.rows[10]]'
  shot saved-skip
  key x
  opened confirm
  # Check the violet review cursor in the first and last drawn row.
  # shellcheck disable=SC2329
  batch_cursor() {
    shot "$1"
    magick "$evidence/$1.png" -crop "60x12+530+$2" -depth 8 -format '%c' histogram:info: |
      grep -i '#494d64' >/dev/null
  }
  await batch_cursor batch-review 334
  key j k Next Next Next
  await batch_cursor batch-last 443
  key h Return
  closed
  shared_state '."nix-whistle.space-groups" | map(.sessions | length) == [12,1,0]'
  key v shift+g x
  opened confirm
  key Return
  closed
  await shared_state '."nix-whistle.space-groups" | map(.sessions | length) == [0,1,0]'
  app ls | jq -e '[.spaces[].name] == ["Partial"]' >/dev/null
  jq -e 'map(.name) == ["Other", "Sample"]' "$HERDR_APP_HOME/spaces.json" >/dev/null
  [[ ! -s $HOME/Docs.input ]]
}

prepare_spaces() {
  mkdir -p "$HOME"/{dotfiles,website,notes}
  git init -q -b main "$HOME/website"
  git -C "$HOME/website" -c user.name=Test -c user.email=test@example.org commit -q --allow-empty -m init
  # Only the Pi fixture is a stand-in. Verify Neovim gets the literal dot
  # and run it without user config in the terminal's actual working folder.
  # The first pane must see completed checkout setup, not race it. Use a
  # private stand-in for direnv, never an actual approval or a user hook.
  # shellcheck disable=SC2016 # The fixture checks its own argv.
  printf '#!%s\n[[ $1 == allow && -f .git ]] || exit 98\npwd >> %q\n' "$BASH" "$HOME/allow.cwd" > "$TMPDIR/bin/direnv"
  printf '#!%s\n[[ -f setup.done ]] || exit 99\npwd > %q\necho "Pi · test terminal"\nexec bash --norc\n' "$BASH" "$HOME/pi.cwd" > "$TMPDIR/bin/pi"
  # shellcheck disable=SC2016
  printf '#!%s\n[[ $HOME == %q && $# == 1 && $1 == . ]] || exit 98\npwd > %q\nexec %q --clean "$@"\n' \
    "$BASH" "$HOME" "$HOME/nvim.cwd" "$(command -v nvim)" > "$TMPDIR/bin/nvim"
  chmod +x "$TMPDIR/bin/"{pi,nvim,direnv}
  git -C "$HOME/website" branch page-1
  jq -n --arg bin "$TMPDIR/bin" '[{"name":"Dotfiles","folder":"~/dotfiles","startup":"agent+nvim"},
    {"name":"Website","folder":"~/website","sessionPrefix":"page","worktree":true,"base":"main",
     "beforeSession":($bin+"/direnv allow\ntouch setup.done"),
     "tabs":[{"name":"Code","panes":[[($bin+"/pi")],[($bin+"/nvim"),"."]]},{"name":"Shell","split":"down","panes":[[],[]]}]}]' > "$HOME/spaces.json"
  ln -s "$HOME/spaces.json" "$HERDR_APP_HOME/spaces.json"
}

# Predicates are called indirectly by await.
# shellcheck disable=SC2329
test_spaces() {
  local name checkout native
  # The first header fills the empty state, but it isn't the target after a
  # native session opens outside every saved Space. Edit must rename the row.
  await shared_state '(."nix-whistle.project" // "") | endswith("/dotfiles")'
  action space.new >/dev/null
  await status '.focused_pane != null'
  native=$(app status | jq -er .space)
  await shared_state '."nix-whistle.space-groups" | map(.sessions | length) == [0,0,1]'
  key ctrl+space s e
  opened nix-space-edit
  sleep .3
  key ctrl+a
  text Native
  key Return
  closed
  app ls | jq -e --arg id "$native" 'any(.spaces[]; .active and .id == $id and .name == "Native")' >/dev/null
  key p i
  action space.close --id "$native" --confirmed true >/dev/null
  await status '.focused_pane == null'
  for name in 'Update dependencies' 'Review navigation'; do
    action space.new --name "$name" --folder "$HOME/dotfiles" --argv '["bash","--norc"]' >/dev/null
  done
  await shared_state '."nix-whistle.space-groups" | map(.sessions | length) == [2,0,0]'
  # Reopen with two existing sessions. Starting on a row (not its header)
  # must paint both rows, not just increment the count in the mode bar.
  exec {input_fd}>&-
  wait "$driver_pid"
  stop_desktop
  start_desktop
  start_input
  await shared_state '."nix-whistle.space-groups" | map(.sessions | length) == [2,0,0]'
  key ctrl+space s g g j j
  await shared_state '."nix-whistle.project" == null'
  key v k
  await shared_state '.whistle.visual | .kind == "session" and .anchor == 1 and .cursor == 0'
  # Sample the clear right side of each session row in the fixed-size fixture.
  # shellcheck disable=SC2329
  session_highlights() {
    shot existing-sessions
    [[ $(magick "$evidence/existing-sessions.png" -format '%[hex:p{235,118}] %[hex:p{235,148}]' info:) == '494D64FF 494D64FF' ]]
  }
  await session_highlights
  key Escape shift+s n
  opened nix-space-create
  sleep .3
  text Notes
  key Return
  # Have Desktop expand the path, not the test shell.
  # shellcheck disable=SC2088
  text '~/notes'
  sleep .2
  shot create-space
  # No wrap above Name. Traverse the visible rows to Create, then Cancel and back.
  key ctrl+space k k l j j j j j j j h h l l Return
  closed
  test -L "$HERDR_APP_HOME/spaces.json"
  jq -e '.[2].name == "Notes" and .[2].folder == "~/notes"' "$HOME/spaces.json"
  await shared_state '."nix-whistle.space-groups" | map(.sessions | length) == [2,0,0,0]'
  key s k
  await shared_state '(."nix-whistle.project" // "") | endswith("/website")'
  key x j
  await shared_state '(."nix-whistle.project" // "") | endswith("/notes")'
  status '.overlays == []'
  shot project-spaces
  key n
  opened nix-space-session
  sleep .3
  shot new-session
  key Return
  closed
  await shared_state '."nix-whistle.space-groups" | map(.sessions | length) == [2,0,1,0]'
  app ls | jq -e 'any(.spaces[]; .active and .name == "Notes-1")' >/dev/null
  shot sessions

  # Fold the first and last Spaces around an empty one. The native sessions
  # stay live, even when the sidebar shows only headers.
  groups=$(jq -c '."nix-whistle.space-groups"' "$HERDR_APP_HOME/shared.json")
  first=$(jq -r '.[0].sessions[0]' <<< "$groups")
  last=$(jq -r '.[2].sessions[0]' <<< "$groups")
  space_header() {
    shared_state ".whistle.field == \"spaces\" and .\"nix-whistle.project\" == \"$HOME/$1\""
  }
  visible_sessions() {
    jq -e --argjson groups "$groups" --argjson indices "$1" '
      (."nix-whistle.space-groups" | map(.sessions)) == ($groups | map(.sessions)) and
      ."nix-whistle.spaces" == [$groups[$indices[]].sessions[]]' "$HERDR_APP_HOME/shared.json" >/dev/null
  }
  terminals=$(app ls | jq -er '[.spaces[].tabs[].terminals[].terminal] | select(length == 3) | .[]')
  key s g g
  click 23 89 # left-hand disclosure, without activating a child
  await space_header dotfiles
  await visible_sessions '[2]'
  key j
  await space_header website
  key j Tab
  await space_header notes
  await visible_sessions '[]'
  status ".space == \"$last\" and .errors == []"
  while read -r terminal; do
    live "$terminal"
  done <<< "$terminals"
  shot folded-spaces
  key g g
  await space_header dotfiles
  key Return
  await status ".space == \"$first\""
  await shared_state '.whistle.field == "main"'
  key s
  await space_header dotfiles
  await visible_sessions '[]'
  key shift+g k
  await space_header notes
  key k
  await space_header website
  key k
  await space_header dotfiles
  key shift+Tab
  await visible_sessions '[0]'
  await space_header dotfiles
  key --delay 0 shift+Tab Tab j
  await space_header website
  await visible_sessions '[]'
  key --delay 0 k shift+Tab j
  await visible_sessions '[0]'
  await status ".space == \"$first\""
  await shared_state '."nix-whistle.project" == null'
  key Tab shift+g k
  await space_header notes
  await visible_sessions '[0]'
  key Tab
  await visible_sessions '[0,2]'
  await space_header notes
  key shift+g k
  await status ".space == \"$last\" and .errors == []"
  await shared_state '."nix-whistle.project" == null'
  shot expanded-spaces

  # Real pointer moves, not clicks: Notes-1 stays active while editing other rows.
  hover_row() {
    move 90 "$1"
    await shared_state ".\"nix-whistle.space-hover\" == \"$2\""
  }
  edit_name() {
    key "$1"
    opened nix-space-edit
    sleep .3 # Let the dialog focus its name input.
    shot "$2"
    key ctrl+a
    text "$3"
  }
  session_named() {
    app ls | jq -e --arg id "$1" --arg name "$2" 'any(.spaces[]; .id == $id and .name == $name)' >/dev/null
  }
  hover_row 90 "$HOME/dotfiles"
  key x
  await shared_state '."nix-whistle.space-hover" == null'
  status ".space == \"$last\" and .overlays == []"
  hover_row 117 "$first"
  key n
  opened nix-space-session
  sleep .3
  shot hover-new-session
  key Escape Escape
  closed
  hover_row 175 "$HOME/website"
  key shift+s x
  opened nix-space-remove
  sleep .3
  shot hover-remove-space
  key Escape
  closed
  hover_row 90 "$HOME/dotfiles"
  edit_name shift+e edit-hover-space Config
  # Open with starts on its last choice. Neither the list nor the form wraps.
  key Escape j j j j i l Return j Return j j j j h l Return
  await status ".overlays == [] and .space == \"$last\" and .errors == []"
  jq -e 'map(.name) == ["Config","Website","Notes"] and .[0].startup == "agent+nvim"' "$HOME/spaces.json"
  hover_row 117 "$first"
  edit_name e edit-hover-session Dependencies
  key Return
  await status ".overlays == [] and .space == \"$last\" and .errors == []"
  await session_named "$first" Dependencies
  session_named "$last" Notes-1
  cp "$HOME/spaces.json" "$TMPDIR/before-cancel.json"
  hover_row 175 "$HOME/website"
  edit_name e cancel-hover-space Discard
  click 790 610 # Cancel at zoom 1
  await status ".overlays == [] and .space == \"$last\" and .errors == []"
  cmp "$TMPDIR/before-cancel.json" "$HOME/spaces.json"
  # Wait for the exposed sidebar to paint before sending the only motion event.
  shot after-pointer-cancel

  # Keyboard navigation wins even if the pointer stays over another row.
  hover_row 90 "$HOME/dotfiles"
  key k
  await space_header notes
  edit_name e edit-keyboard-space Notebook
  key ctrl+space shift+Tab h l Return
  closed
  jq -e 'map(.name) == ["Config","Website","Notebook"]' "$HOME/spaces.json"
  key j
  await shared_state '."nix-whistle.project" == null'
  hover_row 117 "$first"
  move 500 350
  await shared_state '."nix-whistle.space-hover" == null'
  edit_name shift+e edit-keyboard-session Discard
  key Escape Escape
  closed
  session_named "$last" Notes-1
  session_named "$first" Dependencies
  key s x
  opened confirm
  key Return
  await shared_state '."nix-whistle.space-groups" | map(.sessions | length) == [2,0,0,0]'
  key s j
  await shared_state '(."nix-whistle.project" // "") | endswith("/website")'
  key n
  opened nix-space-session
  # page-1 already exists. Confirm only after the actual plan is visible.
  await session_plan_visible new-worktree
  key Return
  closed
  await shared_state '."nix-whistle.space-groups" | map(.sessions | length) == [2,1,0,0]'
  git -C "$HOME/website" worktree list --porcelain | grep -Fx 'branch refs/heads/page-2'
  layout_ready() {
    app ls | jq -e 'any(.spaces[]; .active and (.tabs | map(.name) == ["Code","Shell"]) and
      (.tabs | map(.terminals | length) == [2,2]))' >/dev/null
  }
  await layout_ready
  await test -s "$HOME/pi.cwd"
  await test -s "$HOME/nvim.cwd"
  cmp "$HOME/pi.cwd" "$HOME/nvim.cwd"
  cmp "$HOME/pi.cwd" "$HOME/allow.cwd"
  [[ ! -e $HOME/website/setup.done ]]
  checkout=$(realpath -e "$(<"$HOME/pi.cwd")")
  [[ $checkout == "$HOME/"* && $checkout != "$HOME/website" ]]
  test "$(git -C "$checkout" branch --show-current)" = page-2
  worktree_session=$(app status | jq -er .space)
  await session_named "$worktree_session" page-2
  terminals=$(app ls | jq -er '[.spaces[] | select(.active) | .tabs[].terminals[].terminal] | select(length == 4) | .[]')
  while read -r terminal; do live "$terminal"; done <<< "$terminals"
  shot worktree-session
  cp "$HOME/spaces.json" "$TMPDIR/before-rename.json"
  key s
  edit_name e edit-worktree-session Landing
  key Return
  closed
  await session_named "$worktree_session" Landing
  test "$(git -C "$checkout" branch --show-current)" = page-2
  cmp "$TMPDIR/before-rename.json" "$HOME/spaces.json"
  key s k k k k
  await shared_state '(."nix-whistle.project" // "") | endswith("/dotfiles")'
  key shift+s e
  opened nix-space-edit
  sleep .3
  shot edit-startup
  key Escape Escape
  closed
  key s j
  await shared_state '."nix-whistle.project" == null'

  key s shift+g Tab n
  opened nix-space-session
  key ctrl+a
  text Scratch
  shot new-standalone
  key Return
  closed
  await shared_state '."nix-whistle.space-groups" | map(.sessions | length) == [2,1,0,1] and
    .[-1].name == "Standalone" and .[-1].path == null and (.[-1].folded | not)'
  scratch_id=$(jq -er '."nix-whistle.space-groups"[-1].sessions[0]' "$HERDR_APP_HOME/shared.json")
  await status ".space == \"$scratch_id\""
  key s k
  await shared_state '."nix-whistle.project" == "@standalone"'
  key k
  await shared_state '(."nix-whistle.project" // "") | endswith("/notes")'
  key j j
  await shared_state '."nix-whistle.project" == null and .whistle.mode == "whistle" and .whistle.field == "spaces"'
  status ".space == \"$scratch_id\" and .errors == []"
  shot minimal-sessions

  # A disappeared target must never turn into a rename of the active session.
  hover_row 117 "$first"
  edit_name e edit-removed-session Discard
  action space.close --id "$first" --confirmed true >/dev/null
  await shared_state ".\"nix-whistle.spaces\" | index(\"$first\") == null"
  key Return
  sleep .3
  status '.overlays == ["nix-space-edit"] and .errors == []'
  shot removed-session
  key Escape
  closed
  session_named "$scratch_id" Scratch

  # Enter on a header opens its first child. A new session must take the
  # outline instead, even when its Space was folded and Git is still loading.
  key s g g j j j
  await status ".space == \"$worktree_session\""
  key k Tab
  await shared_state '."nix-whistle.space-groups"[1].folded'
  key n
  opened nix-space-session
  await session_plan_visible second-worktree
  key Return
  await status ".overlays == [] and .space != null and .space != \"$worktree_session\""
  key Return
  local second_pane
  second_pane=$(app ls | jq -er '.spaces[] | select(.name == "page-3") | .tabs[0].terminals[0].pane')
  await whistle_pane "$second_pane"
  await shared_state '."nix-whistle.project" == null and
    (."nix-whistle.space-groups"[1] | .folded == false and (.sessions | length) == 2)'
  shot second-worktree-focused
}
