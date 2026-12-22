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
echo 'Private terminal output before the answer.'
id=$(sed -n 's/^BEGIN_BRIEF //p' <<<"${!#}")
if [[ -n $id ]]; then
  if [[ -n ${HERDR_PREVIOUS_BRIEF:-} ]]; then
    grep -q '^The lowest price is 400\.$' "$HERDR_PREVIOUS_BRIEF"
    touch "$HOME/compared"
  fi
  printf 'BEGIN_BRIEF %s\n' "$id"
  cat <<'BRIEF'
# Prices
## Conclusion
The lowest price is 400.
## What changed
No lower offer appeared.
## Evidence
The three prices were 400, 450 and 500.
## Next check
Verify the delivery date.
BRIEF
  printf 'END_BRIEF %s\n' "$id"
fi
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
  await utility_outline tasks-frame 700 730
  key Return
  field tasks
  key k k
  await utility_outline tasks-list 48 65
  [[ ! -e $file && ! -e $HOME/runs && ! -e $HOME/polls ]]
  key Return
  await utility_outline tasks-form 62 72
  key i
  typing tasks
  text prices
  key ctrl+space
  field tasks
  click 1020 222
  typing tasks
  action mod.open --name picker >/dev/null
  opened picker
  key Escape
  closed
  typing tasks
  text 'compare prices hjklx'
  local editor_keys="$HERDR_APP_HOME/keybindings.toml"
  printf '%s\n' '[dialog]' 'cancel = ["f5"]' >"$editor_keys"
  await shared_state '.whistle.desktop.cancel == "F5"'
  await utility_outline tasks-typing 0 0
  key Escape
  typing tasks
  key F5
  field tasks
  unlink "$editor_keys"
  await shared_state '.whistle.desktop.cancel == "Esc"'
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
  await utility_outline tasks-save 48 65
  key Return
  await saved '.rules[0].trigger.every == 2 and .rules[0].prompt == "compare prices hjklx"'
  # Writing the rule can precede both leaving the form and painting Edit.
  await utility_outline tasks-detail 48 65 90
  key j Return
  # A missing checkout blocks only the requested task. No helper creates a
  # substitute directory in the project or starts the agent.
  await saved '.rules[0] | .active==null and (.error // "" | contains("agent-artifacts"))'
  [[ ! -e $HOME/runs && ! -e $HOME/agent-artifacts && ! -e $folder/scheduled ]]
  git init -q "$HOME/agent-artifacts"
  # A claim removes the Run now row. Re-select it once the panel has
  # observed the failed preflight and restored the action.
  retry_ready() {
    key g g j
    utility_outline tasks-retry 48 65 151
  }
  await retry_ready
  key Return
  await test -s "$HOME/runs"
  jq -e --arg cwd "$folder" '.cwd==$cwd and .args[:-1]==["--no-daemon","exec","--model","example","-c","model_reasoning_effort=\"high\"","--"] and (.args[-1] | startswith("compare prices hjklx\n\n") and contains("BEGIN_BRIEF "))' "$HOME/runs"
  await saved '.rules[0].history[0].status == "Finished"'
  local reports="$HOME/agent-artifacts/scheduled/$(jq -r '.rules[0].id' "$file")"
  [[ $(find "$reports" -name '*.md' | wc -l) == 1 ]]
  grep -q '^The lowest price is 400\.$' "$reports"/*.md
  ! grep -q 'Private terminal output' "$reports"/*.md
  # The panel refreshes the history separately from the runner's write.
  # Only activate the finished run once its row replaces the empty state.
  latest_run() {
    key shift+g
    utility_outline tasks-history 48 65 484
  }
  await latest_run
  key Return
  await utility_outline tasks-output 30 40 90
  key Escape x
  await whistle_pane "$left"
  key shift+u a
  field panel
  await utility_outline automations-frame 700 730
  key Return
  field automations
  await utility_outline all-rules 48 65
  [[ ! -e $HOME/polls ]]
  # A schedule edited through Automations is the same record.
  key shift+g Return
  await utility_outline rule-detail 48 65 90
  key j j Return
  await saved '.rules | length == 1 and (.[0].enabled | not)'
  await utility_outline rule-paused 48 65 90
  key j j Return
  await saved '.rules[0].enabled'
  await utility_outline rule-resumed 48 65 90
  key Escape g g Return
  # The branch lookup runs asynchronously. Wait for the Name editor,
  # which is taller than the launch row, before requesting TYPE.
  await utility_outline pr-form 62 72 90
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
  key shift+g
  await utility_outline pr-save 48 65
  key Return
  await saved '.rules[1].trigger.branch == "review"'
  await utility_outline pr-detail 48 65 90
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
  [[ -f $HOME/compared && $(find "$reports" -name '*.md' | wc -l) == 2 ]]
  [[ -z $(git -C "$HOME/agent-artifacts" ls-files) ]]
  [[ -z $(git -C "$HOME/agent-artifacts" remote) ]]
}
