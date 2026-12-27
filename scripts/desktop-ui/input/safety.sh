# shellcheck shell=bash
# Sourced by scripts/desktop-ui/run.sh on a private Xvfb server.

test_input_safety() {
  local left dismiss name width
  action space.new --name Draft --folder "$HOME" --argv "$(argv left 'First pane / start here')" >/dev/null
  await test -f "$HOME/left.input"
  left=$(app status | jq -er .focused_pane)
  key ctrl+space
  await whistle_pane "$left"
  key shift+u t
  await shared_state '.whistle.field == "panel"'
  key Return
  await shared_state '.whistle.field == "tasks"'
  await utility_outline tasks-new 42 60
  key Return
  await utility_outline tasks-name 61 74
  key i
  await shared_state '.whistle.mode == "type" and .whistle.utilityInput == "tasks"'
  text draftmarker
  shot expected

  # Compare the actual rendered draft (allow the blinking caret), not just
  # the absence of terminal input: WHISTLE could also swallow those letters.
  draft_difference() {
    magick "$evidence/expected.png" "$evidence/$1.png" -crop 250x56+910+101 +repage \
      -compose Difference -composite -colorspace Gray -threshold 10% -format '%[fx:round(mean*w*h)]' info:
  }
  for dismiss in escape outside; do
    name=picker-$dismiss
    key BackSpace BackSpace BackSpace BackSpace BackSpace BackSpace
    draft_shorter() {
      shot "$name-before"
      (( $(draft_difference "$name-before") > 60 ))
    }
    await draft_shorter
    action mod.open --name picker >/dev/null
    opened picker
    # The outside click is over the PTY, left of the popup.
    if [[ $dismiss == escape ]]; then key Escape; else click 290 300; fi
    closed
    await shared_state '.whistle.mode == "type" and .whistle.utilityInput == "tasks"'
    text marker
    draft_restored() {
      shot "$name"
      (( $(draft_difference "$name") < 45 ))
    }
    await draft_restored
    [[ ! -s $HOME/left.input ]]
  done

  # Open Tasks in a narrow client, then resize while it remains open. The
  # selected terminal must have a real grid and four visible edges in every mode.
  key Escape
  await shared_state '.whistle.field == "tasks" and .whistle.mode == "whistle"'
  key x
  await whistle_pane "$left"
  [[ ! -e $HERDR_APP_HOME/data/automations/rules.json ]]
  resize 520 520
  key shift+u t
  # Opening is asynchronous and selects the panel when it completes.
  await shared_state '.whistle.field == "panel"'
  key p
  await whistle_pane "$left"
  shot narrow-whistle
  key i
  await shared_state '.whistle.mode == "type"'
  text marker
  printf marker > "$root/typed"
  await cmp -s "$root/typed" "$HOME/left.input"
  shot narrow-type
  key ctrl+space p r
  await shared_state '.whistle.resize == "pane"'
  shot narrow-resize
  for width in 680 800 1280 520; do
    resize "$width" 520
    shot "resize-$width"
    tail -1 "$HOME/left.grid" | awk '$1 >= 24 && $2 >= 6 { ok=1 } END { exit !ok }'
  done
  cmp "$root/typed" "$HOME/left.input"
  python3 - "$evidence" "$root/outline-colors.json" <<'PY'
import json
from pathlib import Path
import subprocess
import sys

root = Path(sys.argv[1])
colors = json.loads(Path(sys.argv[2]).read_text())

def check(name, width, mode):
    rgb = subprocess.check_output(["magick", str(root / f"{name}.png"), "-depth", "8", "rgb:-"])
    assert len(rgb) == width * 520 * 3, name
    color = bytes.fromhex(colors[mode].removeprefix("#"))
    def edge(x, y):
        start = (y * width + x) * 3
        return rgb[start:start+3] == color
    # Probe the interior of each edge, away from rounded corners and the status bar.
    xs = [x for x in range(width) if edge(x, 200)]
    assert len(xs) == 4 and xs[-1] - xs[0] >= 239, (name, xs)
    ys = [y for y in range(46, 490) if edge((xs[0] + xs[-1]) // 2, y)]
    assert len(ys) == 4 and ys[-1] - ys[0] >= 210, (name, ys)
    assert all(edge(x, y) for x in xs for y in range(ys[0]+16, ys[-1]-16)), name
    assert all(edge(x, y) for y in ys for x in range(xs[0]+16, xs[-1]-16)), name
    print(name, "terminal outline:", xs[0], ys[0], xs[-1], ys[-1])
    return xs, ys

narrow = check("narrow-whistle", 520, "whistle")
assert narrow == check("narrow-type", 520, "type") == check("narrow-resize", 520, "resize")
assert narrow == check("resize-520", 520, "resize")
for width in (680, 800, 1280):
    check(f"resize-{width}", width, "resize")
PY

  # A terminal peek has a native layout. Esc closes it in WHISTLE but
  # must still reach a program running in TYPE.
  local terminal
  terminal=$(app ls | jq -er --arg p "$left" '.spaces[].tabs[].terminals[] | select(.pane==$p).terminal')
  peek_bar() {
    shot "peek-$1"
    python3 "$helpers/pixels/dialogs.py" "$evidence/peek-$1.png" "$root/outline-colors.json" "peek-$1"
  }
  resize 1280 800
  key ctrl+space
  await whistle_pane "$left"
  action terminal.peek --terminal "$terminal" >/dev/null
  opened layout
  await peek_bar whistle
  key Escape
  closed
  cmp "$root/typed" "$HOME/left.input"
  key i
  await shared_state '.whistle.mode == "type"'
  action terminal.peek --terminal "$terminal" >/dev/null
  opened layout
  await peek_bar type
  key Escape
  printf '\033' >>"$root/typed"
  await cmp -s "$root/typed" "$HOME/left.input"
  opened layout
  action overlay.close --id terminal-peek >/dev/null
  closed
}
