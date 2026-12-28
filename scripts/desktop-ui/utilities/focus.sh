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

# The browser child is deliberately absent from app shots. Its GPUI
# frame must still use the same themed colors and geometry as other tools.
utility_frame() {
  shot "$1"
  python3 - "$evidence/$1.png" "$root/outline-colors.json" "$2" "$3" "$4" <<'PY'
import json, subprocess, sys
from pathlib import Path
file, theme, mode, width, height = sys.argv[1:]
color = bytes.fromhex(json.loads(Path(theme).read_text())[mode].removeprefix("#"))
w, h = map(int, subprocess.check_output(["magick", "identify", "-format", "%w %h", file]).split())
rgb = subprocess.check_output(["magick", file, "-depth", "8", "rgb:-"])
rows = [rgb[y*w*3:(y+1)*w*3] for y in range(h)]
ys = [i for i in range(46, h-30) if color * 160 in rows[i]]
if len(ys) != 4:
    sys.exit(1)
row = rows[(ys[0] + ys[-1]) // 2]
span = (row.rfind(color * 2) - row.find(color * 2)) // 3 + 2
sys.exit(not ((not int(width) or abs(span - int(width)) <= 2) and
              (not int(height) or abs(ys[-1] - ys[0] + 1 - int(height)) <= 2)))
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
  key r h h
  await utility_frame tasks-wide resize 416 722
  key j
  await utility_frame tasks-still-wide resize 416 722
  key ctrl+space
  await utility_frame tasks-resized whistle 416 722
  input drag 855 310 903 310
  await utility_frame tasks-dragged whistle 368 722
  # A late command for the previous stack child must not resize Tasks.
  action layout.resize-panel --id browser --direction left --px 100 >/dev/null
  await utility_frame tasks-stale whistle 368 722
  input drag 903 310 1210 310
  await utility_frame tasks-minimum whistle 280 722
  key r h
  await utility_frame tasks-from-minimum resize 304 722
  key ctrl+space
  input drag 967 310 903 310
  await utility_frame tasks-original whistle 368 722
  key Return
  field tasks
  await utility_outline tasks-new 42 60
  key r h
  await utility_frame tasks-inside resize 392 722
  key l ctrl+space
  await utility_outline tasks-inside-back 42 60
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
  key r k
  await utility_frame stacked-taller resize 0 243
  key h
  await utility_frame stacked-same resize 0 243
  key ctrl+space
  input drag 360 242 360 218
  await utility_frame stacked-dragged whistle 0 267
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
  await utility_frame tasks-width-restored whistle 368 722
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
