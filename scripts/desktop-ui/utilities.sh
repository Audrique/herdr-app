# shellcheck shell=bash
# Sourced by the private Xvfb driver only. A utility leaves the terminal selected
# in the model, but must never deliver its navigation keystrokes to that PTY.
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
  sleep .5
  shot files-pane
  key Return
  field files
  key l
  sleep .3
  key j
  shot files-row
  key Return
  sleep .3
  shot files-preview
  click 995 98 # Allow the native editor focus event to reach the mod.
  sleep .3
  key Escape
  field files
  shot files-back
  key Escape
  field panel
  key h
  await whistle_pane "$left"
  key l
  field panel
  key k
  field utilities
  key l Return
  field panel
  key Return
  field changes
  sleep .4
  shot changes-row
  key j k Return
  sleep .3
  key shift+g
  shot changes-diff
  key i
  sleep .3
  text utilitydraft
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
  [[ ! -s $HOME/left.input ]]
  # The same terminal stays selected in Core. Check that the *only* long
  # horizontal edges belong to the requested frame, row or preview.
  python3 - "$evidence" "$root/outline-colors.json" <<'PY'
import json, subprocess, sys
from pathlib import Path
color = bytes.fromhex(json.loads(Path(sys.argv[2]).read_text())["whistle"].removeprefix("#"))
for name, lo, hi in [("files-pane", 700, 730), ("files-row", 25, 32),
                     ("files-preview", 680, 720), ("files-back", 25, 32),
                     ("changes-row", 25, 32), ("changes-diff", 620, 680)]:
    rgb = subprocess.check_output(["magick", str(Path(sys.argv[1]) / (name + ".png")), "-depth", "8", "rgb:-"])
    width = 1280 * 3
    edges = [y for y in range(46, 770) if color * 200 in rgb[y*width:(y+1)*width]]
    assert len(edges) == 4 and lo <= edges[-1] - edges[0] <= hi, (name, edges)
    assert all(color * 200 in rgb[y*width+900*3:(y+1)*width] for y in edges), name
PY
}
