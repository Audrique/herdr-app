# shellcheck shell=bash
# Sourced only by the private Xvfb driver. No network or real agent.
test_prs() {
  local left terminal folder=$HOME/project
  git init -q -b review "$folder"
  git -C "$folder" remote add origin https://github.com/example/project.git
  printf '#!%s\n' "$BASH" >"$root/bin/gh"
  cat >>"$root/bin/gh" <<'GH'
set -eu
pr='{"url":"https://github.com/example/project/pull/42","number":42,"title":"Improve the parser","author":{"login":"author"},"headRefName":"review","baseRefName":"main","state":"OPEN","headRefOid":"1234567","baseRefOid":"abcdef0","headRepository":{"nameWithOwner":"example/project"},"changedFiles":1,"additions":1,"deletions":1,"body":"Handle the empty string."}'
case "$*" in
  'pr list --repo github.com/example/project '*) echo "[$pr]"; echo list >>"$HOME/list" ;;
  'pr view 42 --repo github.com/example/project '*) echo "$pr"; echo view >>"$HOME/views" ;;
  'api --hostname github.com repos/example/project/pulls/42/files?per_page=100&page=1')
    echo '[{"filename":"src/parser.js","status":"modified","additions":1,"deletions":1,"patch":"@@ -1 +1 @@\n-return s;\n+return s.trim();"}]' ;;
  'api --hostname github.com repos/example/project/pulls/42/comments --method POST -f body=reviewnotehjklx -f commit_id=1234567 -f path=src/parser.js -f side=RIGHT -F line=1')
    echo '{}' ; echo post >>"$HOME/posts" ;;
  *) echo "$*" >>"$TMPDIR/unexpected-helper"; exit 97 ;;
esac
GH
  action space.new --name Review --folder "$folder" --argv "$(argv left 'Review terminal')" >/dev/null
  await test -f "$HOME/left.input"
  left=$(app status | jq -er .focused_pane)
  terminal=$(app ls | jq -er --arg p "$left" '.spaces[].tabs[].terminals[] | select(.pane==$p).terminal')
  key ctrl+space
  await whistle_pane "$left"
  [[ ! -e $HOME/list ]]
  key shift+u p
  field() { await shared_state ".whistle | .mode == \"whistle\" and .field == \"$1\" and (.onTerminal | not)"; }
  typing() { await shared_state '.whistle | .mode == "type" and .utilityInput == "prs" and (.onTerminal | not)'; }
  field panel
  shot prs-frame
  key Return
  field prs
  key k k
  shot prs-ready
  [[ ! -e $HOME/list ]]
  key Return
  await test -f "$HOME/list"
  stored() { grep -qsF "$1" "$HERDR_APP_HOME"/data/prs/store-*.json; }
  await stored Branch
  # Report after the list is already open. No second GitHub request needed.
  core label "$terminal" herdr.pr.42=https://github.com/example/project/pull/42 >/dev/null
  await stored Reported
  cmp <(printf 'list\n') "$HOME/list"
  field prs
  sleep .3
  shot prs
  key Return
  await test -f "$HOME/views"
  sleep .3
  shot detail
  key Return
  files_verified() { [[ $(wc -l <"$HOME/views") -ge 2 ]]; }
  await files_verified
  sleep .3
  key Return
  sleep .3
  shot patch
  key k k
  shot patch-back
  key Return
  sleep .2
  key Return
  sleep .2
  field prs
  key j j j i # Clamp to the last line, not a wrapped selection.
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
  key j Return
  sleep .3
  shot confirm
  [[ ! -f $HOME/posts ]]
  key j Return
  await test -f "$HOME/posts"
  sleep .4
  key p
  await whistle_pane "$left"
  key l Return
  field prs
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
for name, lo, hi in [("prs-frame", 700, 730), ("prs-ready", 48, 65), ("prs", 48, 65),
                     ("patch", 600, 640), ("draft", 0, 0)]:
    rgb = subprocess.check_output(["magick", str(Path(sys.argv[1]) / (name + ".png")), "-depth", "8", "rgb:-"])
    edges = [y for y in range(46, 770) if color * 200 in rgb[(1280*y+900)*3:1280*(y+1)*3]]
    if name == "draft":
        assert not edges, (name, edges)
    else:
        assert len(edges) == 4 and lo <= edges[-1] - edges[0] <= hi, (name, edges)
PY
}
