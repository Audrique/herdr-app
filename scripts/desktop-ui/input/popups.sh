# shellcheck shell=bash
# Sourced by scripts/desktop-ui/run.sh on a private Xvfb server.

test_popup_fixes() {
  local original active i id
  local -a tabs
  [[ -n ${left:-} ]] || split_fixture
  original=$(app status | jq -er .tab)
  tabs=("$original")
  # Append in order without moving focus while earlier shells are starting.
  # The overflow menu under test is the one to the left of the last tab.
  for i in {2..11}; do
    id=$(action tab.new --focus false --name "Tab number $i" --argv '["sleep","300"]' | jq -er .tab)
    tabs+=("$id")
  done
  active=$(action tab.new --focus false --name 'Tab number 12' --argv "$(argv popup 'Popup dismissal target')" | jq -er .tab)
  action tab.select --id "$active" >/dev/null
  app ls | jq -e --arg id "$active" 'any(.spaces[]; (.tabs | length) == 12 and .tabs[-1].id == $id)' >/dev/null
  await test -f "$HOME/popup.input"
  await status ".tab == \"$active\""
  resize 800 520

  # Only Synthetic split matches. While folded, j must stay on Earlier;
  # reopening it exposes a selectable tab, not a creation action.
  action mod.open --name picker >/dev/null
  opened picker
  text Synthetic
  sleep .25
  shot picker-filter
  key ctrl+space k
  sleep .25
  shot picker-earlier
  key Return j
  sleep .25
  shot picker-folded
  key Return j
  sleep .25
  shot picker-expanded
  opened picker
  key Return
  closed
  await status ".tab == \"$original\""

  action tab.select --id "$active" >/dev/null
  await status ".tab == \"$active\""
  key ctrl+space t
  await shared_state '.whistle.field == "tabs"'
  # Scrolling to the last tab can take several layout passes. A click at
  # this position before the overflow counter is drawn selects a tab instead.
  overflow_ready() {
    shot overflow-button
    python3 - "$evidence/overflow-button.png" "$root/outline-colors.json" "$helpers/pixels" <<'PYTHON'
import json
from pathlib import Path
import sys

sys.path.insert(0, sys.argv[3])
from dialogs import rows

ink = bytes.fromhex(json.loads(Path(sys.argv[2]).read_text())["whistle"].removeprefix("#"))
strip = rows(sys.argv[1], "220x36+270+10")
# The counter has solid padding above and below its label, with the
# selected tab outlined to its right.
pad = strip[10][16*3:33*3]
visible = pad == pad[:3] * 17 and strip[24][16*3:33*3] == pad and pad != strip[4][16*3:33*3]
sys.exit(not (visible and any(ink * 40 in row[42*3:] for row in strip)))
PYTHON
  }
  await overflow_ready
  click 294 28
  opened sheet-tabs
  sleep .25
  shot overflow-first
  key shift+g
  sleep .35
  shot overflow-last
  # Leave the selected candidate alone until the 1 -> 0 transition.
  for id in "${tabs[@]:0:${#tabs[@]}-1}"; do
    action tab.close --id "$id" --confirmed true >/dev/null
  done
  opened sheet-tabs
  sleep .25
  shot overflow-one
  action tab.close --id "${tabs[-1]}" --confirmed true >/dev/null
  closed
  status ".tab == \"$active\""
  key p i
  await shared_state '.whistle.mode == "type"'
  text marker
  await grep -qx marker "$HOME/popup.input"

  # Crop out the underlying tab and pane outlines and the main mode bar.
  python3 - "$evidence" "$root/outline-colors.json" "$helpers/pixels" <<'PY'
import json
from pathlib import Path
import sys

root = Path(sys.argv[1])
colors = json.loads(Path(sys.argv[2]).read_text())


sys.path.insert(0, sys.argv[3])
from dialogs import selection


def outline(name, mode="whistle"):
    overflow = name.startswith("overflow")
    crop, span = ("208x355+300+34", 175) if overflow else ("620x438+90+50", 440)
    rgb = bytes.fromhex(colors[mode].lstrip("#"))
    return selection(root / (name + ".png"), crop, rgb, 208 if overflow else 610, span)


earlier = outline("picker-earlier")
assert outline("picker-filter", "type") < earlier == outline("picker-folded") < outline("picker-expanded")
assert outline("overflow-first") == outline("overflow-one") < outline("overflow-last")
PY
}
