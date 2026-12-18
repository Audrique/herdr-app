# shellcheck shell=bash
# Sourced by scripts/desktop-ui/run.sh.

test_outline() {
  local left=$1 right=$2
  sleep 1
  cp "$HOME/left.grid" "$TMPDIR/left.before"
  cp "$HOME/right.grid" "$TMPDIR/right.before"
  shot 01-type-left
  key ctrl+space
  await whistle_pane "$left"
  sleep 1.2
  whistle_pane "$left"
  shot 02-whistle-left
  key l
  await whistle_pane "$right"
  sleep 1.2
  whistle_pane "$right"
  shot 03-whistle-right
  key r
  await shared_state '.whistle.mode == "whistle" and .whistle.resize == "pane"'
  shot pane-resize
  key ctrl+space
  await shared_state '.whistle.mode == "whistle" and .whistle.resize == null'
  shot pane-normal-restored
  # A second motion after the handoff still navigates the selected field.
  key h
  await whistle_pane "$left"
  key l
  await whistle_pane "$right"
  key i
  await shared_state '.whistle.mode == "type"'
  shot type-right

  # The modal gets the keyboard, not the selection or mode.
  action app.help >/dev/null
  opened help
  selected "$right"
  text 'pane'
  shot 04-dialog-type
  key Escape
  closed
  key ctrl+space
  await whistle_pane "$right"
  sleep 1.2
  whistle_pane "$right"
  action app.help >/dev/null
  opened help
  whistle_pane "$right"
  text 'pane'
  shot 05-dialog-from-whistle
  key Escape
  closed

  cmp "$TMPDIR/left.before" "$HOME/left.grid"
  cmp "$TMPDIR/right.before" "$HOME/right.grid"
  [[ ! -s $HOME/left.input && ! -s $HOME/right.input ]]
  printf 'Stable PTY grids (columns rows): left %s; right %s\n' "$(tail -1 "$HOME/left.grid")" "$(tail -1 "$HOME/right.grid")"

  await whistle_pane "$right"
  key shift+p
  await shared_state '.whistle.sequence.group == "Panes"'
  await status '.overlays | index("nix-whistle-ui") != null'
  key z
  sleep 1.2
  whistle_pane "$right"
  shot zoom-whistle
  key shift+p z
  sleep 1.2
  whistle_pane "$right"
  key s
  await shared_state '.whistle.mode == "whistle" and .whistle.onTerminal == false and .whistle.field == "spaces"'
  shot spaces-whistle
  key r
  await shared_state '.whistle.mode == "whistle" and .whistle.resize == "sidebar"'
  shot spaces-resize
  key ctrl+space
  await shared_state '.whistle.mode == "whistle" and .whistle.resize == null'
  key i
  await shared_state '.whistle.mode == "type"'

  # The TYPE look still works when this layout no longer shows a Whistle anchor.
  key ctrl+space
  await whistle_pane "$right"
  action layout.hide --id whistle-anchor >/dev/null
  action pane.focus --pane "$right" >/dev/null
  sleep 1.2
  shot anchor-hidden

  # Without the outline option, a layout retains the ordinary focus ring.
  action layout.clone --name main --as native-focus >/dev/null
  await status '.layout == "native-focus" and .errors == []'
  layout="$HERDR_APP_HOME/layouts/native-focus.json"
  jq 'del((.. | objects | select(.id? == "main" and .content.tab? == "active").content.pane).selection_outline)' \
    "$layout" > "$TMPDIR/layout.json"
  mv "$TMPDIR/layout.json" "$layout"
  action layout.switch --name native-focus >/dev/null
  action layout.show --id whistle-anchor >/dev/null
  await shared_state '.whistle.mode == "type" and .whistle.inert == null'
  action pane.focus --pane "$right" >/dev/null
  shot native-type
  action nix-whistle.switch-mode >/dev/null
  await whistle_pane "$right"
  sleep 1.2
  whistle_pane "$right"
  shot native-whistle
  check_pixels outlines
}
