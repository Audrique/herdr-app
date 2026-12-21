# shellcheck shell=bash
# Sourced by the private Xvfb driver only. A utility leaves the terminal selected
# in the model, but must never deliver its navigation keystrokes to that PTY.
# Core keeps the terminal selected. Wait for the requested frame, row
# or editor to own the only long horizontal edges before sending input.
utility_outline() {
  shot "$1"
  python3 - "$evidence/$1.png" "$root/outline-colors.json" "$2" "$3" "${4:-}" <<'PY'
import json, subprocess, sys
from pathlib import Path
color = bytes.fromhex(json.loads(Path(sys.argv[2]).read_text())["whistle"].removeprefix("#"))
rgb = subprocess.check_output(["magick", sys.argv[1], "-depth", "8", "rgb:-"])
lo, hi = map(int, sys.argv[3:5])
width = 1280 * 3
edges = [y for y in range(46, 770) if color * 200 in rgb[y*width:(y+1)*width]]
if lo == hi == 0:  # A native editor in TYPE has no Whistle selection.
    sys.exit(bool(edges))
sys.exit(not (len(edges) == 4 and lo <= edges[-1] - edges[0] <= hi and
            (not sys.argv[5] or abs(edges[0] - int(sys.argv[5])) <= 4) and
            all(color * 200 in rgb[y*width+900*3:(y+1)*width] for y in edges)))
PY
}

test_utilities() {
  local left folder=$HOME/project
  mkdir -p "$folder"
  action space.new --name Review --folder "$folder" --argv "$(argv left 'Utility navigation')" >/dev/null
  await test -f "$HOME/left.input"
  left=$(app status | jq -er .focused_pane)
  field() { await shared_state ".whistle | .mode == \"whistle\" and .field == \"$1\" and (.onTerminal | not)"; }
  key ctrl+space
  await whistle_pane "$left"
  key u
  field utilities
  key l l
  await shared_state '."nix-whistle.selected-utility" == "tasks"'
  key Return
  field panel
  await utility_outline tasks-pane 700 730
  key Return
  field tasks
  await utility_outline tasks-new 42 60
  key Return
  await utility_outline tasks-name 61 74
  key i
  await shared_state '.whistle.mode == "type" and .whistle.utilityInput == "tasks"'
  text utilitydraftx
  shot editing
  key Escape
  field tasks
  key Escape
  await utility_outline tasks-back 42 60
  key Escape
  field panel
  key h
  await whistle_pane "$left"
  key l
  field panel
  key k
  field utilities
  key l
  await shared_state '."nix-whistle.selected-utility" == "automations"'
  key Return
  field panel
  key Return
  field automations
  await utility_outline automations-row 42 60
  key j k
  await utility_outline automations-first 42 60
  key Escape
  field panel
  key p
  await whistle_pane "$left"
  resize 520 520
  key j
  field panel
  shot stacked
  key k
  await whistle_pane "$left"
  key j
  field panel
  key x
  await whistle_pane "$left"
  panel_hidden() {
    local state=$HERDR_APP_HOME/layouts/.state/main.json
    # The entire override file disappears when the stack returns to defaults.
    [[ ! -f $state ]] || jq -e '.nodes.panel.hidden != false' "$state" >/dev/null
  }
  await panel_hidden
  key shift+u t
  field panel
  key Return
  field tasks
  key x
  await whistle_pane "$left"
  await panel_hidden
  resize 1280 800
  key shift+u t
  field panel
  key k
  field utilities
  await shared_state '."nix-whistle.selected-utility" == "tasks"'
  key --delay 0 l x # Automations is closed. Leave Tasks open even on a fast close.
  await shared_state '."nix-whistle.selected-utility" == "automations"'
  field utilities
  key j
  field panel
  key k
  field utilities
  # The strip publishes its current icon after Whistle changes fields.
  # A close deliberately ignores a stale or different selection.
  await shared_state '."nix-whistle.selected-utility" == "tasks"'
  key x
  await whistle_pane "$left"
  await panel_hidden
  [[ ! -s $HOME/left.input && ! -e $HERDR_APP_HOME/data/automations/rules.json ]]

  # With the shipped keymap, Ctrl+Shift+T has no workspace action in
  # either mode. Verify subsequent ordinary typing and Ctrl+T in the PTY.
  key ctrl+shift+t i
  await shared_state '.whistle.mode == "type"'
  [[ ! -s $HOME/left.input ]]
  key ctrl+shift+t t ctrl+t
  typed() { cmp -s <(printf 't\024') "$HOME/left.input"; }
  await typed
  cmp <(printf 't\024') "$HOME/left.input"
  app ls | jq -e '[.spaces[].tabs[]] | length == 1' >/dev/null
  closed
}
