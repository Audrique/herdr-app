# shellcheck shell=bash
# Sourced by scripts/desktop-ui/run.sh.

test_overlay_feedback() {
  local left=$1 keys=$2
  jq -e '.global == {} and .terminal["ctrl-shift-v"] == "terminal.paste"
    and .terminal["ctrl-v"] == "terminal.paste_image" and .terminal["ctrl-shift-f"] == "terminal.search"' "$keys"
  capture() { sleep .25; shot "$1"; }
  check_closed() {
    closed
    selected "$left"
    [[ ! -s $HOME/left.input && ! -s $HOME/right.input ]]
  }
  # Keep the terminal isolated when invoking clipboard actions over Help.
  action app.help >/dev/null
  opened help
  key ctrl+shift+v ctrl+v
  opened help
  key ctrl+space shift+g
  capture help-last
  # Editing a long list resets selection to the top, even if it still scrolls.
  key i
  text e
  key ctrl+space
  capture help-filtered
  key g g
  capture help-first
  key Escape
  check_closed

  key ctrl+space
  await whistle_pane "$left"
  # No global launcher chords. In Whistle, colon opens the tab and space picker.
  key alt+9 ctrl+9 ctrl+shift+p ctrl+shift+k ctrl+shift+t alt+comma
  check_closed
  app ls | jq -e '[.spaces[].tabs[]] | length == 1' >/dev/null
  key colon
  opened picker
  capture picker-type
  key ctrl+space j
  capture picker-row
  key i
  text no-such-tab
  key Return
  capture picker-empty-type
  status '.overlays == ["picker"]'
  key ctrl+space shift+g g g Return
  capture picker-empty-normal
  status '.overlays == ["picker"]'
  app ls | jq -e '[.spaces[].tabs[]] | length == 1' >/dev/null
  key Escape
  check_closed
  key x
  opened confirm
  key 0 i ctrl+shift+v ctrl+v
  capture confirm-cancel
  key Return
  check_closed
  await whistle_pane "$left"
  key shift+p
  opened nix-whistle-ui
  capture pane-menu
  key Escape
  check_closed
  key ctrl+shift+f
  capture find-type
  key ctrl+space l ctrl+v ctrl+shift+v
  capture find-arrow
  key shift+g g g i
  capture find-edit
  key Escape
  sleep .25
  check_closed
  await whistle_pane "$left"
  check_pixels overlays
}
