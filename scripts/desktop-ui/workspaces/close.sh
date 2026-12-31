# shellcheck shell=bash
# Sourced by scripts/desktop-ui/run.sh.

# Native shortcuts take a different input path than Whistle's h/j/k/l. A
# stationary pointer must not keep targeting the previous row after either.
test_targets() {
  local left=$1 right=$2 first other second original left_term right_term
  first=$(app status | jq -er .space)
  original=$(app status | jq -er .tab)
  left_term=$(app ls | jq -er --arg p "$left" '.spaces[].tabs[].terminals[] | select(.pane==$p).terminal')
  right_term=$(app ls | jq -er --arg p "$right" '.spaces[].tabs[].terminals[] | select(.pane==$p).terminal')
  key ctrl+space p
  move 450 250
  key alt+l
  await selected "$right"
  # A split pane and its tab can share the same focused_pane. Compare the
  # visible scope before committing the one-pane close with a stationary pointer.
  key shift+x
  closed
  live "$left_term"
  live "$right_term"
  key t x
  opened confirm
  shot scope-tab
  key Escape
  closed
  key p v x
  opened confirm
  shot scope-visual-pane
  key Escape
  closed
  await whistle_pane "$right"
  live "$left_term"
  live "$right_term"
  key x
  opened confirm
  shot scope-pane
  key Return
  closed
  await selected "$left"
  await ended "$right_term"
  live "$left_term"

  second=$(action tab.new --name Two --argv '["bash","--norc"]' | jq -er .tab)
  await status ".tab == \"$second\""
  key t
  move 463 26
  await shared_state ".\"nix-whistle.tab-hover\" == \"$second\""
  key ctrl+1
  await status ".tab == \"$original\""
  key shift+t r
  opened prompt
  key ctrl+a
  text Chosen
  key Return
  closed
  app ls | jq -e --arg id "$original" 'any(.spaces[].tabs[]; .id == $id and .name == "Chosen")' >/dev/null

  other=$(action space.new --name Other --folder "$HOME" --argv '["bash","--norc"]' | jq -er .space)
  await status ".space == \"$other\""
  key s
  move 90 117
  await shared_state ".\"nix-whistle.space-hover\" == \"$first\""
  key alt+1 alt+2
  await status ".space == \"$other\""
  key x
  opened confirm
  key Return
  closed
  await status ".space == \"$first\""
  live "$left_term"

  # Optional custom shortcuts still work, but a failed lookup must leave the
  # outlined header in place, not silently retarget x to the active session.
  key shift+s n
  opened nix-space-create
  sleep .3
  text Empty
  key Return
  text "$HOME/empty"
  key ctrl+space shift+g Return
  closed
  key s g g
  await shared_state '."nix-whistle.project" | endswith("/empty")'
  key alt+9
  opened toast
  closed
  shared_state '."nix-whistle.project" | endswith("/empty")'
  key x
  status ".space == \"$first\" and .overlays == []"
  key alt+1
  await shared_state '."nix-whistle.project" == null'
  key x
  opened confirm
  key Escape
  closed
  live "$left_term"
}

test_close() {
  prompt() {
    key "$@"
    opened confirm
  }
  dismiss() {
    key "$1"
    closed
  }
  terminal() { app ls | jq -er --arg id "$1" '.spaces[].tabs[].terminals[] | select(.pane == $id) | .terminal'; }
  shell='["bash","--norc"]'
  home=$(action space.new --name Home --tab Home --folder "$HOME" --argv "$shell")
  home_id=$(jq -er .space <<< "$home")
  home_terminal=$(jq -er .terminal <<< "$home")
  await status ".space == \"$home_id\" and .focused_pane != null"
  await shared_state ".\"nix-whistle.spaces\" == [\"$home_id\"]"
  key ctrl+space
  for field in s t p; do
    prompt "$field" x
    shot "last-$field"
    dismiss Escape
    live "$home_terminal"
  done
  # A former global binding cannot dismiss the review or close the pane.
  prompt p x
  key ctrl+shift+w
  opened confirm
  dismiss Escape
  live "$home_terminal"

  # Non-last tabs used to close without asking, regardless of their contents.
  reporter='import time; print("\x1b]7501;state=working:app=fixture\x07",flush=True); time.sleep(300)'
  for kind in Shell Command Working Pair; do
    command=$shell
    if [[ $kind == Command ]]; then command='["sleep","300"]'; fi
    if [[ $kind == Working ]]; then command=$(jq -cn --arg python "$python" --arg c "$reporter" '[$python,"-uc",$c]'); fi
    created=$(action tab.new --name "$kind" --argv "$command")
    tab=$(jq -er .tab <<< "$created")
    await status ".tab == \"$tab\""
    if [[ $kind == Working ]]; then await status '.agent != null'; fi
    left=$(app status | jq -er .focused_pane)
    left_terminal=$(terminal "$left")
    if [[ $kind == Pair ]]; then
      right=$(action pane.split --direction right --argv '["sleep","300"]' | jq -er .pane)
      await selected "$right"
      right_terminal=$(terminal "$right")
    fi
    prompt t x
    shot "tab-$kind"
    live "$left_terminal"
    dismiss Escape
    status ".tab == \"$tab\""
    if [[ $kind != Pair ]]; then
      prompt p x # Only pane of a non-last tab.
      dismiss Return
      await ended "$left_terminal"
    fi
    live "$home_terminal"
  done

  # Hover an inactive pane without moving focus. Cancel, then use the action menu.
  key p
  await whistle_pane "$right"
  move 390 260
  prompt x
  shot hover-pane
  dismiss Escape
  selected "$right"
  live "$left_terminal"
  move 400 260
  prompt h l x
  shot keyboard-pane
  dismiss Escape
  selected "$right"
  move 405 260
  prompt shift+p x
  dismiss Return
  await ended "$left_terminal"
  selected "$right"
  live "$right_terminal"

  # A tab close cannot grow to cover a new pane while the question is open.
  prompt t x
  extra=$(action pane.split --direction right --argv "$shell" | jq -er .terminal)
  key Return
  await status '.overlays | index("confirm") == null'
  sleep .3
  shot changed-tab
  live "$extra"
  live "$right_terminal"
  closed

  home_tab=$(jq -er .tab <<< "$home")
  move 320 28
  await shared_state ".\"nix-whistle.tab-hover\" == \"$home_tab\""
  key h l
  await shared_state '."nix-whistle.tab-hover" == null'
  await status ".tab == \"$tab\""
  prompt shift+t x
  shot keyboard-tab
  dismiss Escape
  move 315 28
  await shared_state ".\"nix-whistle.tab-hover\" == \"$home_tab\""
  key shift+t r
  opened prompt
  key ctrl+a
  text Original
  dismiss Return
  app ls | jq -e --arg id "$home_tab" 'any(.spaces[].tabs[]; .id == $id and .name == "Original")' >/dev/null
  status ".tab == \"$tab\""
  move 310 28
  await shared_state ".\"nix-whistle.tab-hover\" == \"$home_tab\""
  prompt x
  shot hover-tab
  dismiss Return
  await ended "$home_terminal"
  status ".tab == \"$tab\""
  live "$right_terminal"
  live "$extra"

  other=$(action space.new --name Other --folder "$HOME" --argv "$shell")
  other_id=$(jq -er .space <<< "$other")
  await status ".space == \"$other_id\""
  key s
  await shared_state '.whistle.field == "spaces"'
  move 80 117
  await shared_state ".\"nix-whistle.space-hover\" == \"$home_id\""
  prompt x
  shot hover-session
  dismiss Return
  await ended "$right_terminal"
  await ended "$extra"
  status ".space == \"$other_id\""
  live "$(jq -er .terminal <<< "$other")"

  # 0.1.21: the tab strip now opens a menu for off-screen tabs. Its
  # arrow/Enter handling must still work under sticky Normal. The hidden
  # tabs are listed in tab order, starting with Other's original tab.
  local i overflow second_hidden last_tab
  for i in {1..7}; do
    overflow=$(action tab.new --name "Long overflow test tab number $i" --argv '["sleep","300"]')
    if (( i == 1 )); then second_hidden=$(jq -er .tab <<< "$overflow"); fi
  done
  last_tab=$(jq -er .tab <<< "$overflow")
  await status ".tab == \"$last_tab\""
  key t
  await shared_state '.whistle.field == "tabs"'
  sleep .3 # Let the strip measure and scroll its last tab into view.
  click 292 28 # Left count, after the 268px sidebar and 11px padding.
  opened sheet-tabs
  key Down
  status ".tab == \"$last_tab\" and .overlays == [\"sheet-tabs\"]"
  key Return
  closed
  await status ".tab == \"$second_hidden\""
  await shared_state '.whistle.mode == "whistle"'
}
