# shellcheck shell=bash
# The split fixture prints only three short lines. Everything else should
# be terminal background, including the former sidebar, headers and bar.
fullscreen_terminal() {
  shot "$1"
  python3 - "$evidence/$1.png" <<'PY'
import subprocess, sys
rgb = subprocess.check_output(["magick", sys.argv[1], "-depth", "8", "rgb:-"])
assert len(rgb) == 1280 * 800 * 3
rows = [rgb[y*3840:(y+1)*3840] for y in range(800)]
bg = rgb[-3:]
ink = any(row[:600] != bg * 200 for row in rows[:80])
blank = all(row[1440:] == bg * 800 for row in rows[:120]) and all(row == bg * 1280 for row in rows[120:])
sys.exit(not (ink and blank))
PY
}

test_fullscreen() {
  local left=$1 right=$2 before zoomed
  key ctrl+space
  await whistle_pane "$left"
  await utility_frame split-before whistle 0 0
  before=$(tail -1 "$HOME/left.grid")
  move 1050 400 # The hover on the other pane must not change the target.
  key f
  await shared_state ".whistle.fullscreen.id == \"$left\""
  await fullscreen_terminal pane-full
  await test -s "$HOME/right.grid"
  [[ $(tail -1 "$HOME/left.grid") != "$before" ]]
  key i
  await shared_state '.whistle.mode == "type" and .whistle.fullscreen.kind == "pane"'
  key f
  await test -s "$HOME/left.input"
  key ctrl+space
  await whistle_pane "$left"
  key f
  await shared_state '.whistle.fullscreen == null'
  await utility_frame split-restored whistle 0 0
  [[ $(tail -1 "$HOME/left.grid") == "$before" ]]
  # A single batch must enter fullscreen before it gives the PTY the keys.
  key --delay 0 f i
  await shared_state '.whistle.mode == "type" and .whistle.fullscreen.kind == "pane"'
  await fullscreen_terminal pane-fast
  key ctrl+space
  await whistle_pane "$left"
  key Escape
  await utility_frame split-fast whistle 0 0

  # Fullscreen can be nested inside ordinary pane zoom.
  key shift+p z
  await utility_frame zoom-before whistle 1004 722
  zoomed=$(tail -1 "$HOME/left.grid")
  key f
  await fullscreen_terminal zoom-full
  key Escape
  await utility_frame zoom-restored whistle 1004 722
  [[ $(tail -1 "$HOME/left.grid") == "$zoomed" ]]
  key shift+p z
  await utility_frame split-again whistle 0 0
  key f
  await fullscreen_terminal before-focus
  action pane.focus --pane "$right" >/dev/null
  await whistle_pane "$right"
  await shared_state '.whistle.fullscreen == null'
  await utility_frame split-right whistle 0 0

  key shift+u t
  await shared_state '.whistle.field == "panel"'
  key r h h ctrl+space
  await utility_frame tasks-wide whistle 416 722
  key f
  await shared_state '.whistle.fullscreen.id == "tasks"'
  key Return
  await shared_state '.whistle.field == "tasks" and .whistle.fullscreen.id == "tasks"'
  # A full-width selected row takes the place of the panel frame.
  await utility_frame tasks-full whistle 1264 0
  key f
  await shared_state '.whistle.field == "tasks" and .whistle.fullscreen == null'
  key Escape
  await utility_frame tasks-restored whistle 416 722
  key f
  await shared_state '.whistle.fullscreen.id == "tasks"'
  action layout.hide --id panel >/dev/null
  await shared_state '.whistle.fullscreen == null'
  await whistle_pane "$right"
  await utility_frame after-hide whistle 0 0
  cmp <(printf f) "$HOME/left.input"
  [[ ! -s $HOME/right.input ]]
}
