# shellcheck shell=bash
# Sourced by scripts/desktop-ui/run.sh.

# Predicates are called indirectly by await.
# shellcheck disable=SC2329
test_keyboard() {
  local left=$1 right=$2
  key --delay 0 ctrl+space l q Return ctrl+space shift+i ctrl+Right
  await whistle_pane "$right"
  key y
  await shared_state '.whistle.mode == "whistle" and .whistle.field == "spaces"'
  key alt+comma ctrl+shift+t
  closed
  app ls | jq -e '[.spaces[].tabs[]] | length == 1' >/dev/null
  shared_state '.whistle.mode == "whistle" and .whistle.field == "spaces"'
  click 400 400 q
  await whistle_pane "$left"

  # Every action menu uses r for a rename prompt, without leaving Normal.
  rename_prompt() {
    await status '.overlays | index("prompt") != null'
    key ctrl+a
    text "$1"
    key Return
    closed
  }
  key shift+p r
  rename_prompt 'Renamed pane'
  await whistle_pane "$left"
  key s shift+s r
  rename_prompt 'Renamed space'
  app ls | jq -e 'any(.spaces[]; .active and .name == "Renamed space")' >/dev/null
  await shared_state '.whistle.mode == "whistle" and .whistle.field == "spaces"'
  key p
  await whistle_pane "$left"

  # Plain i belongs to the tab rename prompt until it closes.
  key --delay 0 shift+t r
  await status '.overlays | index("prompt") != null'
  key ctrl+a
  key --delay 0 k i u Return
  closed
  app ls | jq -e '[.spaces[].tabs[].name] | index("kiu") != null' >/dev/null
  restored_tab() { app ls | jq -e 'any(.spaces[].tabs[]; .name == "Synthetic split")' >/dev/null; }
  # Whistle owns both shortcuts, even with a personal keys.json.
  key ctrl+z
  closed
  await restored_tab
  key shift+t r
  rename_prompt 'Undo via list'
  key ctrl+shift+z
  opened frame-history
  key l
  shot history-closed
  key h
  shot history-actions
  key Return
  closed
  await restored_tab
  await whistle_pane "$left"
  key --delay 0 l q
  await whistle_pane "$right"

  key --delay 0 colon i Escape h q
  await whistle_pane "$left"
  [[ ! -s $HOME/left.input && ! -s $HOME/right.input ]]

  columns() { tail -1 "$HOME/$1.grid" | awk '{print $1}'; }
  narrower() { [[ $(columns left) -lt $1 ]]; }
  wider() { [[ $(columns left) -gt $1 ]]; }
  same_width() { [[ $(columns left) -eq $1 ]]; }
  with_resize() { shared_state ".whistle.mode == \"whistle\" and .whistle.resize == \"$1\""; }
  normal() { shared_state '.whistle.mode == "whistle" and .whistle.resize == null'; }
  before=$(columns left)
  key r
  await with_resize pane
  key h
  await narrower "$before"
  first=$(columns left)
  key h
  await narrower "$first"
  key --delay 100 l l
  await same_width "$before"
  key Escape shift+i
  with_resize pane
  whistle_pane "$left"
  key i
  await shared_state '.whistle.mode == "type" and .whistle.resize == null'
  [[ ! -s $HOME/left.input ]]
  key ctrl+space
  await normal
  key l
  await whistle_pane "$right"
  key r
  await with_resize pane
  action pane.focus --pane "$left" >/dev/null
  await whistle_pane "$left"
  await normal # Resize must not silently follow a changed native selection.
  same_width "$before"
  key s r
  await with_resize sidebar
  key h
  await wider "$before"
  key l
  await same_width "$before"
  key ctrl+space
  await normal
  shared_state '.whistle.field == "spaces"'
  key p
  await whistle_pane "$left"
  [[ ! -s $HOME/left.input && ! -s $HOME/right.input ]]

  # Client shortcuts can change both menu strokes, move between panes,
  # resize or leave Whistle. None of those strokes should reach either PTY.
  local bindings="$HERDR_APP_HOME/keybindings.json"
  cat >"$bindings" <<'JSON'
{
  "movement": { "right": ["d"], "type": ["w"] },
  "normal": { "menu-utilities": ["Y"], "menu-tabs": ["B"], "resize": ["b"] },
  "tabs": { "rename": ["e"] },
  "utilities": { "prs": ["q"] },
  "resize": { "left": [","], "right": ["."] }
}
JSON
  await shared_state '.whistle.utilityShortcuts.prs == "Y q"'
  key shift+b e
  opened prompt
  key Escape
  closed
  key b
  await with_resize pane
  key comma
  await narrower "$before"
  key period
  await same_width "$before"
  key ctrl+space d
  await whistle_pane "$right"
  key h i
  await whistle_pane "$left"
  key w
  await shared_state '.whistle.mode == "type"'
  key ctrl+space
  await whistle_pane "$left"
  # Desktop bindings are installed before mod dispatch. Trigger a native
  # action from the managed file, then reject a conflicting edit in place.
  printf '%s\n' '{"desktop":{"whistle":["ctrl-g"],"history":["ctrl-shift-y"]},"terminal":{"search":["f4"]}}' >"$bindings"
  await shared_state '.whistle.desktop | .entry == "Ctrl+G" and .history == "Ctrl+Shift+Y" and .search == "F4"'
  key ctrl+shift+y
  opened frame-history
  key Escape
  closed
  printf '%s\n' '{"desktop":{"whistle":["ctrl-z"]}}' >"$bindings"
  await test -s "$HERDR_APP_HOME/keys.error"
  grep -q 'desktop.whistle' "$HERDR_APP_HOME/keys.error"
  key i
  await shared_state '.whistle.mode == "type"'
  key ctrl+g
  # The expected config error is still present in app status until repaired.
  await shared_state ".whistle | .mode == \"whistle\" and .onTerminal and .pane == \"$left\""
  printf '%s\n' '{}' >"$bindings"
  await shared_state '.whistle.desktop.entry == "Ctrl+Space"'
  await whistle_pane "$left"
  [[ ! -s $HERDR_APP_HOME/keys.error ]]
  await shared_state '.whistle.utilityShortcuts.prs == "U p"'
  [[ ! -s $HOME/left.input && ! -s $HOME/right.input ]]

  # A mutable dotfile can change without replacing the link in app home.
  # TOML wins over JSON until removed, including during an incomplete edit.
  local toml="$TMPDIR/dotfiles/keybindings.toml"
  mkdir -p "$TMPDIR/dotfiles"
  cat >"$toml" <<'TOML'
# Personal shortcuts
[desktop]
whistle = ["ctrl-g"]
[actions]
guide = ["Q"]
[movement]
type = ["w"]
[dialog]
cancel = ["f5"]
TOML
  ln -s "$toml" "$HERDR_APP_HOME/keybindings.toml"
  await shared_state '.whistle | .shortcutLabel == "Q" and .desktop.entry == "Ctrl+G" and .desktop.dialog.cancel == ["f5"]'
  # A shifted exit key must stay in Whistle, even when Caps Lock makes
  # its typed character lowercase. Do not send the next key to a shell.
  key Caps_Lock shift+w Caps_Lock shift+q
  opened help
  # Hundreds of shortcuts. Follow the focus outline all the way down
  # and back, then check the exact config path on the private clipboard.
  guide_selection() {
    shot "$1"
    python3 - "$evidence/$1.png" "$root/outline-colors.json" "$2" "$3" <<'PYTHON'
import json, subprocess, sys
from pathlib import Path
color = bytes.fromhex(json.loads(Path(sys.argv[2]).read_text())["whistle"].removeprefix("#"))
rgb = subprocess.check_output(["magick", sys.argv[1], "-depth", "8", "rgb:-"])
edges = [y for y in range(int(sys.argv[3]), int(sys.argv[4])) if color * 400 in rgb[(1280*y+340)*3:(1280*y+940)*3]]
sys.exit(not edges or edges[-1] - edges[0] < 25)
PYTHON
  }
  await guide_selection toml-guide 235 315
  key shift+g
  await guide_selection guide-end 580 665
  key g g
  await guide_selection guide-start 235 315
  click 801 150
  shot guide-copy
  input clipboard "$HERDR_APP_HOME/keybindings.toml"
  key F5
  closed
  # Desktop kept its old Ctrl+G after rejecting a misspelled terminal
  # action. Whistle cannot use that same key to leave Normal.
  cat >"$toml" <<'TOML'
[terminal]
find = ["f2"]
[movement]
type = ["secondary-g"]
[actions]
guide = ["B"]
TOML
  await shared_state '."whistle.config".problems | any(.detail | contains("active Desktop"))'
  grep -q 'terminal.find' "$HERDR_APP_HOME/keys.error"
  await shared_state '.whistle | .shortcutLabel == "Q" and .welcome.type == "w" and .desktop.entry == "Ctrl+G"'
  key w
  await shared_state '.whistle.mode == "type"'
  key ctrl+g
  await shared_state '.whistle.mode == "whistle"'
  # Reverse the roles. Desktop has applied the new Ctrl+G entry but
  # Whistle rejects review.next and needs a free way back to TYPE.
  printf '%s\n' '[actions]' 'guide = ["Q"]' '[movement]' 'type = ["ctrl-g"]' >"$toml"
  await shared_state '.whistle | .welcome.type == "Ctrl+G" and .desktop.entry == "Ctrl+Space"'
  cat >"$toml" <<'TOML'
[desktop]
whistle = ["ctrl-g"]
[review]
next = ["f2"]
[movement]
type = ["w"]
[actions]
guide = ["B"]
TOML
  await shared_state '."whistle.config".problems | any(.detail | contains("Use w for TYPE"))'
  await shared_state '.whistle | .shortcutLabel == "Q" and .welcome.type == "w" and .desktop.entry == "Ctrl+G"'
  key w
  await shared_state '.whistle.mode == "type"'
  key ctrl+g
  await shared_state '.whistle.mode == "whistle"'
  [[ ! -s $HOME/left.input && ! -s $HOME/right.input ]]
  # The last good guide owns i. A malformed edit takes Ctrl+G for
  # Desktop and asks for h, already assigned to movement. There is no
  # safe keyboard substitute. The terminal must offer a deliberate exit.
  printf '%s\n' '[actions]' 'guide = ["i"]' '[movement]' 'type = ["ctrl-g"]' >"$toml"
  await shared_state '.whistle | .welcome.type == "Ctrl+G" and .desktop.entry == "Ctrl+Space" and .shortcutLabel == "i"'
  printf '%s\n' '[desktop]' 'whistle = ["ctrl-g"]' '[movement]' 'type = ["h"]' >"$toml"
  await shared_state '."whistle.config".problems | any(.detail | contains("Resume typing"))'
  await shared_state '.whistle | .mode == "whistle" and .welcome.type == "" and .desktop.entry == "Ctrl+G"'
  # Wait for the contrasting button background before sending a click.
  recovery_drawn() {
    shot typing-recovery
    python3 - "$evidence/typing-recovery.png" <<'PYTHON'
import subprocess, sys
rgb = subprocess.check_output(["magick", sys.argv[1], "-crop", "90x20+346+779", "-depth", "8", "rgb:-"])
sys.exit(sum(rgb[i:i+3] in (b"\x00"*3, b"\xff"*3) for i in range(0, len(rgb), 3)) < 800)
PYTHON
  }
  await recovery_drawn
  click 396 789
  await shared_state '.whistle.mode == "type"'
  key ctrl+g
  await shared_state '.whistle.mode == "whistle"'
  [[ ! -s $HOME/left.input && ! -s $HOME/right.input ]]
  # Repair the edit before trying a direct collision and a syntax error.
  printf '%s\n' '[desktop]' 'whistle = ["ctrl-g"]' '[movement]' 'type = ["w"]' '[actions]' 'guide = ["Q"]' >"$toml"
  await shared_state '."whistle.config".problems | all(.source != "keybindings.toml")'
  # A new entry key must not also take over the only way back to TYPE.
  # Reject both parts of the edit, including an equivalent modifier alias.
  cat >"$toml" <<'TOML'
[desktop]
whistle = ["ctrl-b"]
[movement]
type = ["secondary-b"]
[actions]
guide = ["Z"]
TOML
  await test -s "$HERDR_APP_HOME/keys.error"
  grep -q 'desktop.whistle.*movement.type' "$HERDR_APP_HOME/keys.error"
  await shared_state '."whistle.config".problems | any(.source == "keybindings.toml" and (.detail | contains("movement.type")))'
  key w
  await shared_state '.whistle.mode == "type"'
  key ctrl+g
  await shared_state '.whistle | .mode == "whistle" and .shortcutLabel == "Q" and .welcome.type == "w" and .desktop.entry == "Ctrl+G"'
  # The personal y shortcut installed by this fixture already focuses Spaces.
  # The terminal search binding is also active with Whistle on a terminal.
  printf '%s\n' '[movement]' 'type = ["y"]' >"$toml"
  await shared_state '."whistle.config".problems | any(.detail | contains("keys.json"))'
  grep -q 'keys.json.*movement.type' "$HERDR_APP_HOME/keys.error"
  printf '%s\n' '[movement]' 'type = ["f6"]' '[terminal]' 'search = ["f6"]' >"$toml"
  await shared_state '."whistle.config".problems | any(.detail | contains("terminal.search"))'
  grep -q 'terminal.search.*movement.type' "$HERDR_APP_HOME/keys.error"
  printf '%s\n' '[actions]' 'guide = [' >"$toml"
  await test -s "$HERDR_APP_HOME/keys.error"
  await shared_state '."whistle.config".problems | any(.source == "keybindings.toml" and (.detail | contains("invalid TOML")))'
  key w
  await shared_state '.whistle.mode == "type"'
  key ctrl+g
  await shared_state '.whistle | .mode == "whistle" and .shortcutLabel == "Q"'
  printf '%s\n' '[actions]' 'guide = ["f1"]' >"$toml.new"
  mv -f "$toml.new" "$toml"
  await shared_state '.whistle | .shortcutLabel == "F1" and .desktop.entry == "Ctrl+Space"'
  await whistle_pane "$left"
  [[ ! -s $HERDR_APP_HOME/keys.error ]]
  key F1
  opened help
  key Escape
  closed
  unlink "$HERDR_APP_HOME/keybindings.toml"
  await shared_state '.whistle.shortcutLabel == "?"'
  [[ ! -s $HOME/left.input && ! -s $HOME/right.input ]]

  # Scripted sends remain deliberate. Only the key *after* i is delivered
  # physically, and it goes to the pane selected by the immediately prior l.
  action terminal.send_key --keys z >/dev/null
  await test -s "$HOME/left.input"
  key --delay 0 l i q
  await shared_state '.whistle.mode == "type"'
  await test -s "$HOME/right.input"
  cmp <(printf z) "$HOME/left.input"
  cmp <(printf q) "$HOME/right.input"

  original_tab=$(app status | jq -er .tab)
  tabs_field='.whistle | .mode == "whistle" and .field == "tabs" and .onTerminal == false'
  # In TYPE, Ctrl+Shift+Z must not open history or Ctrl+Shift+T change tabs.
  # Ctrl+Z and Ctrl+T still reach the selected PTY.
  key --delay 0 e shift+e r n x p ctrl+z ctrl+shift+z ctrl+shift+t ctrl+t ctrl+space t
  await shared_state "$tabs_field"
  typed_bytes() { cmp -s <(printf 'qeErnxp\x1a\x14') "$HOME/right.input"; }
  await typed_bytes
  status ".tab == \"$original_tab\""
  key n
  await status ".tab != null and .tab != \"$original_tab\" and .focused_pane != null and .errors == []"
  new_tab=$(app status | jq -er .tab)
  shared_state "$tabs_field"
  key n
  await status ".tab != null and .tab != \"$new_tab\" and .focused_pane != null"
  disposable_tab=$(app status | jq -er .tab)
  # Check the cursor and secondary borders inside the field, not the mode bar.
  visual_borders() {
    shot "$1"
    magick "$evidence/$1.png" -crop "$2" -depth 8 -format '%c' histogram:info: |
      awk '/#C6A0F6/ { cursor += $1 } /#9079B2/ { marked += $1 } END { exit !(cursor > 100 && marked > 100) }'
  }
  # Select two new tabs backwards without switching to either neighbor.
  local extra last_tab
  key n
  await status ".tab != null and .tab != \"$disposable_tab\""
  extra=$(app status | jq -er .tab)
  key n
  await status ".tab != null and .tab != \"$extra\""
  last_tab=$(app status | jq -er .tab)
  key shift+v h
  await shared_state ".whistle.visual | .kind == \"tab\" and .rows[.cursor] == \"$extra\""
  status ".tab == \"$last_tab\""
  await visual_borders visual-line-tabs 1000x46+268+0
  key x
  opened confirm
  key Return
  await status ".tab == \"$disposable_tab\" and .errors == []"
  app ls | jq -e --arg a "$extra" --arg b "$last_tab" 'all(.spaces[].tabs[]; .id != $a and .id != $b)' >/dev/null

  # Review two splits backwards without moving focus or closing the first.
  local survivor middle last
  survivor=$(app status | jq -er .focused_pane)
  key p
  await whistle_pane "$survivor"
  middle=$(action pane.split --pane "$survivor" --direction right --argv "$(argv middle Middle)" | jq -er .pane)
  last=$(action pane.split --pane "$middle" --direction down --argv "$(argv last Last)" | jq -er .pane)
  await whistle_pane "$last"
  key shift+v k
  await shared_state ".whistle.visual | .kind == \"pane\" and .rows[.cursor] == \"$middle\""
  whistle_pane "$last"
  await visual_borders visual-line-panes 1000x720+268+46
  key x
  opened confirm
  key Return
  closed
  await whistle_pane "$survivor"
  app ls | jq -e --arg id "$disposable_tab" --arg keep "$survivor" 'any(.spaces[].tabs[]; .id == $id and [.terminals[].pane] == [$keep])' >/dev/null
  key t
  await shared_state "$tabs_field"
  key x
  opened confirm
  key Return
  await status ".tab == \"$new_tab\" and .errors == []"
  app ls | jq -e --arg id "$disposable_tab" 'all(.spaces[].tabs[]; .id != $id)' >/dev/null
  shared_state "$tabs_field"
  key h
  await status ".tab == \"$original_tab\""
  key l
  await status ".tab == \"$new_tab\""
  shared_state "$tabs_field"
  new_pane=$(app status | jq -er .focused_pane)
  first_space=$(app status | jq -er .space)
  field_is() { shared_state ".whistle | .mode == \"whistle\" and .field == \"$1\" and (.onTerminal | not)"; }

  for first in 0 shift+6; do
    key "$first"
    await status ".tab == \"$original_tab\""
    key shift+4
    await status ".tab == \"$new_tab\""
    field_is tabs
  done

  # The last tab borders the first utility, even after browsing to Browser.
  key l
  await field_is utilities
  key l 0 h
  await field_is tabs
  key l
  await field_is utilities
  status ".tab == \"$new_tab\" and .focused_pane == \"$new_pane\""
  key h
  await field_is tabs
  status ".tab == \"$new_tab\" and .focused_pane == \"$new_pane\""

  # Direct Utilities entry from an earlier tab still exits to the last tab.
  key h
  await status ".tab == \"$original_tab\""
  key u
  await field_is utilities
  key h
  await field_is tabs
  await status ".tab == \"$new_tab\" and .focused_pane == \"$new_pane\""

  # Crossing between Panes and Tabs keeps the selected pane.
  key p k
  await field_is tabs
  status ".tab == \"$new_tab\" and .focused_pane == \"$new_pane\""
  key j
  await whistle_pane "$new_pane"
  key k h
  await status ".tab == \"$original_tab\" and .focused_pane == \"$right\""
  key h
  sleep .2
  status ".tab == \"$original_tab\""
  key j
  await whistle_pane "$right"
  key h
  await whistle_pane "$left"
  lower=$(action pane.split --pane "$left" --direction down --argv "$(argv lower 'Below the first pane')" | jq -er .pane)
  await whistle_pane "$lower"
  key k
  await whistle_pane "$left"
  key j
  await whistle_pane "$lower"
  key t j
  await whistle_pane "$lower"

  # Spaces entry from a non-first Space, no wrapping or empty Agents entry,
  # and no sidebar reveal from a pane when Spaces is hidden.
  action space.new --name 'Second Space' --folder "$HOME" --argv "$(argv second 'Second Space')" >/dev/null
  await status ".space != null and .space != \"$first_space\" and .focused_pane != null"
  second_space=$(app status | jq -er .space)
  second_pane=$(app status | jq -er .focused_pane)
  await shared_state ".\"nix-whistle.spaces\" == [\"$first_space\", \"$second_space\"]"
  action layout.hide --id sidebar >/dev/null
  key h
  sleep .2
  whistle_pane "$second_pane"
  action layout.show --id sidebar >/dev/null
  key h
  await field_is spaces
  status ".space == \"$second_space\""
  key g
  await shared_state '.whistle.sequence.group == "Go to"'
  status ".space == \"$second_space\""
  key g
  await shared_state '."nix-whistle.project" == "@standalone"'
  status ".space == \"$second_space\""
  key j
  await status ".space == \"$first_space\""
  key shift+g
  await status ".space == \"$second_space\""
  field_is spaces
  key l
  await whistle_pane "$second_pane"
  key h k
  await status ".space == \"$first_space\""
  action pane.focus --pane "$right" >/dev/null
  key l
  await whistle_pane "$right"
  key s k k
  await shared_state '."nix-whistle.project" == "@standalone"'
  field_is spaces
  status ".space == \"$first_space\""
  key j j
  await status ".space == \"$second_space\""
  key j
  sleep .2
  field_is spaces
  status ".space == \"$second_space\""
  action tab.select --id "$new_tab" >/dev/null
  key p
  await whistle_pane "$new_pane"
  for field in t:tabs s:spaces a:agents; do
    key "${field%%:*}"
    await shared_state ".whistle.mode == \"whistle\" and .whistle.field == \"${field#*:}\""
    key p
    await whistle_pane "$new_pane"
  done
  key question
  opened help
  shot whistle-guide
  key Next slash
  text split
  shot whistle-filter
  key ctrl+space question
  closed
  await whistle_pane "$new_pane"
  key slash backslash comma b shift+l f
  closed
  await whistle_pane "$new_pane"
  key colon
  opened picker
  key Escape
  closed
  key shift+p
  await shared_state '.whistle.sequence.group == "Panes"'
  key Escape

  # Browsing the strip does not activate a panel or move terminal focus.
  panel_state() {
    local state="$HERDR_APP_HOME/layouts/.state/main.json"
    if [[ -f $state ]]; then jq -e "$1" "$state" >/dev/null; else jq -ne "$1" >/dev/null; fi
  }
  stub_browser_panel
  key u
  await shared_state '.whistle.field == "utilities" and .keynav.active == "utilities"'
  key l # Select Browser without opening it.
  await shared_state '."nix-whistle.selected-utility" == "browser"'
  selected "$new_pane"
  panel_state '.nodes.panel.hidden != false'
  [[ ! -e $root/new-tab.json ]]
  key Return
  await test -s "$root/new-tab.json"
  await panel_state '.nodes.panel.hidden == false and .nodes["panel-body"].active == "browser"'
  # Opening a utility saves the panel before Whistle receives the focus command.
  await shared_state '.whistle.field == "panel"'
  key shift+u
  await shared_state '.whistle.sequence.group == "Utilities"'
  key b
  await panel_state '.nodes.panel.hidden != false'
  await whistle_pane "$new_pane"
  key p
  await whistle_pane "$new_pane"

  # Synthetic OSC status reporters only: two in a tab and one undocked.
  # The private Core sees the same parent/child tree as with real agents.
  reporter='import sys, time; print("\x1b]7501;state=" + sys.argv[1] + ":app=fixture\x07", flush=True); time.sleep(600)'
  agent_argv() { jq -cn --arg python "$python" --arg code "$reporter" --arg state "$1" '[$python, "-u", "-c", $code, $state]'; }
  split=$(action pane.split --direction right --argv "$(agent_argv working)")
  working=$(jq -er .terminal <<<"$split")
  upper_right=$(jq -er .pane <<<"$split")
  split=$(action pane.split --direction down --argv "$(agent_argv idle)")
  idle=$(jq -er .terminal <<<"$split")
  lower_right=$(jq -er .pane <<<"$split")
  # A visible helper may not yet have reported an agent status.
  helper=$(core run --bg --json --no-notify --parent "$working" -- sleep 600 | jq -er .address)
  agent_status() { app ls | jq -e --arg working "$working" --arg idle "$idle" --arg helper "$helper" '
    [.spaces[].tabs[].terminals[]] as $terminals |
    any($terminals[]; .terminal == $idle and .status == "idle") and
    any($terminals[]; .terminal == $working and .status == "working" and
      any(.sub_agents[]; . == $helper or .terminal? == $helper))' >/dev/null; }
  await agent_status
  await whistle_pane "$lower_right"
  # From Browser, leave the lower-right pane for the upper-right pane.
  # From PRs, also target that corner rather than the selected left pane.
  key u j
  await whistle_pane "$upper_right"
  key h
  await whistle_pane "$new_pane"
  key u h j
  await whistle_pane "$upper_right"
  panel_state '.nodes.panel.hidden != false'
  key j
  await whistle_pane "$lower_right"
  await shared_state '."nix-whistle.agent-rows" == true'
  action space.select --id "$second_space" >/dev/null
  await status ".space == \"$second_space\" and .focused_pane == \"$second_pane\""
  prior_agent=$(app status | jq -c .agent)
  key s j
  await field_is agents
  status ".space == \"$second_space\" and .focused_pane == \"$second_pane\" and .agent == $prior_agent and .overlays == []"
  key k
  await field_is spaces
  status ".space == \"$second_space\""
  key j
  await shared_state ".\"nix-whistle.selected-agent\" == \"$working\""
  key Return
  await status ".agent == \"$working\" and .tab == \"$new_tab\" and .errors == []"
  await shared_state '.whistle.onTerminal'
  working_pane=$(app status | jq -er .focused_pane)
  key a l
  await whistle_pane "$working_pane"
  action pane.focus --terminal "$working" >/dev/null
  pane_rows() { core get --json "$working" | jq -er .rows; }
  taller() { [[ $(pane_rows) -gt $1 ]]; }
  same_height() { [[ $(pane_rows) -eq $1 ]]; }
  before_rows=$(pane_rows)
  key r
  await with_resize pane
  key j
  await taller "$before_rows"
  key k
  await same_height "$before_rows"
  key ctrl+space
  await normal
  key a
  await shared_state '.whistle.field == "agents" and (.keynav.active | startswith("sheet-side "))'
  # The first visible row is a header; moving above it returns to Spaces.
  key g g Tab shift+Tab shift+Tab k
  await field_is spaces
  status ".space == \"$first_space\" and .focused_pane == \"$working_pane\""
  action pane.focus --terminal "$working" >/dev/null
  key p a k x
  await status ".agent == \"$working\" and .errors == []"
  # Pick/fold actions are pinned to the selected row to protect against
  # disappearing agents. The sidebar publishes that row asynchronously.
  section() { shared_state ".[\"nix-whistle.selected-agent-row\"] == \"agent-section-status-$1\""; }
  await section working
  # Idle starts folded. G selects its header, then its last row after expansion.
  key Return shift+g
  await section idle
  key Return shift+g
  await status ".agent == \"$idle\" and .errors == []"
  key x
  opened confirm
  key Escape
  closed
  live "$idle"
  key k
  await section idle
  key Return k
  await section working
  key Return j j
  await shared_state ".\"nix-whistle.selected-agent\" == \"$helper\""
  key shift+a r
  rename_prompt 'Renamed helper'
  agent_named() { core get --json "$1" | jq -e --arg name "$2" '.labels["herdr.agent_name"] == $name' >/dev/null; }
  await agent_named "$helper" 'Renamed helper'
  await shared_state '.whistle.mode == "whistle" and .whistle.field == "agents"'
  key Return
  await status '(.overlays | index("layout") != null) and .errors == []'
  action overlay.close --id terminal-peek >/dev/null
  closed
  # The outlined helper has no pane. Confirming must not kill its focused parent.
  key shift+a x
  opened confirm
  live "$helper"
  key Return
  closed
  await ended "$helper"
  live "$working"
  await shared_state ".\"nix-whistle.visible-agents\" | index(\"$helper\") == null"
  key g g
  await section working
  key j
  await shared_state ".\"nix-whistle.selected-agent\" == \"$working\""
  key shift+a r
  rename_prompt 'Renamed agent'
  await agent_named "$working" 'Renamed agent'
  key Return
  await status ".agent == \"$working\" and .errors == []"
  await shared_state '.whistle.mode == "whistle" and .whistle.onTerminal'
  placed=$(core run --bg --json --no-notify --outlive-parent --parent "$working" -- python3 -u -c "$reporter" working | jq -er .address)
  grandchild=$(core run --bg --json --no-notify --outlive-parent --parent "$placed" -- python3 -u -c "$reporter" working | jq -er .address)
  child_seen() { app ls | jq -e --arg parent "$working" --arg child "$placed" '
    any(.spaces[].tabs[].terminals[]; .terminal == $parent and (.sub_agents | index($child) != null))' >/dev/null; }
  await child_seen
  action terminal.keep --terminal "$placed" --place tab >/dev/null
  placed_in_tab() { app ls | jq -e --arg terminal "$placed" --arg tab "$new_tab" --arg child "$grandchild" '
    any(.spaces[].tabs[]; .id != $tab and any(.terminals[];
      .terminal == $terminal and (.sub_agents | index($child) != null)))' >/dev/null; }
  await placed_in_tab
  action pane.focus --terminal "$working" >/dev/null
  key shift+a x a
  await shared_state '.whistle.field == "agents" and (.keynav.active | startswith("sheet-side "))'
  await status ".agent == \"$working\" and .errors == []"
  await shared_state ".\"nix-whistle.selected-agent\" == \"$working\""
  key x
  opened confirm
  # Don't silently expand an open confirmation to a newly launched helper.
  helper=$(core run --bg --json --no-notify --parent "$working" -- python3 -u -c "$reporter" idle | jq -er .address)
  await agent_status
  key Return
  closed
  for terminal in "$working" "$helper" "$placed" "$grandchild"; do live "$terminal"; done
  key x
  opened confirm
  key Return
  for terminal in "$working" "$helper" "$placed" "$grandchild"; do await ended "$terminal"; done
  action pane.focus --terminal "$idle" >/dev/null
  await status ".tab == \"$new_tab\" and .agent == \"$idle\" and .errors == []"
  key p shift+p x
  opened confirm
  key Return
  await ended "$idle"
  await shared_state '.whistle.mode == "whistle"'

  # Two independent roots, one review, no terminal focus change while extending.
  local first_agent second_agent
  first_agent=$(action pane.split --direction right --argv "$(agent_argv working)" | jq -er .terminal)
  second_agent=$(action pane.split --direction down --argv "$(agent_argv working)" | jq -er .terminal)
  # A status change can reorder the rows and deliberately invalidate a visual selection.
  both_working() {
    app ls | jq -e --arg a "$first_agent" --arg b "$second_agent" '
      [.spaces[].tabs[].terminals[] | select(.status == "working") | .terminal] as $working |
      ($working | index($a)) != null and ($working | index($b)) != null' >/dev/null
  }
  await both_working
  await shared_state "(.\"nix-whistle.visible-agents\" | sort) == ([\"$first_agent\", \"$second_agent\"] | sort)"
  # Entering Agents can already select the first row. Observe the header
  # before waiting for j to move off it, or v may reach the header instead.
  key p a g g
  await section working
  key j
  await shared_state '.whistle.field == "agents" and .["nix-whistle.selected-agent"] == .["nix-whistle.visible-agents"][0]'
  key v j
  await shared_state '.whistle.visual | .kind == "agent" and .cursor == 1 and .anchor == 0'
  await visual_borders visual-line-agents 268x320+0+435
  status '.errors == []'
  key x
  opened confirm
  key Return
  closed
  await ended "$first_agent"
  await ended "$second_agent"

  # A reversed Visual Line range leaves the active terminal in place.
  # Escape cancels the range or the whole review. One Enter then closes
  # only the reviewed pair, including the currently active session.
  local older newer
  older=$(action space.new --name Older --folder "$HOME" --argv "$(argv older 'Visual Line')" | jq -er .space)
  newer=$(action space.new --name Newer --folder "$HOME" --argv "$(argv newer 'Visual Line')" | jq -er .space)
  await test -f "$HOME/newer.input"
  await shared_state ".[\"nix-whistle.spaces\"][-2:] == [\"$older\", \"$newer\"]"
  # Start at the Standalone header. A skipped row stays out of the
  # confirmation and the original terminal remains active after cancel.
  key s g g
  await shared_state '."nix-whistle.project" == "@standalone"'
  key v shift+g k space j
  await shared_state ".whistle.visual | .project == \"@standalone\" and .skipped == [\"$older\"] and .rows[.cursor] == \"$newer\""
  status ".space == \"$newer\""
  shot visual-line-group
  key question
  opened help
  shot visual-line-help
  key Escape
  closed
  await shared_state ".whistle.visual.skipped == [\"$older\"]"
  key x
  opened confirm
  shot visual-line-subset
  key Escape
  closed
  key shift+g shift+v k
  await shared_state ".whistle.visual | .rows[.anchor] == \"$newer\" and .rows[.cursor] == \"$older\""
  status ".space == \"$newer\""
  await visual_borders visual-line-sessions 268x280+0+85
  key Escape
  await shared_state '.whistle.visual == null and .whistle.field == "spaces"'
  key shift+v k x
  opened confirm
  key Escape
  closed
  status ".space == \"$newer\""
  key shift+v k x
  opened confirm
  shot visual-line-close
  key Return
  closed
  await shared_state ".[\"nix-whistle.spaces\"] == [\"$first_space\", \"$second_space\"]"
  [[ ! -s $HOME/older.input && ! -s $HOME/newer.input ]]
}
