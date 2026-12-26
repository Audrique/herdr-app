# shellcheck shell=bash
# Sourced by the private Xvfb desktop driver. Never launch actual agents.
# shellcheck disable=SC2329
test_reopen() {
  local original old_term second tab restored survivor split term
  mkdir "$HOME/closed" "$HOME/closed/sub"
  original=$(action space.new --name Workspace --tab First --folder "$HOME/closed" --argv '["sleep","300"]')
  old_term=$(jq -er .terminal <<<"$original")
  await status ".space == \"$(jq -er .space <<<"$original")\""
  split=$(action pane.split --direction down --argv '["sleep","300"]' | jq -er .terminal)
  second=$(action tab.new --name Second --folder "$HOME/closed/sub" --argv '["sleep","300"]')
  tab=$(jq -er .tab <<<"$second")
  await status ".tab == \"$tab\""
  await shared_state ".\"nix-whistle.spaces\" == [\"$(jq -er .space <<<"$original")\"]"
  key ctrl+space s
  await shared_state '.whistle.field == "spaces"'
  key x
  opened confirm
  key Return
  closed
  await ended "$old_term"
  await ended "$split"
  await ended "$(jq -er .terminal <<<"$second")"
  await status '.space == null'
  action app.history >/dev/null
  opened frame-history
  key Tab
  shot closed-session
  key Return
  opened confirm
  key Escape
  closed
  status '.space == null'
  action app.recently_closed >/dev/null
  opened frame-history
  key Return
  opened confirm
  key Return
  closed
  rebuilt() {
    app ls | jq -e '(.spaces | length) == 1 and (.spaces[0] | .name == "Workspace" and
      [.tabs[].name] == ["First", "Second"] and [.tabs[].terminals | length] == [2,1])' >/dev/null
  }
  await rebuilt
  restored=$(app ls | jq -er '.spaces[0].id')
  [[ $restored != "$(jq -er .space <<<"$original")" ]]
  for term in $(app ls | jq -r '.spaces[].tabs[].terminals[].terminal'); do
    core get --json "$term" | jq -e '.state == "live" and ((.argv | tostring) | contains("sleep") | not)' >/dev/null
  done
  survivor=$(app ls | jq -er '.spaces[0].tabs[0].terminals[1].terminal')
  term=$(app ls | jq -er '.spaces[0].tabs[1].terminals[0].terminal')
  core get --json "$term" | jq -e --arg dir "$HOME/closed/sub" '.cwd == $dir' >/dev/null
  # Reopening a pane must not relaunch its surviving neighbor.
  key p
  await whistle_pane "$(app ls | jq -er '.spaces[0].tabs[0].terminals[0].pane')"
  key x
  opened confirm
  key Return
  closed
  await status '.focused_pane != null'
  one_left() { app ls | jq -e '(.spaces[0].tabs[0].terminals | length) == 1' >/dev/null; }
  two_panes() { app ls | jq -e '(.spaces[0].tabs[0].terminals | length) == 2' >/dev/null; }
  await one_left
  live "$survivor"
  tab=$(app ls | jq -er '.spaces[0].tabs[0].id')
  action tab.select --id "$(app ls | jq -er '.spaces[0].tabs[1].id')" >/dev/null
  await status ".tab != \"$tab\""
  action app.recently_closed >/dev/null
  opened frame-history
  shot closed-pane
  key Return
  opened confirm
  key Return
  closed
  await rebuilt
  await status ".tab == \"$tab\""
  live "$survivor"
  action app.recently_closed >/dev/null
  opened frame-history
  key Return
  closed

  # Tab close: select a native picker but cancel before running it. Forget
  # removes the entry without touching the actual remaining session.
  action tab.select --id "$(app ls | jq -er '.spaces[0].tabs[1].id')" >/dev/null
  await status ".tab != null and .space == \"$restored\""
  key t
  await shared_state '.whistle.field == "tabs"'
  key x
  opened confirm
  key Return
  closed
  await ended "$term"
  action app.recently_closed >/dev/null
  opened frame-history
  key Right Return
  opened confirm
  shot picker-review
  key Escape
  closed
  action app.recently_closed >/dev/null
  opened frame-history
  key Right Right Right Return
  closed
  action app.recently_closed >/dev/null
  opened frame-history
  key Return
  closed
  live "$survivor"

  # A reviewed agent kill has no layout-close event. Capture just its root,
  # and never guess a conversation or replay even this synthetic reporter.
  local reporter agent
  reporter='import time; print("\x1b]7501;state=working:app=fixture\x07",flush=True); time.sleep(300)'
  agent=$(action pane.split --direction right --argv "$(jq -cn --arg python "$python" --arg code "$reporter" '[$python,"-uc",$code]')" | jq -er .terminal)
  await status ".agent == \"$agent\""
  await shared_state '."nix-whistle.agent-rows" == true'
  key a
  await shared_state ".whistle.field == \"agents\" and .\"nix-whistle.selected-agent\" == \"$agent\""
  key x
  opened confirm
  key Return
  closed
  await ended "$agent"
  await two_panes
  action app.recently_closed >/dev/null
  opened frame-history
  shot closed-agent
  key Right Right Return
  opened confirm
  shot codex-review
  key Escape
  closed
  live "$survivor"

  # Replacing a checkout while the confirmation is up must not start a shell
  # there (or silently fall back to the session folder or home).
  mkdir "$HOME/replace-me"
  second=$(action tab.new --name Replacement --folder "$HOME/replace-me" --argv '["sleep","300"]')
  await status ".tab == \"$(jq -er .tab <<<"$second")\""
  key t
  await shared_state '.whistle.field == "tabs"'
  key x
  opened confirm
  key Return
  closed
  await ended "$(jq -er .terminal <<<"$second")"
  action app.recently_closed >/dev/null
  opened frame-history
  key Return
  opened confirm
  mv "$HOME/replace-me" "$HOME/original"
  mkdir "$HOME/replace-me"
  key Return
  opened toast
  shot replaced-folder
  closed
  app ls | jq -e '(.spaces | length) == 1 and (.spaces[0].tabs | length) == 1' >/dev/null
  live "$survivor"
}
