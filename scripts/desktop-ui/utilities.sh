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
  mkdir -p "$folder/src"
  git -C "$folder" init -q
  printf 'export const value = 42;\n' > "$folder/src/answer.ts"
  seq 1 80 > "$folder/notes.txt"
  action space.new --name Review --folder "$folder" --argv "$(argv left 'Utility navigation')" >/dev/null
  await test -f "$HOME/left.input"
  left=$(app status | jq -er .focused_pane)
  field() { await shared_state ".whistle | .mode == \"whistle\" and .field == \"$1\" and (.onTerminal | not)"; }
  key ctrl+space
  await whistle_pane "$left"
  key u
  field utilities
  key Return
  field panel
  await utility_outline files-pane 700 730
  key Return
  field files
  key l
  sleep .3
  key j
  await utility_outline files-row 25 32
  key Return
  await utility_outline files-preview 680 720
  key p i
  await shared_state '.whistle.mode == "type"'
  click 995 98
  sleep .3
  key ctrl+space
  field files
  click 995 98 # Allow the native editor focus event to reach the mod.
  sleep .3
  key Escape
  field files
  await utility_outline files-back 25 32
  key Escape
  field panel
  key h
  await whistle_pane "$left"
  key l
  field panel
  key k
  field utilities
  key l
  # The toolbar rejects a queued Enter for a different selected utility.
  await shared_state '."nix-whistle.selected-utility" == "changes"'
  key Return
  field panel
  key Return
  field changes
  await utility_outline changes-row 25 32
  key j k Return
  await utility_outline changes-expanded 620 680
  key shift+g
  await utility_outline changes-diff 620 680
  key i
  await shared_state '.whistle.mode == "type" and .whistle.utilityInput == "changes"'
  text utilitydraftx
  shot editing
  key Escape
  field changes
  key Escape
  field changes
  key Escape
  field panel
  click 962 101 # First changed file, not just its frame.
  field changes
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
  key shift+u f
  field panel
  key Return
  field files
  key x
  await whistle_pane "$left"
  await panel_hidden
  resize 1280 800
  key shift+u f
  field panel
  key k
  field utilities
  await shared_state '."nix-whistle.selected-utility" == "files"'
  key --delay 0 l x # Changes isn't open: leave Files alone even on a fast close.
  await shared_state '."nix-whistle.selected-utility" == "changes"'
  field utilities
  key j
  field panel
  key k
  field utilities
  await shared_state '."nix-whistle.selected-utility" == "files"'
  key x
  await whistle_pane "$left"
  await panel_hidden
  [[ ! -s $HOME/left.input ]]
}
