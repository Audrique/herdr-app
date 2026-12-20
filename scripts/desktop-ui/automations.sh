# shellcheck shell=bash
# Private Xvfb, Core and fixture agents only. No account or network.
test_automations() {
  local left folder=$HOME/project file=$HERDR_APP_HOME/data/automations/rules.json
  git init -q -b review "$folder"
  git -C "$folder" remote add origin https://github.com/example/project.git
  printf '#!%s\n' "$BASH" >"$root/bin/codex"
  cat >>"$root/bin/codex" <<'AGENT'
set -eu
jq -cn --arg cwd "$PWD" --args '{cwd:$cwd,args:$ARGS.positional}' -- "$@" >>"$HOME/runs"
echo 'The lowest price is 400.'
AGENT
  printf '#!%s\n' "$BASH" >"$root/bin/gh"
  cat >>"$root/bin/gh" <<'GH'
set -eu
[[ "$*" == "api --hostname github.com repos/example/project/pulls?state=open&head=example%3Areview&per_page=100" ]] ||
  { echo "$*" >>"$TMPDIR/unexpected-helper"; exit 97; }
echo poll >>"$HOME/polls"
echo '[{"state":"open","number":42,"created_at":"2099-01-01T00:00:00Z","html_url":"https://github.com/example/project/pull/42","head":{"ref":"review","repo":{"full_name":"example/project"}}}]'
GH
  action space.new --name Review --folder "$folder" --argv "$(argv left 'Utility navigation')" >/dev/null
  await test -f "$HOME/left.input"
  left=$(app status | jq -er .focused_pane)
  field() { await shared_state ".whistle | .mode == \"whistle\" and .field == \"$1\" and (.onTerminal | not)"; }
  typing() { await shared_state ".whistle | .mode == \"type\" and .utilityInput == \"$1\" and (.onTerminal | not)"; }
  saved() { [[ -s $file ]] && jq -e "$1" "$file" >/dev/null; }
  key ctrl+space
  await whistle_pane "$left"
  key shift+u t
  field panel
  shot tasks-frame
  key Return
  field tasks
  key k k
  shot tasks-list
  [[ ! -e $file && ! -e $HOME/runs && ! -e $HOME/polls ]]
  key Return
  sleep .3
  shot tasks-form
  key i
  typing tasks
  text prices
  key ctrl+space
  field tasks
  click 1020 222
  typing tasks
  key ctrl+shift+p
  opened frame-palette
  key Escape
  closed
  typing tasks
  text 'compare prices hjklx'
  shot tasks-typing
  key Escape
  field tasks
  key j j i
  typing tasks
  key ctrl+a BackSpace 2 Escape
  field tasks
  key j j j j i
  typing tasks
  text example
  # The editor releases native focus asynchronously. Check the transition
  # out of TYPE so typing() cannot match the previous input.
  key Escape
  field tasks
  key j i
  typing tasks
  text high
  key Escape
  field tasks
  key shift+g j
  shot tasks-save
  key Return
  await saved '.rules[0].trigger.every == 2 and .rules[0].prompt == "compare prices hjklx"'
  sleep .4
  shot tasks-detail
  key j Return
  await test -s "$HOME/runs"
  jq -e --arg cwd "$folder" '.cwd==$cwd and .args==["--no-daemon","exec","--model","example","-c","model_reasoning_effort=\"high\"","--","compare prices hjklx"]' "$HOME/runs"
  await saved '.rules[0].history[0].status == "Finished"'
  sleep .8
  key shift+g Return
  sleep .5
  shot tasks-output
  key Escape x
  await whistle_pane "$left"
  key shift+u a
  field panel
  key Return
  field automations
  sleep .7
  shot all-rules
  [[ ! -e $HOME/polls ]]
  # A schedule edited through Automations is the same record.
  key shift+g Return
  sleep .3
  key j j Return
  await saved '.rules | length == 1 and (.[0].enabled | not)'
  sleep .3
  key j j Return
  await saved '.rules[0].enabled'
  sleep .3
  key Escape g g Return
  sleep .6
  shot pr-form
  key i
  typing automations
  text reviews
  key Escape
  field automations
  key j i
  typing automations
  text review
  key Escape
  field automations
  key shift+g Return
  await saved '.rules[1].trigger.branch == "review"'
  key x
  await whistle_pane "$left"
  await saved '.rules[1].history[0].status == "Finished"'
  jq -se 'length == 2 and .[1].args[-1] == "review\n\nPull request: https://github.com/example/project/pull/42"' "$HOME/runs"
  [[ ! -s $HOME/left.input ]]
  # Move the first schedule into the past with the app closed. Only the
  # latest missed occurrence should fire, even with both panels hidden.
  stop_desktop
  jq '.rules[0].trigger.start = "2024-01-01" | .rules[0].since=1704067200000' "$file" >"$file.tmp"
  mv "$file.tmp" "$file"
  start_desktop
  await saved '.rules[0].history[0].reason=="Scheduled" and .rules[0].history[0].status=="Finished"'
  stop_desktop
  start_desktop
  sleep 6
  [[ $(wc -l < "$HOME/runs") == 3 && ! -s $HOME/left.input ]]
  saved '.rules[0].history | length == 2'
  python3 - "$evidence" "$root/outline-colors.json" <<'PY'
import json, subprocess, sys
from pathlib import Path
color = bytes.fromhex(json.loads(Path(sys.argv[2]).read_text())["whistle"].removeprefix("#"))
for name, lo, hi in [("tasks-frame", 700, 730), ("tasks-list", 48, 65),
                     ("tasks-form", 62, 72), ("tasks-typing", 0, 0),
                     ("tasks-save", 48, 65), ("all-rules", 48, 65)]:
    rgb = subprocess.check_output(["magick", str(Path(sys.argv[1]) / (name + ".png")), "-depth", "8", "rgb:-"])
    edges = [y for y in range(46, 770) if color * 200 in rgb[(1280*y+900)*3:1280*(y+1)*3]]
    if name == "tasks-typing":
        assert not edges, (name, edges)
    else:
        assert len(edges) == 4 and lo <= edges[-1] - edges[0] <= hi, (name, edges)
PY
}
