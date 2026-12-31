# shellcheck shell=bash
# Uses the same isolated app, XTest driver and fixture checkout as --prs.
test_prs_merge() {
  local scenario expected x y step crop
  view() { shared_state ".[\"nix-whistle.pr-view\"] | $1"; }
  list_ready() { await view '.page == "list" and .action != "loading"'; }
  # A read-only reconciliation keeps the result page mounted. Wait for
  # the previous clock to paint the same check as the direct success.
  merged() {
    shot "$1"
    local changed
    changed=$(magick "$evidence/keyboard-outcome.png" "$evidence/$1.png" -crop 145x40+930+374 +repage \
      -compose Difference -composite -colorspace Gray -threshold 8% -format '%[fx:round(mean*w*h)]' info:)
    [[ $changed -lt 15 ]]
  }
  key Return
  field prs
  await outlined single-heading 105 165 200 905 1280 24
  key g g
  await outlined single 130 359 200 905 1280 37

  # Find the actual painted button. The title, method summary and
  # confirmation can wrap independently on short or narrow panels.
  merge_button() {
    shot "$1"
    python3 - "$evidence/$1.png" <<'PY'
from pathlib import Path
import subprocess, sys
shot = Path(sys.argv[1])
w = int(subprocess.check_output(["magick", shot, "-format", "%w", "info:"]))
rgb = subprocess.check_output(["magick", shot, "-depth", "8", "rgb:-"])
color = bytes.fromhex("A6BD91")
rows = [i for i in range(len(rgb)//(w*3)) if color * 80 in rgb[(i*w+w-240)*3:(i+1)*w*3]
        or color * 80 in rgb[(i*w+w-365)*3:(i+1)*w*3]]
if not rows or rows[-1] - rows[0] < 20:
    sys.exit(1)
y = (rows[-1] + rows[0]) // 2
x = rgb[rows[0]*w*3:(rows[0]+1)*w*3].find(color * 80) // 3 + 40
shot.with_suffix(".xy").write_text(f"{x} {y}\n")
PY
  }
  confirm() {
    key m
    await view '.page == "merge" and .popup and .action != "loading"'
    await merge_button "$1-menu"
    key Return
    await view '.page == "confirm-action" and .popup and .row == null'
    await merge_button "$1-confirm"
  }
  preview() {
    confirm "$1"
    key x
    list_ready
    [[ ! -s $HOME/writes ]]
  }
  resize 520 640
  preview single
  resize 1280 800
  echo 24 >"$HOME/stack-size"
  key shift+r
  await grep -q '^24$' "$HOME/lists"
  await outlined updated-list 600 775 200 905 1280 35
  key g g k
  await outlined selected-stack 105 205 200 905 1280 24
  resize 520 640
  preview full
  # A single middle PR and its explicitly selected lower prefix have
  # the same destination and create the same three squashed commits.
  key shift+g k k
  preview through
  key v shift+g
  await view '.pulls == 3'
  preview prefix
  for step in menu confirm; do
    crop=210x178+285+382
    if [[ $step == confirm ]]; then crop=210x130+285+396; fi
    [[ $(magick "$evidence/through-$step.png" "$evidence/prefix-$step.png" -crop "$crop" +repage \
      -compose Difference -composite -colorspace Gray -threshold 8% -format '%[fx:round(mean*w*h)]' info:) -lt 50 ]]
  done
  resize 1280 800

  # A keyboard confirmation waits for both gates. Other cases activate
  # the painted button directly, with the same scope and result popup.
  for scenario in keyboard rejection stale account lost interrupted mismatch queue; do
    echo "$scenario" >"$HOME/case"
    key g g k
    # Account for the saved scroll offset and previous outcome. Both
    # edges of the stack heading must be visible before pressing m.
    await view '.page == "list" and .action == "merge"'
    await outlined "$scenario-stack" 105 220 200 905 1280 24
    confirm "$scenario"
    if grep -qsx "$scenario" "$HOME/writes"; then fail "Write before confirmation"; fi
    case $scenario in
      keyboard)
        touch "$HOME/confirmed"
        key Return Return
        await test -e "$HOME/checking"
        await view '.action == "progress" and .popup'
        shot checking
        key Return x
        [[ ! -s $HOME/writes ]]
        touch "$HOME/release-checking"
        await test -e "$HOME/merging"
        await view '.action == "progress" and .popup'
        shot merging
        key Return Return
        touch "$HOME/release-merging" ;;
      *)
        touch "$HOME/confirm-$scenario"
        read -r x y <"$evidence/$scenario-confirm.xy"
        click "$x" "$y" ;;
    esac
    expected=result
    if [[ $scenario == rejection || $scenario == stale || $scenario == account ]]; then expected=return; fi
    await view ".action == \"$expected\" and .popup"
    shot "$scenario-outcome"
    if [[ $scenario == stale || $scenario == account ]]; then
      if grep -qx "$scenario" "$HOME/writes"; then fail "Changed target merged"; fi
      if [[ $scenario == account ]]; then
        [[ -e $HOME/changed-viewer ]]
        grep -qx 'account repos/example/project/pulls/224' "$HOME/requests"
        mv "$HOME/changed-viewer" "$HOME/viewer-restored"
      fi
    else
      [[ $(grep -cx "$scenario" "$HOME/writes") -eq 1 ]]
    fi
    if [[ $expected == result ]]; then
      key Return
      shot "$scenario-layers"
      key Return
    fi
    if [[ $scenario == lost || $scenario == interrupted || $scenario == mismatch || $scenario == queue ]]; then
      grep -qx "$scenario" "$HOME/observations"
      touch "$HOME/resolve-$scenario"
      key shift+g Return
      if [[ $scenario == interrupted ]]; then
        await pr_merge_count "$HOME/polls" "$scenario" 2
      else
        await pr_merge_count "$HOME/observations" "$scenario" 2
      fi
      await view '.action == "result" and .popup'
      await merged "$scenario-recovered"
    fi
    key x
    list_ready
  done
  cmp <(printf 'keyboard\nrejection\nlost\ninterrupted\nmismatch\nqueue\n') "$HOME/writes"
  [[ ! -s $HOME/unexpected && ! -s $HOME/left.input && ! -s $HOME/right.input ]]
  cp "$HOME"/{requests,writes,polls,observations} "$evidence/"
}

pr_merge_count() { [[ $(grep -cx "$2" "$1") -eq $3 ]]; }
