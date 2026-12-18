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
  key Escape
  check_closed

  key ctrl+space
  await whistle_pane "$left"
  key ctrl+shift+k
  opened picker
  capture picker-type
  key ctrl+space j
  capture picker-row
  key Escape
  check_closed
  key x
  opened confirm
  key h i ctrl+shift+v ctrl+v
  capture confirm-cancel
  key Return
  check_closed
  await whistle_pane "$left"
  key ctrl+shift+f
  capture find-type
  key ctrl+space l ctrl+v ctrl+shift+v
  capture find-arrow
  key h i
  capture find-edit
  key Escape
  sleep .25
  check_closed
  await whistle_pane "$left"
  check_pixels overlays
}
