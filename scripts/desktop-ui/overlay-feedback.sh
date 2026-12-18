# shellcheck shell=bash
# Sourced by scripts/desktop-ui/run.sh.

test_overlay_feedback() {
  local left=$1 keys=$2
  jq -e '.global["ctrl-shift-p"] == "app.palette" and .global["ctrl-shift-k"] == "mod.open:picker"
    and .terminal["ctrl-shift-v"] == "terminal.paste" and .terminal["ctrl-v"] == "terminal.paste_image"' "$keys"
  capture() { sleep .25; shot "$1"; }
  check_closed() {
    closed
    selected "$left"
    [[ ! -s $HOME/left.input && ! -s $HOME/right.input ]]
  }
  key ctrl+shift+p
  opened frame-palette
  capture palette-type
  key ctrl+space
  sleep .65 # The deferred focus retry must not steal Normal.
  capture palette-first
  key j
  capture palette-next
  key shift+g
  capture palette-last
  key g g
  capture palette-top
  key '$'
  capture palette-end
  key 0
  capture palette-start
  key i
  text zzzzzzzzzzzzzz
  key ctrl+space j Return ctrl+shift+v ctrl+v
  opened frame-palette
  capture palette-empty
  key i
  capture palette-edit
  key Escape
  check_closed
  shared_state '.whistle.mode == "type"'

  # In a local terminal Paste Image falls back to Ctrl+V. A palette opened
  # over Help must not send that byte to the pane under both overlays.
  action app.help >/dev/null
  opened help
  key ctrl+shift+p
  await status '.overlays == ["help", "frame-palette"]'
  text terminal.paste_image
  key Return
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
  # The colon opens Commands (not Keys) and leaves its filter ready to type.
  key alt+9 ctrl+9 slash backslash question
  check_closed
  key colon
  opened frame-palette
  text 'Rename tab'
  key Return
  opened prompt
  key Escape
  check_closed
  await whistle_pane "$left"
  key ctrl+shift+k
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
