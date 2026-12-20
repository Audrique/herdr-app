# shellcheck shell=bash
# Sourced by scripts/desktop-ui/run.sh on a private Xvfb server.

test_input_safety() {
  local left mode overlay dismiss name width
  # A minimal, disposable repository. No staging, hooks or commits.
  mkdir -p "$HOME/.git/objects" "$HOME/.git/refs"
  printf 'ref: refs/heads/main\n' > "$HOME/.git/HEAD"
  printf 'hello\n' > "$HOME/test.txt"
  action space.new --name Draft --folder "$HOME" --argv "$(argv left 'First pane / start here')" >/dev/null
  await test -f "$HOME/left.input"
  left=$(app status | jq -er .focused_pane)
  click 835 27 # Changes, between Files and PRs
  changes_open() {
    local state=$HERDR_APP_HOME/layouts/.state/main.json
    [[ -s $state ]] && jq -e '.nodes["panel-body"].active == "changes" and .nodes.panel.hidden == false' "$state" >/dev/null
  }
  await changes_open
  sleep .5
  click 1030 742 # Commit message
  text draftmarker
  shot expected

  # Compare the actual rendered draft (allow the blinking caret), not just
  # the absence of terminal input: WHISTLE could also swallow those letters.
  draft_difference() {
    magick "$evidence/expected.png" "$evidence/$1.png" -crop 180x22+969+732 +repage \
      -compose Difference -composite -colorspace Gray -threshold 10% -format '%[fx:round(mean*w*h)]' info:
  }
  for mode in type whistle; do
    if [[ $mode == whistle ]]; then
      key Escape
      await shared_state '.whistle.field == "changes"'
      key p
      await whistle_pane "$left"
      click 1030 742
      key End
    fi
    for overlay in frame-palette picker; do
      for dismiss in escape outside; do
        name=$mode-$overlay-$dismiss
        key BackSpace BackSpace BackSpace BackSpace BackSpace BackSpace
        shot "$name-before"
        (( $(draft_difference "$name-before") > 60 ))
        if [[ $overlay == picker ]]; then key ctrl+shift+k; else key ctrl+shift+p; fi
        opened "$overlay"
        sleep .2
        # The outside click is over the PTY, just left of either popup.
        if [[ $dismiss == escape ]]; then key Escape; else click 290 300; fi
        closed
        text marker
        shot "$name"
        await shared_state '.whistle.mode == "type" and .whistle.utilityInput == "changes"'
        [[ ! -s $HOME/left.input ]]
        (( $(draft_difference "$name") < 45 ))
      done
    done
  done

  # Stacking while the draft is active must keep its TYPE badge in view.
  resize 520 270
  shot short-draft
  resize 1280 800
  # Open Changes in a narrow client, then resize while it remains open. The
  # selected terminal must have a real grid and four visible edges in every mode.
  key Escape
  await shared_state '.whistle.field == "changes" and .whistle.mode == "whistle"'
  key Escape
  # The toolbar is hidden while stacked. Wait until it owns the visible
  # Changes button again and its close has completed before reopening.
  await shared_state '.whistle.field == "panel" and ."nix-whistle.selected-utility" == "changes"'
  click 835 27
  await whistle_pane "$left"
  resize 520 520
  key shift+u c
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
# Just inside the input's mode badge, above its label and clear of the pane outline.
badge = subprocess.check_output(["magick", str(root / "short-draft.png"), "-crop", "30x3+282+204",
                                 "-depth", "8", "rgb:-"])
assert badge == bytes.fromhex(colors["type"].removeprefix("#")) * 90, "short-draft"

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
}
