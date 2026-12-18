# shellcheck shell=bash
# Sourced by scripts/desktop-ui/run.sh on a private Xvfb server.

test_popup_fixes() {
  local original active i id
  local -a tabs
  [[ -n ${left:-} ]] || split_fixture
  original=$(app status | jq -er .tab)
  tabs=("$original")
  for i in {2..11}; do
    id=$(action tab.new --name "Tab number $i" --argv '["sleep","300"]' | jq -er .tab)
    tabs+=("$id")
  done
  active=$(action tab.new --name 'Tab number 12' --argv "$(argv popup 'Popup dismissal target')" | jq -er .tab)
  await test -f "$HOME/popup.input"
  await status ".tab == \"$active\""
  resize 800 520

  # Only Synthetic split matches. While folded, j must stay on Earlier;
  # reopening it exposes a selectable tab, not a creation action.
  key ctrl+shift+k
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
  sleep .3 # Let the strip measure and scroll its last tab into view.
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
  python3 - "$evidence" "$root/outline-colors.json" <<'PY'
import json
from pathlib import Path
import subprocess
import sys

root = Path(sys.argv[1])
colors = json.loads(Path(sys.argv[2]).read_text())


def outline(name, mode="whistle"):
    crop, span = ("208x310+300+34", 175) if name.startswith("overflow") else ("620x230+90+50", 440)
    rgb = bytes.fromhex(colors[mode].lstrip("#"))
    raw = subprocess.check_output(["magick", str(root / (name + ".png")), "-crop", crop, "-depth", "8", "rgb:-"])
    stride = int(crop.split("x")[0]) * 3
    lines = [raw[i:i+stride] for i in range(0, len(raw), stride)]
    edges = [i for i, line in enumerate(lines) if rgb * span in line]
    assert len(edges) >= 4 and edges[-1] - edges[0] >= 24, (name, edges)
    assert sum(line.count(rgb) >= 20 for line in lines[:edges[0]]) >= 12, (name, "missing badge")
    return edges[0]


earlier = outline("picker-earlier")
assert outline("picker-filter", "type") < earlier == outline("picker-folded") < outline("picker-expanded")
assert outline("overflow-first") == outline("overflow-one") < outline("overflow-last")
PY
}
