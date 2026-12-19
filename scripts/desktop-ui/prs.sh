# shellcheck shell=bash
# Sourced only by the private Xvfb driver. No network or real agent.
test_prs() {
  local left terminal folder=$HOME/project
  git init -q -b review "$folder"
  git -C "$folder" remote add origin https://github.com/example/project.git
  printf '#!%s\n' "$BASH" >"$root/bin/gh"
  cat >>"$root/bin/gh" <<'GH'
set -eu
pr='{"url":"https://github.com/example/project/pull/42","number":42,"title":"Handle empty queries in the search parser","author":{"login":"maya"},"headRefName":"fix/empty-query","baseRefName":"main","state":"OPEN","headRefOid":"1234567","baseRefOid":"abcdef0","headRepository":{"nameWithOwner":"example/project"},"changedFiles":3,"additions":32,"deletions":8,"updatedAt":"2026-09-23T12:00:00Z","body":"Trim the query before tokenizing it. Empty input now returns an empty result without starting a search.","reviewDecision":"APPROVED","reviews":[{"author":{"login":"alex"},"state":"APPROVED","body":"The new whitespace cases look good."}],"statusCheckRollup":[{"name":"Unit tests","conclusion":"SUCCESS"},{"name":"Type check","conclusion":"SUCCESS"},{"context":"Preview build","state":"PENDING"}]}'
case "$*" in
  'pr view 42 --repo github.com/example/project '*) echo "$pr"; echo view >>"$HOME/views" ;;
  'pr view 57 --repo github.com/example/project '*)
    echo "$pr" | jq '.number=57 | .url="https://github.com/example/project/pull/57" | .title="Show recent searches in the command menu" | .isDraft=true | .headRefName="feat/history" | .additions=76 | .deletions=14 | .changedFiles=5'
    echo link >>"$HOME/links" ;;
  'api --hostname github.com repos/example/project/issues/42/comments?per_page=100')
    echo '[{"id":10,"user":{"login":"maya"},"created_at":"2026-09-22","body":"Ready for a second look. Added regression tests for tabs and blank lines."}]' ;;
  'api --hostname github.com repos/example/project/pulls/42/comments?per_page=100')
    echo '[{"id":11,"user":{"login":"alex"},"created_at":"2026-09-23","body":"Can we skip tokenization for whitespace too?","path":"src/parser.js","line":2,"side":"RIGHT","commit_id":"1234567"},{"id":12,"in_reply_to_id":11,"user":{"login":"maya"},"created_at":"2026-09-23","body":"Yes, the early return covers both cases now.","path":"src/parser.js","line":2,"side":"RIGHT","commit_id":"1234567"}]' ;;
  'api --hostname github.com repos/example/project/pulls/42/files?per_page=100&page=1')
    echo '[{"filename":"src/parser.js","status":"modified","additions":5,"deletions":2,"patch":"@@ -1,6 +1,9 @@\n export function parse(input) {\n-  const tokens = tokenize(input);\n-  return tokens;\n+  const query = input.trim();\n+  if (!query) {\n+    return [];\n+  }\n+  return tokenize(query);\n }\n \n // Search helpers"},{"filename":"src/search/index.js","status":"modified","additions":6,"deletions":6,"patch":"@@ -1 +1 @@\n-parse(raw);\n+parse(input);"},{"filename":"tests/parser.test.js","status":"added","additions":21,"deletions":0,"patch":"@@ -0,0 +1 @@\n+testEmptyQuery();"}]' ;;
  'api --hostname github.com repos/example/project/pulls/42/comments --method POST -f body=reviewnotehjklx -f commit_id=1234567 -f path=src/parser.js -f side=RIGHT -F line=5')
    echo '{}' ; echo post >>"$HOME/posts" ;;
  *) echo "$*" >>"$TMPDIR/unexpected-helper"; exit 97 ;;
esac
GH
  action space.new --name Search --folder "$folder" --argv "$(argv left 'Search parser · local review')" >/dev/null
  await test -f "$HOME/left.input"
  left=$(app status | jq -er .focused_pane)
  terminal=$(app ls | jq -er --arg p "$left" '.spaces[].tabs[].terminals[] | select(.pane==$p).terminal')
  key ctrl+space
  await whistle_pane "$left"
  [[ ! -e $HOME/views && ! -e $HOME/links ]]
  field() { await shared_state ".whistle | .mode == \"whistle\" and .field == \"$1\" and (.onTerminal | not)"; }
  typing() { await shared_state '.whistle | .mode == "type" and .utilityInput == "prs" and (.onTerminal | not)'; }
  # The shell can publish focus before the next GPUI paint. Wait for the
  # expected outline in the actual frame, including on software Vulkan.
  # Name, vertical search range, minimum edge length, optional panel
  # bounds and minimum distance between the top and bottom edges.
  outlined() {
    shot "$1"
    python3 - "$evidence/$1.png" "$root/outline-colors.json" "${@:2}" <<'PY'
import json, subprocess, sys
from pathlib import Path
color = bytes.fromhex(json.loads(Path(sys.argv[2]).read_text())["whistle"].removeprefix("#"))
rgb = subprocess.check_output(["magick", sys.argv[1], "-depth", "8", "rgb:-"])
top, bottom, length, *bounds = map(int, sys.argv[3:])
left, width, height = bounds or (905, 1280, 0)
edges = [y for y in range(top, bottom) if color * length in rgb[(width*y+left)*3:width*(y+1)*3]]
sys.exit(not edges or edges[-1] - edges[0] < height)
PY
  }
  # A toolbar click and a keyboard activation both land on the frame.
  # Entering the panel and backing out must not run a GitHub command.
  click 1150 27
  field panel
  key Return
  field prs
  key Escape
  field panel
  key x
  await whistle_pane "$left"
  key u
  field utilities
  await shared_state '."nix-whistle.selected-utility" == "prs"'
  key Return
  field panel
  key x
  await whistle_pane "$left"
  key shift+u p
  field panel
  await outlined prs-frame 755 770 200
  key Return
  field prs
  key k k
  await outlined prs-ready 80 155 200 905 1280 48
  [[ ! -e $HOME/views && ! -e $HOME/links ]]
  key Return
  stored() { grep -qsF "$1" "$HERDR_APP_HOME"/data/prs/store-*.json; }
  sleep .5
  shot empty
  if stored Branch; then return 1; fi
  # The link form owns TYPE. Back via arrows and a click must not run gh.
  key Return
  typing
  text hjklx
  key Escape
  field prs
  key Up
  await outlined link-back 46 80 20
  click 933 62
  await outlined empty-return 145 185 200
  [[ ! -e $HOME/views && ! -e $HOME/links ]]
  core label "$terminal" herdr.pr.42=https://github.com/example/project/pull/42 >/dev/null
  await stored Reported
  [[ ! -e $HOME/views ]]
  key shift+g k Return
  typing
  text 57
  shot link
  key Return
  await stored Pinned
  field prs
  key shift+g Return
  await test -f "$HOME/views"
  sleep .5
  key g g
  await outlined prs 110 150 200
  key Return
  files_verified() { [[ $(wc -l <"$HOME/views") -ge "$1" ]]; }
  await files_verified 3
  sleep .5
  await outlined detail 230 280 110
  key Left
  await outlined overview 235 290 110 905 1280 32
  key shift+g k k k Return
  await outlined comments 110 150 200
  key g g
  await outlined comments-back 46 80 20
  key Return
  key Left Right Return
  await files_verified 4
  sleep .4
  await outlined changes 270 330 200
  click 988 261 # Overview
  await outlined pointer-overview 230 280 110
  click 1160 261 # Changes
  await outlined pointer-changes 270 330 200
  # The same selected file survives stacking the panel and restoring it.
  resize 520 640
  await outlined stacked-changes 330 610 200 269 520 48
  resize 1280 800
  await outlined changes-restored 270 330 200
  click 1000 315
  sleep .3
  await outlined patch 705 749 200
  key k k
  await outlined patch-back 46 80 20
  key Return
  sleep .2
  key Return
  sleep .2
  field prs
  await outlined patch-return 705 749 200
  key Down j j j Return
  sleep .5
  await outlined thread 140 155 200
  key g g
  await outlined thread-back 46 80 20
  key Return
  await outlined patch-thread 705 749 200
  action layout.resize --id panel --px 584 >/dev/null
  await outlined wide 705 749 500 685 1280 0
  action layout.resize --id panel --px 368 >/dev/null
  # Compare only the rendered code, clear of the terminal and scrollbars.
  patch_position() {
    local changed
    shot "$1"
    changed=$(magick "$evidence/patch-thread.png" "$evidence/$1.png" -crop 310x230+930+130 +repage \
      -compose Difference -composite -colorspace Gray -threshold 10% -format '%[fx:round(mean*w*h)]' info:)
    if [[ $1 == panned ]]; then (( changed > 500 )); else (( changed == 0 )); fi
  }
  await patch_position restored
  key l
  await patch_position panned
  key h
  await patch_position unpanned
  # Page up lands on the hunk. One more k reaches Back. From the
  # first row, page down clamps to the last line even past the edge.
  key ctrl+u k
  await outlined page-back 46 80 20
  key Down ctrl+d j j k k k k i
  typing
  text reviewnote
  await stored reviewnote
  key ctrl+space
  field prs
  click 1010 180 # Native draft editor
  typing
  key End
  key ctrl+shift+p
  opened frame-palette
  key Escape
  closed
  typing
  text hjklx
  await stored reviewnotehjklx
  shot draft
  key Escape
  field prs
  key g g
  await outlined edit-back 46 80 20
  key Return
  await outlined patch-draft 705 749 200
  key Escape
  await outlined file-return 270 330 200
  key g g
  await outlined changes-back 46 80 20
  key Return
  # Open the agent picker, then leave without starting a program.
  key shift+g k k Return
  await outlined agents 110 155 200
  key g g
  await outlined agents-back 46 80 20
  key Return
  key k Return
  typing
  key Escape
  field prs
  key j Return
  await outlined confirm 110 155 200
  key g g
  await outlined confirm-back 46 80 20
  [[ ! -f $HOME/posts ]]
  key Return
  await outlined edit-return 305 357 200
  key Return
  await outlined confirm-again 110 155 200
  [[ ! -f $HOME/posts ]]
  key j Return
  await test -f "$HOME/posts"
  sleep .4
  key p
  await whistle_pane "$left"
  key l
  field panel
  key Return
  field prs
  key g g
  await outlined reentered-back 46 80 20
  key Return
  await outlined reentered-list 110 250 200 905 1280 85
  key x
  await whistle_pane "$left"
  [[ ! -s $HOME/left.input ]]
  cmp <(printf 'post\n') "$HOME/posts"
  cleared() { stored Reported && ! stored reviewnote; }
  await cleared
  # Confirm the drawn selection changes from frame to row to patch, and
  # disappears while the native editor owns input.
  python3 - "$evidence" "$root/outline-colors.json" <<'PY'
import json, subprocess, sys
from pathlib import Path
color = bytes.fromhex(json.loads(Path(sys.argv[2]).read_text())["whistle"].removeprefix("#"))
back = subprocess.check_output(["magick", str(Path(sys.argv[1]) / "patch-back.png"), "-depth", "8", "rgb:-"])
assert any(color * 10 in back[(1280*y+905)*3:(1280*y+940)*3] for y in range(46, 80)), "Back isn't outlined"
for name, lo, hi in [("prs-frame", 700, 730), ("prs-ready", 48, 65), ("prs", 85, 155),
                     ("patch", 590, 650), ("draft", 0, 0)]:
    rgb = subprocess.check_output(["magick", str(Path(sys.argv[1]) / (name + ".png")), "-depth", "8", "rgb:-"])
    edges = [y for y in range(46, 770) if color * 200 in rgb[(1280*y+900)*3:1280*(y+1)*3]]
    if name == "draft":
        assert not edges, (name, edges)
    else:
        assert len(edges) == 4 and lo <= edges[-1] - edges[0] <= hi, (name, edges)
PY
}
